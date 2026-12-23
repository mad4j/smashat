//! Command line interface to smashat, built with the `cli` feature.

use std::borrow::Cow;
use std::error::Error;
use std::io::{self, BufRead, Read, Write};
use std::process::ExitCode;

use base64::prelude::{BASE64_STANDARD, Engine as _};
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde_json::{Value, json};
use smashat::{compress, decompress};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Compress and decompress individual email addresses.
#[derive(Parser)]
#[command(name = "smashat-cli", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Compress email addresses
    Compress {
        /// Addresses to compress; read one per line from standard input if omitted
        #[arg(value_name = "ADDRESS")]
        addresses: Vec<String>,
        #[command(flatten)]
        options: Options,
    },
    /// Restore email addresses from compressed data
    Decompress {
        /// Compressed values; read one per line from standard input if omitted
        #[arg(value_name = "DATA")]
        data: Vec<String>,
        #[command(flatten)]
        options: Options,
    },
    /// Summarize how a list of addresses compresses, by encoding
    Stats {
        /// Addresses to measure; read one per line from standard input if omitted
        #[arg(value_name = "ADDRESS")]
        addresses: Vec<String>,
        /// Layout of the summary
        #[arg(short, long, value_enum, default_value_t = Output::Text)]
        output: Output,
    },
}

#[derive(Args)]
struct Options {
    /// Representation of the compressed data
    #[arg(short, long, value_enum, default_value_t = Format::Hex)]
    format: Format,
    /// Layout of the results
    #[arg(short, long, value_enum, default_value_t = Output::Text)]
    output: Output,
    /// Also show sizes, ratio and the encoding used
    #[arg(short, long)]
    details: bool,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Format {
    /// Hexadecimal digits
    Hex,
    /// Letters only, `A-Z` then `a-z`
    Base52,
    /// Standard Base64 with padding
    Base64,
    /// The compressed bytes themselves, for a single address
    Raw,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Output {
    /// Plain text
    Text,
    /// One JSON object per line; `stats` prints a single object
    Json,
    /// Comma separated values with a header row
    Csv,
}

/// Header ranges and names, in the order used by `stats`.
const ENCODINGS: [(&str, &str); 12] = [
    ("00", "literal"),
    ("01", "order-1 Huffman"),
    ("08-0f", "5-bit"),
    ("10-13", "6-bit"),
    ("14", "base-39"),
    ("15-18", "base-39 with direct TLD"),
    ("19", "base-39 with extended TLD"),
    ("20-2f", "literal with domain"),
    ("30-3f", "base-39 with domain"),
    ("40-7f", "6-bit with domain"),
    ("80-ff", "5-bit with domain"),
    ("?", "unknown"),
];

fn encoding_index(header: u8) -> usize {
    match header {
        0x00 => 0,
        0x01 => 1,
        0x08..=0x0f => 2,
        0x10..=0x13 => 3,
        0x14 => 4,
        0x15..=0x18 => 5,
        0x19 => 6,
        0x20..=0x2f => 7,
        0x30..=0x3f => 8,
        0x40..=0x7f => 9,
        0x80..=0xff => 10,
        _ => 11,
    }
}

#[derive(Clone, Copy, Default)]
struct Totals {
    count: usize,
    original_bytes: usize,
    compressed_bytes: usize,
}

impl Totals {
    fn add(&mut self, original_bytes: usize, compressed_bytes: usize) {
        self.count += 1;
        self.original_bytes += original_bytes;
        self.compressed_bytes += compressed_bytes;
    }

    /// Compressed size as a percentage of the original, to two decimals.
    fn ratio(&self) -> Option<f64> {
        (self.original_bytes > 0).then(|| {
            let ratio = self.compressed_bytes as f64 / self.original_bytes as f64;
            (ratio * 10_000.0).round() / 100.0
        })
    }
}

/// Command line values or, if there are none, the non-empty lines of standard input.
fn values(arguments: Vec<String>) -> Box<dyn Iterator<Item = io::Result<String>>> {
    if !arguments.is_empty() {
        return Box::new(arguments.into_iter().map(Ok));
    }
    let lines = io::stdin().lock().lines().enumerate();
    Box::new(
        lines
            .map(|(index, line)| {
                line.map(|line| match line.strip_prefix('\u{feff}') {
                    // Some Windows shells start piped text with a byte order mark.
                    Some(rest) if index == 0 => rest.to_owned(),
                    _ => line,
                })
            })
            .filter(|line| !matches!(line, Ok(line) if line.is_empty())),
    )
}

const BASE52: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// Rewrite a big-endian number given as digits in base `from` to base `to`.
fn change_radix(digits: &[u8], from: u32, to: u32) -> Vec<u8> {
    let mut result = Vec::new();
    for &digit in digits {
        let mut carry = u32::from(digit);
        for value in &mut result {
            carry += u32::from(*value) * from;
            *value = (carry % to) as u8;
            carry /= to;
        }
        while carry > 0 {
            result.push((carry % to) as u8);
            carry /= to;
        }
    }
    result.reverse();
    result
}

// As in Base58, each leading zero byte is kept as a leading zero digit.
fn encode_base52(data: &[u8]) -> String {
    let zeros = data.iter().take_while(|&&byte| byte == 0).count();
    std::iter::repeat_n(0, zeros)
        .chain(change_radix(&data[zeros..], 256, 52))
        .map(|digit| char::from(BASE52[usize::from(digit)]))
        .collect()
}

fn decode_base52(text: &str) -> Result<Vec<u8>> {
    let digits = text
        .bytes()
        .map(|letter| match letter {
            b'A'..=b'Z' => Ok(letter - b'A'),
            b'a'..=b'z' => Ok(letter - b'a' + 26),
            _ => Err("invalid Base52: only letters are allowed"),
        })
        .collect::<std::result::Result<Vec<u8>, _>>()?;
    let zeros = digits.iter().take_while(|&&digit| digit == 0).count();
    let mut data = vec![0; zeros];
    data.extend(change_radix(&digits[zeros..], 52, 256));
    Ok(data)
}

fn to_text(data: &[u8], format: Format) -> String {
    match format {
        Format::Base52 => encode_base52(data),
        Format::Base64 => BASE64_STANDARD.encode(data),
        // Raw input is shown as hex when a textual result has to include it.
        Format::Hex | Format::Raw => data.iter().map(|byte| format!("{byte:02x}")).collect(),
    }
}

fn from_text(text: &str, format: Format) -> Result<Vec<u8>> {
    let text = text.trim();
    match format {
        Format::Base52 => decode_base52(text),
        Format::Base64 => Ok(BASE64_STANDARD
            .decode(text)
            .map_err(|error| format!("invalid Base64: {error}"))?),
        Format::Hex | Format::Raw => {
            if text.len() % 2 != 0 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err("invalid hexadecimal data".into());
            }
            Ok((0..text.len())
                .step_by(2)
                .map(|start| u8::from_str_radix(&text[start..start + 2], 16))
                .collect::<std::result::Result<_, _>>()?)
        }
    }
}

fn csv_field(value: &str) -> Cow<'_, str> {
    if value.contains([',', '"', '\n', '\r']) {
        Cow::Owned(format!("\"{}\"", value.replace('"', "\"\"")))
    } else {
        Cow::Borrowed(value)
    }
}

fn percentage(ratio: Option<f64>) -> String {
    ratio.map_or_else(|| "-".to_owned(), |ratio| format!("{ratio:.2}%"))
}

/// Which side of a conversion is the result printed in plain text.
#[derive(Clone, Copy, PartialEq)]
enum Direction {
    Compress,
    Decompress,
}

struct Printer<W> {
    out: W,
    direction: Direction,
    options: Options,
    records: usize,
}

impl<W: Write> Printer<W> {
    fn new(mut out: W, direction: Direction, options: Options) -> Result<Self> {
        if options.output == Output::Csv {
            write!(out, "address,compressed")?;
            if options.details {
                write!(
                    out,
                    ",original_bytes,compressed_bytes,ratio_percent,encoding,header"
                )?;
            }
            writeln!(out)?;
        }
        Ok(Self {
            out,
            direction,
            options,
            records: 0,
        })
    }

    fn print(&mut self, address: &str, data: &[u8]) -> Result<()> {
        let compressed = to_text(data, self.options.format);
        let mut totals = Totals::default();
        totals.add(address.len(), data.len());
        let header = data[0];
        let (_, encoding) = ENCODINGS[encoding_index(header)];
        let out = &mut self.out;

        match self.options.output {
            Output::Text if self.options.details => {
                if self.records > 0 {
                    writeln!(out)?;
                }
                writeln!(out, "address:    {address}")?;
                writeln!(out, "compressed: {compressed}")?;
                writeln!(
                    out,
                    "size:       {} -> {} bytes ({} of the original)",
                    totals.original_bytes,
                    totals.compressed_bytes,
                    percentage(totals.ratio())
                )?;
                writeln!(out, "encoding:   {encoding} (header {header:02x})")?;
            }
            Output::Text => match self.direction {
                Direction::Compress => writeln!(out, "{compressed}")?,
                Direction::Decompress => writeln!(out, "{address}")?,
            },
            Output::Json => {
                let mut record = json!({ "address": address, "compressed": compressed });
                if self.options.details {
                    record["original_bytes"] = totals.original_bytes.into();
                    record["compressed_bytes"] = totals.compressed_bytes.into();
                    record["ratio_percent"] = totals.ratio().into();
                    record["encoding"] = encoding.into();
                    record["header"] = format!("{header:02x}").into();
                }
                writeln!(out, "{record}")?;
            }
            Output::Csv => {
                write!(out, "{},{compressed}", csv_field(address))?;
                if self.options.details {
                    let ratio = totals.ratio().map(|ratio| format!("{ratio:.2}"));
                    write!(
                        out,
                        ",{},{},{},{encoding},{header:02x}",
                        totals.original_bytes,
                        totals.compressed_bytes,
                        ratio.unwrap_or_default()
                    )?;
                }
                writeln!(out)?;
            }
        }
        self.records += 1;
        Ok(())
    }
}

fn run_compress(addresses: Vec<String>, options: Options, mut out: impl Write) -> Result<()> {
    if options.format == Format::Raw {
        if options.details || options.output != Output::Text {
            return Err("--format raw cannot be combined with --details or --output".into());
        }
        let mut addresses = values(addresses);
        let (Some(address), None) = (addresses.next().transpose()?, addresses.next()) else {
            return Err("--format raw accepts exactly one address".into());
        };
        out.write_all(&compress(&address))?;
        out.flush()?;
        return Ok(());
    }

    let mut printer = Printer::new(out, Direction::Compress, options)?;
    for address in values(addresses) {
        let address = address?;
        printer.print(&address, &compress(&address))?;
    }
    Ok(())
}

fn run_decompress(inputs: Vec<String>, options: Options, out: impl Write) -> Result<()> {
    let format = options.format;
    if format == Format::Raw {
        if !inputs.is_empty() {
            return Err("--format raw reads the data from standard input only".into());
        }
        let mut data = Vec::new();
        io::stdin().lock().read_to_end(&mut data)?;
        let address = decompress(&data)?;
        return Printer::new(out, Direction::Decompress, options)?.print(&address, &data);
    }

    let mut printer = Printer::new(out, Direction::Decompress, options)?;
    for (index, input) in values(inputs).enumerate() {
        let input = input?;
        let (data, address) = from_text(&input, format)
            .and_then(|data| {
                let address = decompress(&data)?;
                Ok((data, address))
            })
            .map_err(|error| format!("input {}: {error}", index + 1))?;
        printer.print(&address, &data)?;
    }
    Ok(())
}

fn run_stats(addresses: Vec<String>, output: Output, mut out: impl Write) -> Result<()> {
    let mut encodings = [Totals::default(); ENCODINGS.len()];
    let mut total = Totals::default();
    for address in values(addresses) {
        let address = address?;
        let data = compress(&address);
        encodings[encoding_index(data[0])].add(address.len(), data.len());
        total.add(address.len(), data.len());
    }
    let used = ENCODINGS
        .iter()
        .zip(&encodings)
        .filter(|(_, totals)| totals.count > 0);

    match output {
        Output::Text => {
            writeln!(
                out,
                "{:6}  {:25}  {:>7}  {:>10}  {:>10}  {:>7}",
                "header", "encoding", "count", "original", "compressed", "ratio"
            )?;
            let total_row = (&("total", ""), &total);
            for ((header, encoding), totals) in used.chain([total_row]) {
                writeln!(
                    out,
                    "{header:6}  {encoding:25}  {:>7}  {:>10}  {:>10}  {:>7}",
                    totals.count,
                    totals.original_bytes,
                    totals.compressed_bytes,
                    percentage(totals.ratio())
                )?;
            }
        }
        Output::Json => {
            let object = |totals: &Totals| {
                json!({
                    "count": totals.count,
                    "original_bytes": totals.original_bytes,
                    "compressed_bytes": totals.compressed_bytes,
                    "ratio_percent": totals.ratio(),
                })
            };
            let rows: Vec<Value> = used
                .map(|((header, encoding), totals)| {
                    let mut row = object(totals);
                    row["header"] = (*header).into();
                    row["encoding"] = (*encoding).into();
                    row
                })
                .collect();
            writeln!(
                out,
                "{}",
                json!({ "encodings": rows, "total": object(&total) })
            )?;
        }
        Output::Csv => {
            writeln!(
                out,
                "header,encoding,count,original_bytes,compressed_bytes,ratio_percent"
            )?;
            let total_row = (&("total", ""), &total);
            for ((header, encoding), totals) in used.chain([total_row]) {
                let ratio = totals.ratio().map(|ratio| format!("{ratio:.2}"));
                writeln!(
                    out,
                    "{header},{encoding},{},{},{},{}",
                    totals.count,
                    totals.original_bytes,
                    totals.compressed_bytes,
                    ratio.unwrap_or_default()
                )?;
            }
        }
    }
    Ok(())
}

fn run(cli: Cli) -> Result<()> {
    let out = io::stdout().lock();
    match cli.command {
        Command::Compress { addresses, options } => run_compress(addresses, options, out),
        Command::Decompress { data, options } => run_decompress(data, options, out),
        Command::Stats { addresses, output } => run_stats(addresses, output, out),
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        // The reader of a pipe, such as `head`, may stop early.
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|error| error.kind() == io::ErrorKind::BrokenPipe) =>
        {
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("smashat-cli: {error}");
            ExitCode::FAILURE
        }
    }
}

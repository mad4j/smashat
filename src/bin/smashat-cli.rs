//! Command line interface to smashat, built with the `cli` feature.

use std::borrow::Cow;
use std::error::Error;
use std::io::{self, BufRead, Read, Write};
use std::process::ExitCode;

use base64::alphabet;
use base64::engine::{DecodePaddingMode, Engine as _, GeneralPurpose, GeneralPurposeConfig};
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
    /// Compress email addresses, converted to lowercase
    Compress {
        /// Addresses to compress; read one per line from standard input if omitted
        #[arg(value_name = "ADDRESS")]
        addresses: Vec<String>,
        #[command(flatten)]
        options: Options,
    },
    /// Restore email addresses from compressed data
    Decompress {
        /// Compressed values; read one per line from standard input if omitted.
        /// Put `--` before values that start with `-`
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

#[derive(Clone, Copy, Debug, PartialEq, ValueEnum)]
enum Format {
    /// Hexadecimal digits
    Hex,
    /// Bitcoin alphabet, without the look-alike characters `0 O I l`
    Base58,
    /// Digits and letters only
    Base62,
    /// URL and file name safe Base64, without padding
    Base64url,
    /// RFC 1924 alphabet, the shortest text; quote it in shells
    Base85,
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

/// Encoding names, in the order used by `stats`.
const ENCODINGS: [&str; 4] = ["literal", "context Huffman", "flat Huffman", "unknown"];

fn encoding_index(first_byte: u8) -> usize {
    match first_byte {
        0x00 => 0,
        0x80..=0xff => 1,
        0x40..=0x7f => 2,
        _ => 3,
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

// Bitcoin alphabet: digits and letters without `0`, `O`, `I` and `l`.
const BASE58: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
const BASE62: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
// RFC 1924 alphabet, as in Git and Python's `base64.b85encode`.
const BASE85: &[u8] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz!#$%&()*+-;<=>?@^_`{|}~";
/// RFC 4648 URL-safe alphabet; padding is not written but is accepted.
const BASE64URL: GeneralPurpose = GeneralPurpose::new(
    &alphabet::URL_SAFE,
    GeneralPurposeConfig::new()
        .with_encode_padding(false)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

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

/// The position of each character of `text` in `alphabet`.
fn digits_of(text: &str, alphabet: &[u8]) -> Option<Vec<u8>> {
    text.bytes()
        .map(|byte| alphabet.iter().position(|&item| item == byte))
        .map(|digit| digit.map(|digit| digit as u8))
        .collect()
}

// Base58 and Base62 write the data as one number, keeping each leading zero byte
// as a leading zero digit.
fn encode_number(data: &[u8], alphabet: &[u8]) -> String {
    let zeros = data.iter().take_while(|&&byte| byte == 0).count();
    std::iter::repeat_n(0, zeros)
        .chain(change_radix(&data[zeros..], 256, alphabet.len() as u32))
        .map(|digit| char::from(alphabet[usize::from(digit)]))
        .collect()
}

fn decode_number(text: &str, alphabet: &[u8]) -> Option<Vec<u8>> {
    let digits = digits_of(text, alphabet)?;
    let zeros = digits.iter().take_while(|&&digit| digit == 0).count();
    let mut data = vec![0; zeros];
    data.extend(change_radix(&digits[zeros..], alphabet.len() as u32, 256));
    Some(data)
}

// Each group of four bytes becomes five characters; a final group of `n` bytes
// becomes `n + 1` characters.
fn encode_base85(data: &[u8]) -> String {
    let mut text = String::new();
    for chunk in data.chunks(4) {
        let mut bytes = [0; 4];
        bytes[..chunk.len()].copy_from_slice(chunk);
        let mut value = u32::from_be_bytes(bytes);
        let mut group = [0; 5];
        for character in group.iter_mut().rev() {
            *character = BASE85[(value % 85) as usize];
            value /= 85;
        }
        text.extend(group[..=chunk.len()].iter().map(|&byte| char::from(byte)));
    }
    text
}

fn decode_base85(text: &str) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    for chunk in digits_of(text, BASE85)?.chunks(5) {
        if chunk.len() == 1 {
            return None;
        }
        // Missing digits of the final group count as the highest one.
        let mut digits = [84; 5];
        digits[..chunk.len()].copy_from_slice(chunk);
        let value = digits.iter().try_fold(0u32, |value, &digit| {
            value.checked_mul(85)?.checked_add(u32::from(digit))
        })?;
        data.extend_from_slice(&value.to_be_bytes()[..chunk.len() - 1]);
    }
    Some(data)
}

fn to_text(data: &[u8], format: Format) -> String {
    match format {
        // Raw input is shown as hex when a textual result has to include it.
        Format::Hex | Format::Raw => data.iter().map(|byte| format!("{byte:02x}")).collect(),
        Format::Base58 => encode_number(data, BASE58),
        Format::Base62 => encode_number(data, BASE62),
        Format::Base64url => BASE64URL.encode(data),
        Format::Base85 => encode_base85(data),
    }
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|start| u8::from_str_radix(&text[start..start + 2], 16).ok())
        .collect()
}

fn from_text(text: &str, format: Format) -> Result<Vec<u8>> {
    let text = text.trim();
    let (name, data) = match format {
        Format::Hex | Format::Raw => ("hexadecimal", decode_hex(text)),
        Format::Base58 => ("Base58", decode_number(text, BASE58)),
        Format::Base62 => ("Base62", decode_number(text, BASE62)),
        Format::Base64url => ("Base64url", BASE64URL.decode(text).ok()),
        Format::Base85 => ("Base85", decode_base85(text)),
    };
    data.ok_or_else(|| format!("invalid {name} data").into())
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
                    ",original_bytes,compressed_bytes,ratio_percent,encoding"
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
        let encoding = ENCODINGS[encoding_index(data[0])];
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
                writeln!(out, "encoding:   {encoding}")?;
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
                }
                writeln!(out, "{record}")?;
            }
            Output::Csv => {
                write!(out, "{},{compressed}", csv_field(address))?;
                if self.options.details {
                    let ratio = totals.ratio().map(|ratio| format!("{ratio:.2}"));
                    write!(
                        out,
                        ",{},{},{},{encoding}",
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
        let address = address?.to_lowercase();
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
        let address = address?.to_lowercase();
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
                "{:15}  {:>7}  {:>10}  {:>10}  {:>7}",
                "encoding", "count", "original", "compressed", "ratio"
            )?;
            let total_row = (&"total", &total);
            for (encoding, totals) in used.chain([total_row]) {
                writeln!(
                    out,
                    "{encoding:15}  {:>7}  {:>10}  {:>10}  {:>7}",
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
                .map(|(encoding, totals)| {
                    let mut row = object(totals);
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
                "encoding,count,original_bytes,compressed_bytes,ratio_percent"
            )?;
            let total_row = (&"total", &total);
            for (encoding, totals) in used.chain([total_row]) {
                let ratio = totals.ratio().map(|ratio| format!("{ratio:.2}"));
                writeln!(
                    out,
                    "{encoding},{},{},{},{}",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_format_round_trips_any_bytes() {
        let mixed: Vec<u8> = (0..40u32).map(|i| (i * 151 + 7) as u8).collect();
        for format in [
            Format::Hex,
            Format::Base58,
            Format::Base62,
            Format::Base64url,
            Format::Base85,
        ] {
            // Leading zeros and all-ones groups are the edge cases.
            for source in [&[0; 40][..], &[0xff; 40], &mixed] {
                for length in 0..=source.len() {
                    let data = &source[..length];
                    let text = to_text(data, format);
                    assert_eq!(from_text(&text, format).unwrap(), data, "{format:?} {text}");
                }
            }
        }
    }

    #[test]
    fn rejects_text_that_is_not_in_the_format() {
        for (format, text) in [
            (Format::Hex, "abc"),
            (Format::Base58, "0"),
            (Format::Base62, "ab-c"),
            (Format::Base64url, "a+b/"),
            (Format::Base85, "0"),
            (Format::Base85, "ab,cd"),
            // Five digits worth more than 32 bits.
            (Format::Base85, "~~~~~"),
        ] {
            assert!(from_text(text, format).is_err(), "{format:?} {text}");
        }
    }
}

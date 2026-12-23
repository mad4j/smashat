#!/usr/bin/env python3
"""Generate src/tables.rs, the static order-2 Huffman tables of the wire format.

The tables are part of the wire format: changing them makes already compressed
data undecodable. The model is trained on synthetic addresses built from public
sources, listed with their licenses in NOTICE; the test corpus in tests/data is
never read.

    python tools/generate_huffman_tables.py                    # rebuild the tables
    python tools/generate_huffman_tables.py --refresh-domains  # re-read the mail domain ranking
    python tools/generate_huffman_tables.py --refresh-sites    # re-read the website ranking
"""

import argparse
import csv
import heapq
import io
import random
import re
import tempfile
import unicodedata
import urllib.request
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DOMAIN_CSV = ROOT / "tools" / "email_domains.csv"
WEB_DOMAINS = ROOT / "tools" / "web_domains.txt"
OUTPUT = ROOT / "src" / "tables.rs"
CACHE = Path(tempfile.gettempdir()) / "smashat-tables"

# Majestic Million, CC BY 3.0. It changes daily, so a snapshot is committed.
MAJESTIC = "https://downloads.majestic.com/majestic_million.csv"
WEB_DOMAIN_COUNT = 20_000

GITHUB = "https://raw.githubusercontent.com/"
WORLD = GITHUB + "sigpwned/popular-names-by-country-dataset/eb62e13d4d62dd96cdfae79d293a02066352205f/"
# Name datasets are pinned so that rebuilding is reproducible.
SOURCES = {
    "gmass.html": "https://assets.gmass.co/domains",
    "surnames.csv": GITHUB + "fivethirtyeight/data/4c1ff5e3aef1816ae04af63218015066e186c147/most-common-name/surnames.csv",
    "forenames.csv": GITHUB + "hadley/data-baby-names/b6525579cf7d2816e77fa885299445d15a09c906/baby-names.csv",
    "world-surnames.csv": WORLD + "common-surnames-by-country.csv",
    "world-forenames.csv": WORLD + "common-forenames-by-country.csv",
}

# Ranked by GMass because of its own senders' traffic, but not public mailbox providers.
NOT_MAILBOX = set(
    "allstate.com anz.com dhs.gov edwardjones.com facebook.com farmersagent.com "
    "fema.dhs.gov indeedemail.com kw.com moe.edu.sg morganstanley.com nab.com.au "
    "nic.in pindotmedia.com remax.net shawinc.com statefarm.com ubs.com umich.edu "
    "wellsfargo.com westpac.com.au".split()
)
# Widespread providers chosen by hand, kept even if the ranking omits them.
EXTRA_DOMAINS = (
    "gmail.com yahoo.com hotmail.com outlook.com icloud.com aol.com live.com msn.com "
    "protonmail.com proton.me me.com mac.com googlemail.com yahoo.co.uk hotmail.co.uk outlook.fr "
    "virgilio.it tiscali.it tin.it fastwebnet.it poste.it email.it "
    "free.fr sfr.fr laposte.net gmx.net gmx.com freenet.de terra.com.br bol.com.br "
    "yandex.com zoho.com fastmail.com 126.com sky.com"
).split()
# Endings that are always suffix symbols, however rare they are among websites.
KNOWN_SUFFIXES = (
    ".com .it .org .net .edu .gov .jp .uk .ru .au .cn .de .us .fr .co .cz .br .pl .cc .me "
    ".io .nl .be .tv .ca .ch .in .info .biz .club .xyz .cloud .app .ai .pro .online .dev "
    ".shop .site .tech"
).split()
ROLES = "info admin contact support sales marketing office webmaster postmaster abuse noc security hostmaster".split()

SAMPLES = 400_000
SEED = 1
PROVIDER_SHARE = 0.75

# Must match src/huffman.rs. Addresses are lowercased before encoding, so the
# symbols are printable ASCII without the uppercase letters, then four markers.
ALPHABET = "".join(chr(code) for code in range(32, 127) if not chr(code).isupper())
SYMBOL = {char: index for index, char in enumerate(ALPHABET)}
END, DOMAIN, SUFFIX, ESCAPE = range(len(ALPHABET), len(ALPHABET) + 4)
SYMBOLS = len(ALPHABET) + 4
CLASSES = 33
# Two previous character classes, and whether the '@' has been seen.
STATES = CLASSES * CLASSES * 2

# Most used two-character contexts that get their own table.
PAIR_CONTEXTS = 1024
# Keeps escaped characters affordable although the training data has none.
ESCAPE_PROBABILITY = 2.0**-12


def class_of(char):
    if "a" <= char <= "z":
        return 1 + ord(char) - ord("a")
    if "0" <= char <= "9":
        return 27
    return {".": 28, "_": 29, "-": 30, "@": 31}.get(char, 32)


def fetch(name):
    CACHE.mkdir(exist_ok=True)
    path = CACHE / name
    if not path.exists():
        request = urllib.request.Request(SOURCES[name], headers={"User-Agent": "Mozilla/5.0"})
        with urllib.request.urlopen(request, timeout=120) as response:
            path.write_bytes(response.read())
    return path.read_text(encoding="utf-8-sig")


def rows(name):
    return csv.DictReader(io.StringIO(fetch(name)))


def refresh_domains():
    (CACHE / "gmass.html").unlink(missing_ok=True)
    gmass = dict(
        re.findall(
            r'class="domain-name">([^<]+)</span>\s*<span class="domain-volume">([\d,]+)',
            fetch("gmass.html"),
        )
    )
    if len(gmass) != 100:
        raise SystemExit(f"unexpected ranking size: {len(gmass)}")
    total = sum(int(value.replace(",", "")) for value in gmass.values())
    table = []
    for domain in (set(gmass) | set(EXTRA_DOMAINS)) - NOT_MAILBOX:
        messages = gmass.get(domain, "").replace(",", "")
        share = int(messages or 0) / total
        table.append((max(share, 0.0001), domain, messages))
    table.sort(key=lambda row: (-row[0], row[1]))
    with DOMAIN_CSV.open("w", newline="", encoding="utf-8") as handle:
        writer = csv.writer(handle, lineterminator="\n")
        writer.writerow(["domain", "weight", "gmass_messages"])
        writer.writerows((domain, f"{share:.6f}", g) for share, domain, g in table)


def refresh_sites():
    request = urllib.request.Request(MAJESTIC, headers={"User-Agent": "Mozilla/5.0"})
    sites = []
    # The full list is large and ordered by rank, so stop after the first rows.
    with urllib.request.urlopen(request, timeout=120) as response:
        for row in csv.DictReader(io.TextIOWrapper(response, encoding="utf-8-sig")):
            domain = row["Domain"].lower()
            if all(char in SYMBOL for char in domain):
                sites.append(domain)
            if len(sites) == WEB_DOMAIN_COUNT:
                break
    WEB_DOMAINS.write_text("".join(f"{site}\n" for site in sites), encoding="utf-8", newline="\n")


def ascii_name(name):
    folded = unicodedata.normalize("NFKD", name).encode("ascii", "ignore").decode()
    return re.sub(r"[^a-z]", "", folded.lower())


def weighted(counter):
    names = sorted(name for name in counter if name)
    total, cumulative = 0.0, []
    for name in names:
        total += counter[name]
        cumulative.append(total)
    return names, cumulative


def name_pools():
    surnames, forenames = Counter(), Counter()
    for row in rows("surnames.csv"):
        if row["name"] != "ALL OTHER NAMES":
            surnames[ascii_name(row["name"])] += int(row["count"])
    for row in rows("forenames.csv"):
        if int(row["year"]) >= 1950:
            forenames[ascii_name(row["name"])] += float(row["percent"])
    pools = []
    for american, world in ((forenames, "world-forenames.csv"), (surnames, "world-surnames.csv")):
        international = Counter(ascii_name(row["Romanized Name"]) for row in rows(world))
        pools.append((weighted(american), weighted(international)))
    return pools


def suffix_of(domain):
    labels = domain.split(".")
    if len(labels) > 2 and len(labels[-1]) == 2 and labels[-2] in {
        "co", "com", "net", "org", "ac", "gov", "edu", "ne", "or", "gob",
    }:
        return f".{labels[-2]}.{labels[-1]}"
    return "." + labels[-1]


def synthetic_local(rng, pools):
    def pick(pool):
        names, cumulative = pool[0] if rng.random() < 0.7 else pool[1]
        return rng.choices(names, cum_weights=cumulative)[0]

    if rng.random() < 0.04:
        return rng.choice(ROLES)
    first, last = pick(pools[0]), pick(pools[1])
    local = rng.choices(
        [
            f"{first}.{last}", f"{first}{last}", f"{first[0]}{last}", first, last,
            f"{first}_{last}", f"{first}{last[0]}", f"{first[0]}.{last}", f"{last}.{first}",
            f"{first}-{last}", f"{last}{first[0]}",
        ],
        weights=[26, 16, 15, 11, 8, 6, 6, 5, 3, 2, 2],
    )[0]
    if rng.random() < 0.35:
        kind = rng.random()
        if kind < 0.25:
            local += str(rng.randint(1950, 2012))
        elif kind < 0.65:
            local += f"{rng.randrange(100):02d}"
        else:
            local += str(rng.randint(1, 999))
    return local


def code_lengths(weights):
    total = sum(weights)
    # The floor bounds the longest code.
    heap = [(max(w / total, 2.0**-16), i, [i]) for i, w in enumerate(weights)]
    heapq.heapify(heap)
    lengths = [0] * len(weights)
    tie = len(heap)
    while len(heap) > 1:
        first, _, a = heapq.heappop(heap)
        second, _, b = heapq.heappop(heap)
        for symbol in a + b:
            lengths[symbol] += 1
        heapq.heappush(heap, (first + second, tie, a + b))
        tie += 1
    assert max(lengths) <= 24
    return "".join(chr(ord("0") + length) for length in lengths)


def train(weights, suffixes, sites):
    """Count the symbols following each two-character state."""
    rng = random.Random(SEED)
    pools = name_pools()
    domains = list(weights)
    provider_weights = list(weights.values())
    known = set(suffixes)
    counts = [[0] * SYMBOLS for _ in range(STATES)]
    for _ in range(SAMPLES):
        text = synthetic_local(rng, pools)
        if rng.random() < PROVIDER_SHARE:
            domain = rng.choices(domains, weights=provider_weights)[0]
        else:
            domain = rng.choice(sites)
        if domain in weights:
            ending = DOMAIN
        else:
            suffix = suffix_of(domain)
            if suffix in known:
                text += "@" + domain[: -len(suffix)]
                ending = SUFFIX
            else:
                text += "@" + domain
                ending = END
        previous, last, in_domain = 0, 0, 0
        for char in text:
            counts[state_of(previous, last, in_domain)][SYMBOL[char]] += 1
            previous, last = last, class_of(char)
            in_domain |= char == "@"
        counts[state_of(previous, last, in_domain)][ending] += 1
    return counts


def state_of(previous, last, in_domain):
    return (previous * CLASSES + last) * 2 + in_domain


def smoothed(counts, prior, strength):
    """Probabilities of `counts`, backing off to `prior` where there is little data."""
    seen = sum(counts)
    return [(c + strength * p) / (seen + strength) for c, p in zip(counts, prior)]


def context_tables(counts):
    """Return the distinct code tables and the table used by each state."""
    overall = [sum(column) + 1 for column in zip(*counts)]
    total = sum(overall)
    overall = [c / total for c in overall]
    # A state of the last character alone adds up all the previous ones.
    single = {}
    for state, row in enumerate(counts):
        key = state % (CLASSES * 2)
        single[key] = [a + b for a, b in zip(single.get(key, [0] * SYMBOLS), row)]
    single = {key: smoothed(row, overall, 2) for key, row in single.items()}

    busiest = sorted(range(STATES), key=lambda s: (-sum(counts[s]), s))[:PAIR_CONTEXTS]
    busiest = set(busiest)
    tables, indices = {}, []
    for state in range(STATES):
        probabilities = single[state % (CLASSES * 2)]
        if state in busiest:
            probabilities = smoothed(counts[state], probabilities, 8)
        probabilities = list(probabilities)
        probabilities[ESCAPE] = max(probabilities[ESCAPE], ESCAPE_PROBABILITY)
        indices.append(tables.setdefault(code_lengths(probabilities), len(tables)))
    return list(tables), indices


def flat_code():
    """Code for random-looking addresses, where letters and digits cost the same."""
    weights = [0.01] * SYMBOLS
    for char in "abcdefghijklmnopqrstuvwxyz0123456789":
        weights[SYMBOL[char]] = 1.0
    for char in "._-@":
        weights[SYMBOL[char]] = 0.25
    weights[END], weights[DOMAIN], weights[SUFFIX] = 0.1, 1.0, 1.0
    return code_lengths(weights)


def rust_strings(name, doc, values):
    lines = "".join(f'    "{value}",\n' for value in values)
    return f"/// {doc}\n#[rustfmt::skip]\npub(crate) const {name}: [&str; {len(values)}] = [\n{lines}];\n\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--refresh-domains", action="store_true")
    parser.add_argument("--refresh-sites", action="store_true")
    CACHE.mkdir(exist_ok=True)
    arguments = parser.parse_args()
    if arguments.refresh_domains:
        refresh_domains()
    if arguments.refresh_sites:
        refresh_sites()

    with DOMAIN_CSV.open(newline="", encoding="utf-8") as handle:
        weights = {row["domain"]: float(row["weight"]) for row in csv.DictReader(handle)}

    sites = WEB_DOMAINS.read_text(encoding="utf-8").split()
    frequency = Counter(suffix_of(site) for site in sites)
    suffixes = [s for s, _ in frequency.most_common(80)]
    suffixes += [s for s in KNOWN_SUFFIXES if s not in suffixes]

    tables, indices = context_tables(train(weights, suffixes, sites))

    source = (
        "// Generated by tools/generate_huffman_tables.py; do not edit.\n"
        "// These tables are part of the wire format.\n\n"
    )
    source += rust_strings(
        "MAIL_DOMAINS", "Mailbox domains encoded as a single Huffman symbol.",
        ["@" + domain for domain in weights],
    )
    source += rust_strings("WEB_SUFFIXES", "Domain endings encoded as a single Huffman symbol.", suffixes)
    rows = "".join(
        "    " + "".join(f"{i}, " for i in indices[start : start + 16]).rstrip() + "\n"
        for start in range(0, STATES, 16)
    )
    source += (
        "/// The entry of [`CODE_TABLES`] used in each state.\n"
        f"#[rustfmt::skip]\npub(crate) const CONTEXT_TABLES: [u16; {STATES}] = [\n{rows}];\n\n"
        "/// Canonical Huffman code lengths, stored as `b'0' + length`.\n"
        f"#[rustfmt::skip]\npub(crate) const CODE_TABLES: [&[u8; {SYMBOLS}]; {len(tables)}] = [\n"
        + "".join(f'    b"{table}",\n' for table in tables)
        + "];\n"
    )
    for name, values in (
        ("FLAT_CODES", flat_code()),
        ("DOMAIN_CODES", code_lengths(list(weights.values()))),
        ("SUFFIX_CODES", code_lengths([frequency[s] + 1 for s in suffixes])),
    ):
        source += f'\n#[rustfmt::skip]\npub(crate) const {name}: &[u8; {len(values)}] =\n    b"{values}";\n'
    OUTPUT.write_text(source, encoding="utf-8", newline="\n")
    print(f"{len(weights)} domains, {len(suffixes)} suffixes, {OUTPUT.stat().st_size} bytes")


if __name__ == "__main__":
    main()

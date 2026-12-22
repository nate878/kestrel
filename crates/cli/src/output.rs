//! The CLI's output style (`crates/cli/README.md`): addresses in full in groups of four,
//! amounts aligned on their decimal point, colour only on a terminal without `NO_COLOR`, and in
//! a devnet build the header `◆ Kestrel · DEVNET` first on every stream (wallet-trust X1e). The
//! look itself is `ui`'s.

use std::io::{self, IsTerminal as _, Write};
use std::sync::atomic::{AtomicBool, Ordering};

/// Base units in one KSTL (execution F2).
pub const UNIT: u64 = 1_000_000_000;
/// The label every output of a devnet build starts with (X1e).
pub const DEVNET: &str = "DEVNET";

/// Whether this build runs on the machine's devnet (X1a).
pub const fn devnet() -> bool {
    cfg!(feature = "devnet")
}

/// An address in full, in groups of four characters (the design's address rule).
pub fn group(address: &str) -> String {
    address
        .as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Amounts in KSTL, each with the fewest decimals it needs and at least two, the integer parts
/// right-aligned so the decimal points line up (owner, 2026-12-16; decision 0054).
pub fn amounts(units: &[u64]) -> Vec<String> {
    let whole: Vec<String> = units.iter().map(|u| thousands(u / UNIT)).collect();
    let width = whole.iter().map(String::len).max().unwrap_or(0);
    units
        .iter()
        .zip(whole)
        .map(|(u, w)| {
            let frac = format!("{:09}", u % UNIT);
            let frac = frac.trim_end_matches('0');
            format!("{w:>width$}.{frac:0<2} KSTL")
        })
        .collect()
}

/// One amount, as [`amounts`] shows it alone.
pub fn amount(units: u64) -> String {
    amounts(&[units]).remove(0)
}

pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// An amount typed in KSTL ("5", "5.25", "0.000000001"), in base units. Commas are allowed
/// between thousands.
pub fn parse_amount(text: &str) -> Result<u64, String> {
    let bad = || format!("{text} is not an amount in KSTL, such as 5 or 0.25.");
    let clean: String = text.chars().filter(|c| *c != ',').collect();
    let (whole, frac) = clean.split_once('.').unwrap_or((&clean, ""));
    if (whole.is_empty() && frac.is_empty())
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(bad());
    }
    if frac.len() > 9 {
        return Err(format!(
            "{text} has more than 9 decimals; 1 KSTL is 10⁹ base units."
        ));
    }
    let whole: u64 = if whole.is_empty() {
        0
    } else {
        whole.parse().map_err(|_| bad())?
    };
    let frac: u64 = format!("{frac:0<9}").parse().map_err(|_| bad())?;
    let units = whole
        .checked_mul(UNIT)
        .and_then(|w| w.checked_add(frac))
        .ok_or_else(bad)?;
    if units == 0 {
        return Err("The amount must be more than zero.".into());
    }
    Ok(units)
}

/// P2's freshness mark for a result whose header's certified time is `header_ms`, read
/// against the local clock `now_ms`: `None` when fresh (within 60 s).
pub fn stale_mark(header_ms: u64, now_ms: u64) -> Option<String> {
    const F: u64 = 60_000;
    if now_ms > header_ms.saturating_add(F) {
        Some(format!(
            "(stale: newest verified block is {} old; the chain may be halted or nodes behind)",
            span(now_ms - header_ms)
        ))
    } else if header_ms > now_ms.saturating_add(F) {
        Some(format!(
            "(stale: your clock is {} behind the chain; check the system time)",
            span(header_ms - now_ms)
        ))
    } else {
        None
    }
}

pub fn span(ms: u64) -> String {
    let s = ms / 1_000;
    match s {
        0..120 => format!("{s} s"),
        120..7_200 => format!("{} min", s / 60),
        _ => format!("{} h", s / 3_600),
    }
}

/// The local clock in milliseconds since 1970, for P2's comparison only.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// A block's certified time as `YYYY-MM-DD HH:MM UTC`.
pub fn utc(ms: u64) -> String {
    let secs = ms / 1_000;
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rem = secs % 86_400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rem / 3_600,
        rem % 3_600 / 60
    )
}

/// Where text goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Out,
    Err,
    /// The controlling terminal, for prompts and the words.
    Tty,
}

static OUT_LABELLED: AtomicBool = AtomicBool::new(false);
/// `--json`: the label stays the bare `DEVNET` line, with no header (owner: JSON unchanged).
static JSON: AtomicBool = AtomicBool::new(false);

/// Records `--json` for the labels; set once, after parsing.
pub fn set_json(json: bool) {
    JSON.store(json, Ordering::SeqCst);
}

/// The header every text stream starts with, then a blank line: `◆ Kestrel · DEVNET` in a
/// devnet build (X1e), `Kestrel` otherwise; dim on a terminal.
pub fn header(stream: Stream) -> String {
    format!(
        "{}\n\n",
        crate::ui::title(crate::ui::Ink::of(stream), title_text())
    )
}

/// `Kestrel · DEVNET` in a devnet build, `Kestrel` otherwise (X1e).
pub const fn title_text() -> &'static str {
    if devnet() {
        "Kestrel · DEVNET"
    } else {
        "Kestrel"
    }
}
static ERR_LABELLED: AtomicBool = AtomicBool::new(false);
/// Every stream that is a terminal shares one label: they all reach the same screen.
static TERMINAL_LABELLED: AtomicBool = AtomicBool::new(false);

impl Stream {
    pub fn is_terminal(self) -> bool {
        match self {
            Self::Out => io::stdout().is_terminal(),
            Self::Err => io::stderr().is_terminal(),
            Self::Tty => true,
        }
    }

    /// Colour only on a terminal, and never with `NO_COLOR` set or `TERM=dumb`.
    pub fn colour(self) -> bool {
        self.is_terminal()
            && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
            && std::env::var_os("TERM").is_none_or(|t| t != "dumb")
    }

    /// The stream's first text (X1e): the header in text, or with `--json` the `DEVNET` line in
    /// a devnet build and nothing otherwise. Once per stream; terminals share one.
    pub fn label(self) -> String {
        let json = JSON.load(Ordering::SeqCst);
        if json && !devnet() {
            return String::new();
        }
        let flag = if self.is_terminal() {
            &TERMINAL_LABELLED
        } else if self == Self::Out {
            &OUT_LABELLED
        } else {
            &ERR_LABELLED
        };
        if flag.swap(true, Ordering::SeqCst) {
            String::new()
        } else {
            self.first_text()
        }
    }

    /// What [`Stream::label`] writes first, whether or not it was written: after the screen is
    /// cleared, it is written again.
    pub fn first_text(self) -> String {
        if JSON.load(Ordering::SeqCst) {
            if devnet() {
                format!("{DEVNET}\n")
            } else {
                String::new()
            }
        } else {
            header(self)
        }
    }

    /// Takes the stream's label for a screen that writes its own title line (the home
    /// screen): true if it was not written yet, so the caller writes it now.
    pub fn claim_label(self) -> bool {
        let flag = if self.is_terminal() {
            &TERMINAL_LABELLED
        } else if self == Self::Out {
            &OUT_LABELLED
        } else {
            &ERR_LABELLED
        };
        !flag.swap(true, Ordering::SeqCst)
    }

    /// Writes `text`, after the label if this is the stream's first text.
    pub fn write(self, text: &str) -> io::Result<()> {
        let label = self.label();
        let write = |w: &mut dyn Write| {
            w.write_all(label.as_bytes())?;
            w.write_all(text.as_bytes())?;
            w.flush()
        };
        match self {
            Self::Out => write(&mut io::stdout().lock()),
            Self::Err => write(&mut io::stderr().lock()),
            Self::Tty => write(&mut std::fs::OpenOptions::new().write(true).open("/dev/tty")?),
        }
    }
}

/// A writer for a [`Stream`], labelled as it is.
pub struct Labelled(pub Stream);

impl Write for Labelled {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(&String::from_utf8_lossy(buf))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Prints a line on standard output; a closed output is ignored (there is nowhere to say so).
pub fn out(text: &str) {
    let _ = Stream::Out.write(&format!("{text}\n"));
}

/// Prints a line on standard error.
pub fn err(text: &str) {
    let _ = Stream::Err.write(&format!("{text}\n"));
}

/// One JSON object for `--json`, with `"network": "DEVNET"` in a devnet build (X1e).
pub fn json(mut value: serde_json::Value) -> String {
    if devnet()
        && let Some(map) = value.as_object_mut()
    {
        map.insert("network".into(), DEVNET.into());
    }
    value.to_string()
}

#[cfg(test)]
#[path = "output_tests.rs"]
pub(crate) mod tests;

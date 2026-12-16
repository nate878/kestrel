//! The CLI's look (`crates/cli/README.md`, output style; owner, 2026-12-16): a dim header, dim
//! section rules, a two-space margin, prose wrapped at the terminal's width (at most 60
//! columns), a `◆` title, `?` prompts, `✔` green, `!` yellow and `✗` red marks, label columns and amounts
//! aligned. Colour only on a terminal without `NO_COLOR`; `--json` never passes through here.

use std::io::{self, Write};

use crate::output::Stream;

/// The layout's widest line.
pub const MAX: usize = 60;
const MARGIN: &str = "  ";

/// Whether a text is painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Plain,
    Styled,
}
pub use Ink::{Plain, Styled};

impl Ink {
    pub fn of(stream: Stream) -> Self {
        if stream.colour() { Styled } else { Plain }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Style {
    Ok,
    Warn,
    Err,
    Dim,
    Bold,
    Accent,
}

pub fn paint(ink: Ink, style: Style, text: &str) -> String {
    if ink == Plain {
        return text.to_owned();
    }
    let code = match style {
        Style::Ok => "32",
        Style::Warn => "33",
        Style::Err => "31",
        Style::Dim => "2",
        Style::Bold => "1",
        Style::Accent => "36",
    };
    format!("\x1b[{code}m{text}\x1b[0m")
}

/// The layout's width: the terminal's columns, at most [`MAX`]; [`MAX`] when not a terminal.
pub fn width() -> usize {
    terminal_columns().map_or(MAX, |c| c.min(MAX))
}

fn terminal_columns() -> Option<usize> {
    use std::os::fd::AsRawFd as _;
    // SAFETY: `TIOCGWINSZ` writes one `winsize` into the struct passed; stdout's descriptor is
    // valid for the process's life.
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    let fd = io::stdout().as_raw_fd();
    if unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut size) } == 0 && size.ws_col > 0 {
        return Some(usize::from(size.ws_col));
    }
    std::env::var("COLUMNS").ok()?.parse().ok()
}

/// `◆ Kestrel · rest`: the `◆` in the accent colour, `Kestrel` bold, the rest dim.
pub fn title(ink: Ink, text: &str) -> String {
    let (name, rest) = text.split_at(text.find(' ').unwrap_or(text.len()));
    format!(
        "{MARGIN}{} {}{}",
        paint(ink, Style::Accent, "◆"),
        paint(ink, Style::Bold, name),
        if rest.is_empty() {
            String::new()
        } else {
            paint(ink, Style::Dim, rest)
        }
    )
}

/// `── Title ────`, dim, across `width`.
pub fn rule(ink: Ink, title: &str, width: usize) -> String {
    let head = format!("── {title} ");
    let fill = width.saturating_sub(MARGIN.len() + head.chars().count());
    format!(
        "{MARGIN}{}",
        paint(ink, Style::Dim, &format!("{head}{}", "─".repeat(fill)))
    )
}

/// `text` wrapped at `width`, each line indented by `indent` spaces.
pub fn wrap(text: &str, indent: usize, width: usize) -> String {
    let pad = " ".repeat(indent);
    let room = width.saturating_sub(indent).max(20);
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > room {
            lines.push(format!("{pad}{line}"));
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(format!("{pad}{line}"));
    }
    lines.join("\n")
}

/// `  Label  value`, the label padded to `label_width`.
pub fn field(label: &str, label_width: usize, value: &str) -> String {
    format!("{MARGIN}{label:<label_width$}  {value}")
}

/// An address as a field, in groups of four: 16, 8 or 4 groups a line, the most that fit in
/// `width`, the lines after the first aligned under it.
pub fn field_address(label: &str, label_width: usize, address: &str, width: usize) -> String {
    let grouped = crate::output::group(address);
    let groups: Vec<&str> = grouped.split(' ').collect();
    let indent = MARGIN.len() + label_width + 2;
    let per_line = [16, 8, 4]
        .into_iter()
        .find(|g| indent + 5 * g - 1 <= width)
        .unwrap_or(4);
    let lines: Vec<String> = groups.chunks(per_line).map(|c| c.join(" ")).collect();
    let mut out = field(label, label_width, &lines[0]);
    for line in &lines[1..] {
        out.push('\n');
        out.push_str(&" ".repeat(indent));
        out.push_str(line);
    }
    out
}

/// The 24 words in a numbered four-column grid, written straight to `out` with no copy of
/// a word in between (crypto Z1).
pub fn write_words(out: &mut dyn Write, words: &[&str]) -> io::Result<()> {
    for (row, chunk) in words.chunks(4).enumerate() {
        out.write_all(MARGIN.as_bytes())?;
        for (col, word) in chunk.iter().enumerate() {
            if col > 0 {
                out.write_all(b"   ")?;
            }
            write!(out, "{:>2} {word}", row * 4 + col + 1)?;
            if col + 1 < chunk.len() {
                for _ in word.len()..8 {
                    out.write_all(b" ")?;
                }
            }
        }
        out.write_all(b"\n")?;
    }
    out.flush()
}

pub fn ok(ink: Ink, text: &str) -> String {
    marked(paint(ink, Style::Ok, "✔"), text)
}

pub fn warn(ink: Ink, text: &str) -> String {
    marked(paint(ink, Style::Warn, "!"), text)
}

pub fn bad(ink: Ink, text: &str) -> String {
    marked(paint(ink, Style::Err, "✗"), text)
}

/// `mark text`, the text wrapped at the layout's width and aligned after the mark.
fn marked(mark: String, text: &str) -> String {
    format!("{MARGIN}{mark} {}", wrap(text, 4, width()).trim_start())
}

/// `? text`, wrapped at the layout's width, the answer typed after its last line.
pub fn prompt(text: &str) -> String {
    prompt_at(text, width())
}

pub fn prompt_at(text: &str, width: usize) -> String {
    let wrapped = wrap(text, 4, width);
    let tail = if text.ends_with(' ') { " " } else { "" };
    format!("{MARGIN}? {}{tail}", wrapped.trim_start())
}

/// `dialoguer`'s look, in ours: `? prompt`, `❯` on the chosen item, `✔` once answered, in the
/// two-space margin. Its colours follow `console`, which `main` turns off as ours are.
pub fn prompt_theme() -> dialoguer::theme::ColorfulTheme {
    use console::style;
    dialoguer::theme::ColorfulTheme {
        prompt_prefix: style(format!("{MARGIN}?")).cyan(),
        success_prefix: style(format!("{MARGIN}✔")).green(),
        error_prefix: style(format!("{MARGIN}✗")).red(),
        active_item_prefix: style(format!("{MARGIN}  ❯")).cyan(),
        inactive_item_prefix: style(format!("{MARGIN}   ")),
        ..dialoguer::theme::ColorfulTheme::default()
    }
}

/// Secondary text: dim, in the margin, wrapped.
pub fn note(ink: Ink, text: &str, width: usize) -> String {
    paint(ink, Style::Dim, &wrap(text, MARGIN.len(), width))
}

/// An error: `✗` and what happened, then (dim) what to do: the message's first sentence, then
/// the rest.
pub fn error(ink: Ink, text: &str, width: usize) -> String {
    let split = text
        .match_indices(". ")
        .map(|(i, _)| i + 1)
        .find(|&i| text[i + 1..].starts_with(|c: char| c.is_ascii_uppercase()));
    let (what, todo) = match split {
        Some(i) => (&text[..i], text[i..].trim()),
        None => (text, ""),
    };
    let mut out = format!(
        "{MARGIN}{} {}",
        paint(ink, Style::Err, "✗"),
        wrap(what, 0, width.saturating_sub(4)).replace('\n', "\n    ")
    );
    if !todo.is_empty() {
        out.push('\n');
        out.push_str(&paint(ink, Style::Dim, &wrap(todo, 4, width)));
    }
    out
}

#[cfg(test)]
#[path = "ui_tests.rs"]
mod tests;

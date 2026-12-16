//! `kestrel wallet create` and `kestrel wallet restore` (plan Task 11; decision 0054 D-5).
//!
//! The words are shown on the terminal only, never on the command's output (text or `--json`),
//! in a log or in an error. The wallet's keys are sealed under a passphrase in
//! `~/.kestrel/wallet`, an owner-only directory (`kestrel_wallet::keys`).

use std::fs::File;
use std::io::{self, IsTerminal as _, Read, Write};
use std::os::fd::AsFd as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Subcommand;
use commonware_runtime::{Runner as _, tokio};
use kestrel_crypto::address::Address;
use kestrel_crypto::kdf::Phrase;
use kestrel_wallet::keys::Keys;
use zeroize::Zeroizing;

use crate::output::Stream;
use crate::ui;

#[derive(Subcommand)]
pub enum Command {
    /// Create a new wallet. Shows its 24 words once, asks for three of them back, then offers a
    /// separate recovery phrase.
    #[command(after_help = "Example:\n  kestrel wallet create")]
    Create,
    /// Restore a wallet from its 24 words (and its separate recovery phrase, if it has one).
    #[command(
        after_help = "Examples:\n  kestrel wallet restore\n  printf '%s\\n' \"$WORDS\" n \"$PASS\" \"$PASS\" | kestrel wallet restore"
    )]
    Restore,
}

/// A message for the person running the command.
#[derive(Debug)]
pub struct Error(String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn fail(what: impl std::fmt::Display) -> Error {
    Error(what.to_string())
}

/// Reads the answer to a prompt; `hidden`, without echo.
pub type Ask<'a> = Box<dyn FnMut(&str, bool) -> io::Result<Zeroizing<String>> + Send + 'a>;

/// Where prompts and the words go, and how answers are read.
pub struct Term<'a> {
    pub out: Box<dyn Write + Send + 'a>,
    pub ask: Ask<'a>,
    /// Whether what is shown is painted.
    pub ink: ui::Ink,
    /// A person at a terminal (stdin and stderr both terminals): arrow-key choices and edited
    /// answers through `dialoguer`. Scripts keep one answer per line.
    pub interactive: bool,
    /// Answers come from the controlling terminal (stdin is one), even when stderr is not.
    pub tty: bool,
}

/// The longest answer read: a phrase is at most 512 bytes (crypto K1).
const ANSWER_MAX: usize = 1_024;

/// One line, read a byte at a time (no read-ahead buffer keeps a copy) into a zeroizing buffer
/// that never grows, so no copy of a secret is left behind in Kestrel's code (crypto Z1).
fn read_line_raw(input: &mut impl Read) -> io::Result<Zeroizing<String>> {
    let mut line = Zeroizing::new(Vec::with_capacity(ANSWER_MAX));
    let mut byte = Zeroizing::new([0u8; 1]);
    loop {
        if input.read(&mut *byte)? != 1 {
            // The end of the input before any answer: no answer will come (a prompt that asks
            // again must not loop on it).
            if line.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "no more answers",
                ));
            }
            break;
        }
        if byte[0] == b'\n' {
            break;
        }
        if line.len() == ANSWER_MAX {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the answer is too long",
            ));
        }
        line.push(byte[0]);
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    String::from_utf8(std::mem::take(&mut *line))
        .map(Zeroizing::new)
        .map_err(|e| {
            drop(Zeroizing::new(e.into_bytes()));
            io::Error::new(io::ErrorKind::InvalidData, "the answer is not UTF-8")
        })
}

impl Term<'static> {
    /// The terminal when standard input is one; otherwise a script's answers, one per line
    /// on standard input, even when a terminal is there.
    pub fn answers() -> Result<Self, Error> {
        if io::stdin().is_terminal() {
            Term::tty().ok_or_else(|| fail("Cannot open the terminal (/dev/tty)."))
        } else {
            Term::stdin().map_err(|e| fail(format!("Cannot read standard input: {e}.")))
        }
    }

    /// The controlling terminal, if there is one: hidden answers through `rpassword` (its
    /// buffer zeroizes itself), the others unbuffered.
    fn tty() -> Option<Self> {
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/tty")
            .ok()?;
        // In a devnet build the terminal's first text is the label (X1e).
        write!(out, "{}", Stream::Tty.label()).ok()?;
        let mut prompt_out = out.try_clone().ok()?;
        let mut input = File::open("/dev/tty").ok()?;
        Some(Self {
            ink: ui::Ink::of(Stream::Tty),
            interactive: io::stderr().is_terminal(),
            tty: true,
            out: Box::new(out),
            ask: Box::new(move |prompt, hidden| {
                if hidden {
                    return rpassword::prompt_password(prompt).map(Zeroizing::new);
                }
                write!(prompt_out, "{prompt}")?;
                prompt_out.flush()?;
                read_line_raw(&mut input)
            }),
        })
    }

    /// For scripts: prompts on standard error, answers from standard input, one per line, read
    /// unbuffered from its descriptor.
    fn stdin() -> io::Result<Self> {
        let mut input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
        Ok(Self {
            ink: ui::Ink::of(Stream::Err),
            interactive: false,
            tty: false,
            // Labelled as standard error is (X1e).
            out: Box::new(crate::output::Labelled(Stream::Err)),
            ask: Box::new(move |prompt, _hidden| {
                Stream::Err.write(prompt)?;
                read_line_raw(&mut input)
            }),
        })
    }
}

impl Term<'_> {
    pub fn ask(&mut self, prompt: &str, hidden: bool) -> Result<Zeroizing<String>, Error> {
        (self.ask)(&ui::prompt(prompt), hidden)
            .map_err(|e| fail(format!("Cannot read your answer: {e}.")))
    }

    /// A yes-or-no choice: arrow keys at a terminal, with nothing chosen until an arrow key
    /// chooses (Enter alone does nothing; Codex 10f) and Escape as no; otherwise `prompt [y/n]`
    /// read as a line, asked again until y or n (the end of the answers stops).
    pub fn choose(&mut self, prompt: &str, yes: &str, no: &str) -> Result<bool, Error> {
        if self.interactive {
            return self.select(prompt, yes, no);
        }
        loop {
            match self.ask(&format!("{prompt} [y/n] "), false)?.trim() {
                "y" | "Y" => return Ok(true),
                "n" | "N" => return Ok(false),
                _ => self.show(&format!("{}\n", ui::warn(self.ink, "Answer y or n.")))?,
            }
        }
    }

    /// As [`Term::choose`], but a line that is neither y nor n is a no: `send`'s confirmation
    /// fails closed (Codex 10f).
    pub fn choose_once(&mut self, prompt: &str, yes: &str, no: &str) -> Result<bool, Error> {
        if self.interactive {
            return self.select(prompt, yes, no);
        }
        Ok(matches!(
            self.ask(&format!("{prompt} [y/n] "), false)?.trim(),
            "y" | "Y"
        ))
    }

    fn select(&mut self, prompt: &str, yes: &str, no: &str) -> Result<bool, Error> {
        dialoguer::Select::with_theme(&crate::ui::prompt_theme())
            .with_prompt(prompt)
            .items([yes, no])
            .interact_on_opt(&console::Term::stderr())
            .map(|chosen| chosen == Some(0))
            .map_err(|e| fail(format!("Cannot read your answer: {e}.")))
    }

    /// An answer typed at a terminal and checked by `check` as it is entered (asked again until
    /// it passes); `None` when not at a terminal.
    pub fn typed<T>(
        &mut self,
        prompt: &str,
        check: impl Fn(&str) -> Result<T, String>,
    ) -> Result<Option<T>, Error> {
        if !self.interactive {
            // At the terminal without a drawable stderr: one line, checked, asked again.
            if !self.tty {
                return Ok(None);
            }
            loop {
                let text = self.ask(&format!("{prompt}: "), false)?;
                match check(text.trim()) {
                    Ok(value) => return Ok(Some(value)),
                    Err(why) => self.show(&format!("{}\n", ui::warn(self.ink, &why)))?,
                }
            }
        }
        let text: String = dialoguer::Input::with_theme(&crate::ui::prompt_theme())
            .with_prompt(prompt)
            .validate_with(|t: &String| check(t).map(|_| ()))
            .interact_text_on(&console::Term::stderr())
            .map_err(|e| fail(format!("Cannot read your answer: {e}.")))?;
        check(&text).map(Some).map_err(fail)
    }

    pub fn show(&mut self, text: &str) -> Result<(), Error> {
        self.out
            .write_all(text.as_bytes())
            .and_then(|()| self.out.flush())
            .map_err(|e| fail(format!("Cannot write to the terminal: {e}.")))
    }
}

pub fn run(command: Command, json: bool) -> ExitCode {
    let result = wallet_dir().and_then(|dir| {
        let mut stdout = crate::output::Labelled(Stream::Out);
        match command {
            Command::Create => {
                let tty = io::stdin().is_terminal().then(Term::tty).flatten();
                let mut term = tty.ok_or_else(|| {
                    fail("kestrel wallet create needs a terminal, to show the 24 words. In a script, use kestrel wallet restore.")
                })?;
                create(&dir, &mut term, &mut stdout, json, &mut |bytes| {
                    getrandom::fill(bytes)
                        .map_err(|e| fail(format!("Cannot draw randomness: {e}.")))
                })
            }
            Command::Restore => restore(&dir, &mut Term::answers()?, &mut stdout, json),
        }
    });
    crate::finish(result.map_err(crate::account::Failed::from), json)
}

/// `~/.kestrel/wallet`.
pub fn wallet_dir() -> Result<PathBuf, Error> {
    let home = std::env::var_os("HOME").ok_or_else(|| fail("HOME is not set."))?;
    Ok(PathBuf::from(home).join(".kestrel").join("wallet"))
}

/// Creates `~/.kestrel` and then `dir` in it, each owner-only if missing, never through a
/// link. Each must be a directory owned by this user: `dir` only it can open, `~/.kestrel` only
/// it can change, so nobody else can swap `dir`. It must exist before the runtime starts, which
/// then makes it durable (decision 0054).
pub fn prepare(dir: &Path) -> Result<(), Error> {
    if let Some(parent) = dir.parent() {
        prepare_parent(parent)?;
    }
    own_dir(dir, 0o077)
}

/// Creates `~/.kestrel` owner-only if missing; it must be this user's, only it can change.
pub fn prepare_parent(path: &Path) -> Result<(), Error> {
    own_dir(path, 0o022)
}

fn own_dir(path: &Path, forbidden: u32) -> Result<(), Error> {
    use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _};
    // SAFETY: `geteuid` takes no arguments and cannot fail.
    let uid = unsafe { libc::geteuid() };
    match std::fs::DirBuilder::new().mode(0o700).create(path) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {
            return Err(fail(format!("Cannot create {}: {e}.", path.display())));
        }
        _ => {}
    }
    let meta = std::fs::symlink_metadata(path)
        .map_err(|e| fail(format!("Cannot read {}: {e}.", path.display())))?;
    if !meta.is_dir() || meta.uid() != uid || meta.permissions().mode() & forbidden != 0 {
        return Err(fail(format!(
            "{} must be your own directory, only you can change (chmod 700 {0}). Nothing was changed.",
            path.display()
        )));
    }
    Ok(())
}

/// Runs `f` on CW's runtime with its storage in `dir`.
pub fn with_runtime<F, Fut, T>(dir: &Path, f: F) -> Result<T, Error>
where
    F: FnOnce(tokio::Context) -> Fut + Send + 'static,
    Fut: Future<Output = T> + Send,
    T: Send + 'static,
{
    prepare(dir)?;
    let config = tokio::Config::new().with_storage_directory(dir);
    Ok(tokio::Runner::new(config).start(f))
}

fn refuse_existing(dir: &Path) -> Result<(), Error> {
    let exists = with_runtime(dir, |ctx| async move { Keys::exists(ctx).await })?
        .map_err(|e| fail(format!("{e}.")))?;
    if exists {
        return Err(fail(format!(
            "A wallet already exists in {}. Nothing was changed.",
            dir.display()
        )));
    }
    Ok(())
}

/// The wizard's progress on the terminal: `✔ n/3 what`.
fn step(term: &mut Term<'_>, n: u8, what: &str) -> Result<(), Error> {
    let line = ui::ok(term.ink, &format!("{n}/3 {what}"));
    term.show(&format!("{line}\n"))
}

/// The section's rule, after the header the terminal's first text carries.
fn section(term: &mut Term<'_>, title: &str) -> Result<(), Error> {
    term.show(&format!("{}\n\n", ui::rule(term.ink, title, ui::width())))
}

pub fn create(
    dir: &Path,
    term: &mut Term<'_>,
    stdout: &mut dyn Write,
    json: bool,
    entropy: &mut dyn FnMut(&mut [u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    refuse_existing(dir)?;
    // All randomness is drawn before any word is shown, so none can fail after.
    let mut draws = Zeroizing::new([[0u8; 32]; 2]);
    let mut picks = [0u8; 2];
    for draw in draws.iter_mut() {
        entropy(draw)?;
    }
    entropy(&mut picks)?;
    section(term, "New wallet")?;
    let (spending, checked) = new_phrase(term, &draws[0], picks[0], "your wallet")?;
    step(term, 1, "Words written down")?;
    step(
        term,
        2,
        if checked {
            "Words checked"
        } else {
            "Check skipped"
        },
    )?;
    let note = ui::note(
        term.ink,
        "A separate recovery phrase takes the account back if your words are lost or stolen.",
        ui::width(),
    );
    term.show(&format!("{note}\n"))?;
    let recovery = yes(term, "Add a separate recovery phrase?")?
        .then(|| new_phrase(term, &draws[1], picks[1], "your recovery phrase").map(|(p, _)| p))
        .transpose()?;
    let passphrase = passphrase(term)?;
    let address = save(dir, passphrase, spending, recovery)?;
    step(term, 3, "Saved")?;
    print_address(stdout, json, "Wallet created", &address)
}

pub fn restore(
    dir: &Path,
    term: &mut Term<'_>,
    stdout: &mut dyn Write,
    json: bool,
) -> Result<(), Error> {
    refuse_existing(dir)?;
    section(term, "Restore wallet")?;
    let spending = read_phrase(term, "Your 24 words: ")?;
    let recovery = yes(term, "Does this wallet have a separate recovery phrase?")?
        .then(|| read_phrase(term, "Your recovery phrase's 24 words: "))
        .transpose()?;
    let passphrase = passphrase(term)?;
    let address = save(dir, passphrase, spending, recovery)?;
    print_address(stdout, json, "Wallet restored", &address)
}

/// A fresh phrase, shown once in a numbered grid; then, in a release build, three of its words
/// asked back unless the person says they stored them (a devnet build skips the check).
fn new_phrase(
    term: &mut Term<'_>,
    bytes: &[u8; 32],
    pick: u8,
    what: &str,
) -> Result<(Phrase, bool), Error> {
    let phrase = Phrase::from_entropy(bytes).map_err(|e| fail(format!("{e}.")))?;
    let words: Vec<&str> = phrase.as_str().split(' ').collect();
    let width = ui::width();
    let ink = term.ink;
    term.show(&format!(
        "{}\n{}\n\n",
        ui::wrap(
            &format!("Write down the 24 words of {what}, in order."),
            2,
            width
        ),
        ui::note(
            ink,
            "They are shown only now. Anyone who has them can spend from this wallet.",
            width
        ),
    ))?;
    // Written straight to the terminal, with no copy of the words in between.
    ui::write_words(&mut term.out, &words)
        .map_err(|e| fail(format!("Cannot write to the terminal: {e}.")))?;
    term.show("\n")?;
    term.ask("Press Enter when you have written them down ", false)?;
    // Clear the screen before anything else, the header again at its top.
    term.show(&format!("\x1b[2J\x1b[H{}", Stream::Tty.first_text()))?;
    section(term, "New wallet")?;
    if crate::output::devnet() || yes(term, "Skip check? Only if you've stored the words safely")? {
        return Ok((phrase, false));
    }
    let first = usize::from(pick) % 8;
    for at in [first, first + 8, first + 16] {
        let answer = term.ask(&format!("Word {}: ", at + 1), true)?;
        if answer.trim() != words[at] {
            return Err(fail(format!(
                "That is not word {}. Nothing was saved; run kestrel wallet create again.",
                at + 1
            )));
        }
    }
    Ok((phrase, true))
}

fn read_phrase(term: &mut Term<'_>, prompt: &str) -> Result<Phrase, Error> {
    let text = term.ask(prompt, true)?;
    Phrase::parse(&text).map_err(|e| {
        fail(format!(
            "That is not a valid 24-word phrase ({e}). Nothing was saved."
        ))
    })
}

/// Yes or no: arrow keys at a terminal, y or n in a script (anything else asks again; the end
/// of a script's answers stops).
fn yes(term: &mut Term<'_>, prompt: &str) -> Result<bool, Error> {
    term.choose(prompt, "Yes", "No")
}

/// The wallet's passphrase, or none (owner, 2026-12-16). A devnet build never asks: its
/// wallet is unsealed. A release build asks; Enter on an empty one warns and asks to continue
/// (n asks again); a mismatch asks again. Nothing already shown is ever discarded.
fn passphrase(term: &mut Term<'_>) -> Result<Option<Zeroizing<String>>, Error> {
    if crate::output::devnet() {
        return Ok(None);
    }
    let ink = term.ink;
    loop {
        let first = term.ask("Passphrase (Enter for none): ", true)?;
        if first.is_empty() {
            term.show(&format!(
                "{}\n",
                ui::warn(
                    ink,
                    "No passphrase: anyone with access to this computer can spend from this wallet."
                )
            ))?;
            if yes(term, "Continue?")? {
                return Ok(None);
            }
            continue;
        }
        if *term.ask("Same passphrase again: ", true)? == *first {
            return Ok(Some(first));
        }
        term.show(&format!(
            "{}\n",
            ui::warn(ink, "The passphrases do not match. Try again.")
        ))?;
    }
}

fn save(
    dir: &Path,
    passphrase: Option<Zeroizing<String>>,
    spending: Phrase,
    recovery: Option<Phrase>,
) -> Result<Address, Error> {
    with_runtime(dir, move |ctx| async move {
        Keys::create(
            ctx,
            passphrase.as_deref().map(String::as_str),
            &spending,
            recovery.as_ref(),
        )
        .await
    })?
    .map_err(|e| {
        fail(format!(
            "Cannot save the wallet: {e}. Your words still hold the account: run kestrel wallet restore with them."
        ))
    })
}

fn print_address(
    stdout: &mut dyn Write,
    json: bool,
    headline: &str,
    address: &Address,
) -> Result<(), Error> {
    let text = if json {
        format!(
            "{}\n",
            crate::output::json(serde_json::json!({ "address": address.encode() }))
        )
    } else {
        let ink = ui::Ink::of(Stream::Out);
        format!(
            "\n{}\n\n{}\n",
            ui::ok(ink, headline),
            ui::field_address("Address", 7, &address.encode(), ui::width())
        )
    };
    stdout
        .write_all(text.as_bytes())
        .map_err(|e| fail(format!("Cannot write the output: {e}.")))
}

#[cfg(test)]
#[path = "wallet_tests.rs"]
mod tests;

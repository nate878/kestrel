//! `wallet create` and `wallet restore` (plan Task 11; decision 0054 D-5).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use super::*;

const ABANDON_ART: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";
/// The crypto spec's account 0 for that phrase (`vectors/addresses.json`), as the CLI prints it.
const ABANDON_ART_ADDRESS: &str =
    "k1q7 sl3g csrp cyle 0t66 x00q 0p0g z6u6 lt7h xgrh aed6 y3rq j7mz unqm rn7p 3";

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kestrel-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// What a test terminal has shown so far.
#[derive(Clone, Default)]
struct Screen(Rc<RefCell<Vec<u8>>>);

impl std::io::Write for Screen {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Screen {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.borrow()).into_owned()
    }
}

/// A terminal that answers each prompt from `answer(prompt, screen so far)`.
struct Script<F: FnMut(&str, &str) -> String> {
    shown: Screen,
    answer: Rc<RefCell<F>>,
}

impl<F: FnMut(&str, &str) -> String + 'static> Script<F> {
    fn new(answer: F) -> Self {
        Self {
            shown: Screen::default(),
            answer: Rc::new(RefCell::new(answer)),
        }
    }

    fn term(&mut self) -> Term<'static> {
        let (screen, answer) = (self.shown.clone(), self.answer.clone());
        Term {
            out: Box::new(self.shown.clone()),
            ask: Box::new(move |prompt, _hidden| Ok((answer.borrow_mut())(prompt, &screen.text()))),
        }
    }
}

/// Answers `Word n:` from the 24 words last shown on the screen.
fn word_from_screen(prompt: &str, screen: &str) -> Option<String> {
    let n: usize = prompt
        .strip_prefix("Word ")?
        .trim_end_matches([':', ' '])
        .parse()
        .ok()?;
    let block = screen.rsplit("in order.").next()?;
    block
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .find(|w| w[0] == format!("{n}."))
        .map(|w| w[1].to_string())
}

fn entropy(byte: u8) -> impl FnMut(&mut [u8]) -> Result<(), Error> {
    move |out: &mut [u8]| {
        out.fill(byte);
        Ok(())
    }
}

#[test]
fn create_then_open() {
    let dir = scratch("create");
    let mut script = Script::new(|prompt: &str, screen: &str| {
        if let Some(word) = word_from_screen(prompt, screen) {
            return word;
        }
        match prompt {
            p if p.contains("[y/N]") => "n".into(),
            p if p.contains("assphrase") => "pass".into(),
            _ => String::new(),
        }
    });
    let mut stdout = Vec::new();
    create(
        &dir,
        &mut script.term(),
        &mut stdout,
        false,
        &mut entropy(0),
    )
    .unwrap();
    let printed = String::from_utf8(stdout).unwrap();
    let address = printed.lines().last().unwrap().trim().to_string();
    assert!(printed.starts_with("Wallet created."), "{printed}");
    assert_eq!(open_address(&dir, "pass"), address);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn open_address(dir: &std::path::Path, pass: &str) -> String {
    let pass = pass.to_string();
    with_runtime(dir, move |ctx| async move {
        let keys = kestrel_wallet::keys::Keys::open(ctx, &pass).await.unwrap();
        crate::output::group(&keys.address().unwrap().encode())
    })
    .unwrap()
}

/// A wrong word saves nothing.
#[test]
fn create_refuses_wrong_word() {
    let dir = scratch("wrongword");
    let mut script = Script::new(|prompt: &str, _: &str| match prompt {
        p if p.starts_with("Word ") => "zoo".into(),
        _ => String::new(),
    });
    let err = create(
        &dir,
        &mut script.term(),
        &mut Vec::new(),
        false,
        &mut entropy(0),
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("Nothing was saved"), "{err}");
    let exists = with_runtime(&dir, |ctx| async move {
        kestrel_wallet::keys::Keys::exists(ctx).await.unwrap()
    })
    .unwrap();
    assert!(!exists);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The words appear on the terminal only: never in the command's output, text or `--json`.
#[test]
fn phrase_never_logged() {
    for json in [false, true] {
        let dir = scratch(&format!("logged{json}"));
        let mut script = Script::new(|prompt: &str, screen: &str| {
            if let Some(word) = word_from_screen(prompt, screen) {
                return word;
            }
            match prompt {
                p if p.contains("[y/N]") => "y".into(),
                p if p.contains("assphrase") => "pass".into(),
                _ => String::new(),
            }
        });
        let mut stdout = Vec::new();
        create(&dir, &mut script.term(), &mut stdout, json, &mut entropy(7)).unwrap();
        let printed = String::from_utf8(stdout).unwrap();
        let shown = script.shown.text();
        let words: Vec<&str> = shown
            .split_whitespace()
            .filter(|w| w.len() >= 3 && w.chars().all(|c| c.is_ascii_lowercase()))
            .collect();
        let phrase = kestrel_crypto::kdf::Phrase::from_entropy(&[7; 32]).unwrap();
        for word in phrase.as_str().split(' ') {
            assert!(words.contains(&word), "the terminal shows {word}");
            assert!(
                !printed
                    .split(|c: char| !c.is_ascii_lowercase())
                    .any(|w| w == word),
                "output shows {word}: {printed}"
            );
        }
        if json {
            assert!(printed.trim_start().starts_with('{'), "{printed}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// The test phrase restores to the crypto spec's account 0, printed in groups of four.
#[test]
fn restore_test_phrase() {
    let dir = scratch("restore");
    let mut script = Script::new(|prompt: &str, _: &str| match prompt {
        p if p.contains("24 words") => ABANDON_ART.into(),
        p if p.contains("[y/N]") => "n".into(),
        p if p.contains("assphrase") => "pass".into(),
        _ => String::new(),
    });
    let mut stdout = Vec::new();
    restore(&dir, &mut script.term(), &mut stdout, false).unwrap();
    let printed = String::from_utf8(stdout).unwrap();
    assert_eq!(
        printed,
        format!("Wallet restored.\nYour address:\n  {ABANDON_ART_ADDRESS}\n")
    );
    assert_eq!(open_address(&dir, "pass"), ABANDON_ART_ADDRESS);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A wallet is never replaced; mismatched passphrases save nothing.
#[test]
fn restore_refuses_existing_and_mismatch() {
    let dir = scratch("existing");
    let mut passes = ["one", "two"].into_iter();
    let mut script = Script::new(move |prompt: &str, _: &str| match prompt {
        p if p.contains("24 words") => ABANDON_ART.into(),
        p if p.contains("[y/N]") => "n".into(),
        p if p.contains("assphrase") => passes.next().unwrap_or("pass").into(),
        _ => String::new(),
    });
    let err = restore(&dir, &mut script.term(), &mut Vec::new(), false)
        .unwrap_err()
        .to_string();
    assert!(err.contains("do not match"), "{err}");
    restore(&dir, &mut script.term(), &mut Vec::new(), false).unwrap();
    let err = restore(&dir, &mut script.term(), &mut Vec::new(), false)
        .unwrap_err()
        .to_string();
    assert!(err.contains("already exists"), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The wallet's directory is the owner's alone.
#[test]
fn wallet_dir_is_owner_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = scratch("mode").join(".kestrel").join("wallet");
    prepare(&dir).unwrap();
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    std::fs::remove_dir_all(dir.parent().unwrap().parent().unwrap()).unwrap();
}

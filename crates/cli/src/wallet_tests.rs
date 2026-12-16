//! `wallet create` and `wallet restore` (plan Task 11; decision 0054 D-5).

use std::path::PathBuf;
use std::sync::Arc as Rc;
use std::sync::Mutex as RefCell;

use super::*;

const ABANDON_ART: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";
/// The crypto spec's account 0 for that phrase (`vectors/addresses.json`), as the CLI prints it.
const ABANDON_ART_ADDRESS: &str =
    "k1q7 sl3g csrp cyle 0t66 x00q 0p0g z6u6 lt7h xgrh aed6 y3rq j7mz unqm rn7p 3";

/// `<temp>/kestrel-cli-<name>-<pid>/.kestrel/wallet`, as under a real `HOME`.
fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("kestrel-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root.join(".kestrel").join("wallet")
}

/// What a test terminal has shown so far.
#[derive(Clone, Default)]
struct Screen(Rc<RefCell<Vec<u8>>>);

impl std::io::Write for Screen {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Screen {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

/// A terminal that answers each prompt from `answer(prompt, screen so far)`.
struct Script<F: FnMut(&str, &str) -> String> {
    shown: Screen,
    answer: Rc<RefCell<F>>,
}

impl<F: FnMut(&str, &str) -> String + Send + 'static> Script<F> {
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
            ask: Box::new(move |prompt, _hidden| {
                Ok(Zeroizing::new((answer.lock().unwrap())(
                    prompt,
                    &screen.text(),
                )))
            }),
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
            p if p.contains("[y/n]") => "n".into(),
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
                p if p.contains("[y/n]") => "y".into(),
                p if p.contains("assphrase") => "pass".into(),
                _ => String::new(),
            }
        });
        let mut stdout = Vec::new();
        // Distinct phrases: the wallet's and the separate recovery phrase.
        let mut calls = 0u8;
        let mut distinct = |out: &mut [u8]| {
            calls += 1;
            out.fill(calls);
            Ok(())
        };
        create(&dir, &mut script.term(), &mut stdout, json, &mut distinct).unwrap();
        let printed = String::from_utf8(stdout).unwrap();
        let shown = script.shown.text();
        let words: Vec<&str> = shown
            .split_whitespace()
            .filter(|w| w.len() >= 3 && w.chars().all(|c| c.is_ascii_lowercase()))
            .collect();
        let first = kestrel_crypto::kdf::Phrase::from_entropy(&[1; 32]).unwrap();
        let second = kestrel_crypto::kdf::Phrase::from_entropy(&[3; 32]).unwrap();
        assert_ne!(first.as_str(), second.as_str());
        for word in first.as_str().split(' ').chain(second.as_str().split(' ')) {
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
        p if p.contains("[y/n]") => "n".into(),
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
        p if p.contains("[y/n]") => "n".into(),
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
    let dir = scratch("mode");
    prepare(&dir).unwrap();
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    std::fs::remove_dir_all(dir.parent().unwrap().parent().unwrap()).unwrap();
}

/// A refusal names the word's position, never a word.
#[test]
fn refusal_shows_no_word() {
    let dir = scratch("refusal");
    let mut script = Script::new(|prompt: &str, _: &str| match prompt {
        p if p.starts_with("Word ") => "zoo".into(),
        _ => String::new(),
    });
    let err = create(
        &dir,
        &mut script.term(),
        &mut Vec::new(),
        false,
        &mut entropy(5),
    )
    .unwrap_err()
    .to_string();
    let phrase = kestrel_crypto::kdf::Phrase::from_entropy(&[5; 32]).unwrap();
    for word in phrase.as_str().split(' ') {
        assert!(
            !err.split(|c: char| !c.is_ascii_lowercase())
                .any(|w| w == word),
            "{err}"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Anything but y or n to the recovery-phrase question saves nothing, rather than restoring
/// another address.
#[test]
fn unclear_answer_refused() {
    let dir = scratch("unclear");
    let mut script = Script::new(|prompt: &str, _: &str| match prompt {
        p if p.contains("24 words") => ABANDON_ART.into(),
        p if p.contains("[y/n]") => "maybe".into(),
        _ => "pass".into(),
    });
    let err = restore(&dir, &mut script.term(), &mut Vec::new(), false)
        .unwrap_err()
        .to_string();
    assert!(err.contains("Answer y or n"), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An existing wallet directory others can open, or a link, is refused.
#[test]
fn unsafe_wallet_dir_refused() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = scratch("unsafe")
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let open = root.join("open");
    std::fs::create_dir_all(&open).unwrap();
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).unwrap();
    let link = root.join("link");
    let target = root.join("target");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();
    for dir in [&open, &link] {
        let err = prepare(dir).unwrap_err().to_string();
        assert!(err.contains("only you can change"), "{err}");
    }
    std::fs::remove_dir_all(&root).unwrap();
}

/// One line is read and nothing after it: a script's next answer stays for the next prompt.
#[test]
fn reads_one_line_unbuffered() {
    let mut input = std::io::Cursor::new(b"first\r\nsecond\n".to_vec());
    assert_eq!(read_line_raw(&mut input).unwrap().as_str(), "first");
    assert_eq!(input.position(), 7);
    assert_eq!(read_line_raw(&mut input).unwrap().as_str(), "second");
}

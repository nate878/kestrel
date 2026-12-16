//! `wallet create` and `wallet restore` (plan Task 11; decision 0054 D-5).

use std::path::PathBuf;
use std::sync::Arc as Rc;
use std::sync::Mutex as RefCell;

use super::*;

const ABANDON_ART: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";
/// The crypto spec's account 0 for that phrase (`vectors/addresses.json`), as the CLI prints it.
const ABANDON_ART_ADDRESS: &str =
    "k1q7 sl3g csrp cyle 0t66 x00q 0p0g z6u6 lt7h xgrh aed6 y3rq j7mz unqm rn7p 3";
/// What a scripted answer returns for the end of the input.
const EOF: &str = "\u{4}";
/// The passphrase a release build's tests set; a devnet build sets none.
const PASS: Option<&str> = if crate::output::devnet() {
    None
} else {
    Some("pass")
};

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
            ink: crate::ui::Plain,
            interactive: false,
            tty: false,
            out: Box::new(self.shown.clone()),
            ask: Box::new(move |prompt, _hidden| {
                let reply = (answer.lock().unwrap())(prompt, &screen.text());
                if reply == EOF {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "no more answers",
                    ));
                }
                Ok(Zeroizing::new(reply))
            }),
        }
    }
}

/// Answers `Word n:` from the 24 words last shown on the screen, in their numbered grid.
fn word_from_screen(prompt: &str, screen: &str) -> Option<String> {
    let n: usize = prompt
        .split("Word ")
        .nth(1)?
        .trim_end_matches([':', ' '])
        .parse()
        .ok()?;
    let block = screen.rsplit("in order.").next()?;
    block
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .find(|w| w[0] == n.to_string())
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
    assert!(printed.contains("✔ Wallet created"), "{printed}");
    let address = open_address(&dir, PASS);
    for half in [&address[..39], &address[40..]] {
        assert!(printed.contains(half), "{printed}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

fn open_address(dir: &std::path::Path, pass: Option<&str>) -> String {
    let pass = pass.map(str::to_string);
    with_runtime(dir, move |ctx| async move {
        let keys = kestrel_wallet::keys::Keys::open(ctx, pass.as_deref())
            .await
            .unwrap();
        crate::output::group(&keys.address().unwrap().encode())
    })
    .unwrap()
}

/// A wrong word saves nothing (a release build; a devnet build asks none).
#[cfg(not(feature = "devnet"))]
#[test]
fn create_refuses_wrong_word() {
    let dir = scratch("wrongword");
    let mut script = Script::new(|prompt: &str, _: &str| match prompt {
        p if p.contains("Word ") => "zoo".into(),
        p if p.contains("[y/n]") => "n".into(),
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
        // "y" to "Skip check?" too: no word is picked between the two phrases.
        let second = kestrel_crypto::kdf::Phrase::from_entropy(&[2; 32]).unwrap();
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
        format!(
            "\n  ✔ Wallet restored\n\n  Address  {}\n           {}\n",
            &ABANDON_ART_ADDRESS[..39],
            &ABANDON_ART_ADDRESS[40..]
        )
    );
    assert_eq!(open_address(&dir, PASS), ABANDON_ART_ADDRESS);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A wallet is never replaced; mismatched passphrases ask again and keep the restore (a
/// release build).
#[test]
fn restore_refuses_existing_and_mismatch() {
    let dir = scratch("existing");
    let mut passes = ["one", "two", "pass", "pass"].into_iter();
    let mut script = Script::new(move |prompt: &str, _: &str| match prompt {
        p if p.contains("24 words") => ABANDON_ART.into(),
        p if p.contains("[y/n]") => "n".into(),
        p if p.contains("assphrase") => passes.next().unwrap_or(EOF).into(),
        _ => String::new(),
    });
    restore(&dir, &mut script.term(), &mut Vec::new(), false).unwrap();
    if !crate::output::devnet() {
        assert!(
            script
                .shown
                .text()
                .contains("! The passphrases do not match. Try again.")
        );
    }
    assert_eq!(open_address(&dir, PASS), ABANDON_ART_ADDRESS);
    let err = restore(&dir, &mut script.term(), &mut Vec::new(), false)
        .unwrap_err()
        .to_string();
    assert!(err.contains("already exists"), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Release: Enter on an empty passphrase warns and asks to continue; n asks again, y keeps the
/// wallet unsealed (owner, 2026-12-16). Devnet: no passphrase is asked, and no word check.
#[test]
fn empty_passphrase_warns_then_unsealed() {
    let dir = scratch("nopass");
    let mut answers = ["", "n", "", "y"].into_iter();
    let asked = Rc::new(RefCell::new(Vec::<String>::new()));
    let log = asked.clone();
    let mut script = Script::new(move |prompt: &str, screen: &str| {
        log.lock().unwrap().push(prompt.to_string());
        if let Some(word) = word_from_screen(prompt, screen) {
            return word;
        }
        match prompt {
            p if p.contains("recovery phrase") || p.contains("Skip check") => "n".into(),
            p if p.contains("assphrase") || p.contains("Continue") => {
                answers.next().unwrap_or(EOF).into()
            }
            _ => String::new(),
        }
    });
    create(
        &dir,
        &mut script.term(),
        &mut Vec::new(),
        false,
        &mut entropy(0),
    )
    .unwrap();
    let asked = asked.lock().unwrap().join("|");
    let shown = script.shown.text();
    if crate::output::devnet() {
        assert!(
            !asked.contains("assphrase") && !asked.contains("Word "),
            "{asked}"
        );
    } else {
        assert_eq!(
            asked.matches("Passphrase (Enter for none)").count(),
            2,
            "{asked}"
        );
        assert!(asked.contains("Word "), "{asked}");
        let flat = shown.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(flat.contains(
            "! No passphrase: anyone with access to this computer can spend from this wallet."
        ));
        assert!(asked.contains("Continue? [y/n]"), "{asked}");
    }
    let sealed = with_runtime(&dir, |ctx| async move {
        kestrel_wallet::keys::Keys::sealed(ctx).await.unwrap()
    })
    .unwrap();
    assert!(!sealed);
    assert_eq!(open_address(&dir, None).len(), ABANDON_ART_ADDRESS.len());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Release: "Skip check?" answered y asks no word back.
#[cfg(not(feature = "devnet"))]
#[test]
fn skip_check_asks_no_word() {
    let dir = scratch("skip");
    let mut script = Script::new(|prompt: &str, _: &str| match prompt {
        p if p.contains("Skip check? Only if you've stored the words safely [y/n]") => "y".into(),
        // A word asked back would be refused, failing the create.
        p if p.contains("Word ") => "zoo".into(),
        p if p.contains("[y/n]") => "n".into(),
        p if p.contains("assphrase") => "pass".into(),
        _ => String::new(),
    });
    create(
        &dir,
        &mut script.term(),
        &mut Vec::new(),
        false,
        &mut entropy(0),
    )
    .unwrap();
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

/// A refusal names the word's position, never a word (a release build).
#[cfg(not(feature = "devnet"))]
#[test]
fn refusal_shows_no_word() {
    let dir = scratch("refusal");
    let mut script = Script::new(|prompt: &str, _: &str| match prompt {
        p if p.contains("Word ") => "zoo".into(),
        p if p.contains("[y/n]") => "n".into(),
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

/// Anything but y or n asks again, rather than restoring another address; the end of the
/// answers stops with nothing saved.
#[test]
fn unclear_answer_asks_again() {
    let dir = scratch("unclear");
    let mut replies = ["maybe", "n"].into_iter();
    let mut script = Script::new(move |prompt: &str, _: &str| match prompt {
        p if p.contains("24 words") => ABANDON_ART.into(),
        p if p.contains("[y/n]") => replies.next().unwrap_or(EOF).into(),
        _ => "pass".into(),
    });
    restore(&dir, &mut script.term(), &mut Vec::new(), false).unwrap();
    assert!(script.shown.text().contains("! Answer y or n."));
    let dir2 = scratch("unclear2");
    let mut script = Script::new(|prompt: &str, _: &str| match prompt {
        p if p.contains("24 words") => ABANDON_ART.into(),
        p if p.contains("[y/n]") => EOF.into(),
        _ => "pass".into(),
    });
    let err = restore(&dir2, &mut script.term(), &mut Vec::new(), false)
        .unwrap_err()
        .to_string();
    assert!(err.contains("Cannot read your answer"), "{err}");
    for d in [dir, dir2] {
        std::fs::remove_dir_all(&d).unwrap();
    }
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
    // The end of the input: an error, so a prompt that asks again stops; a last line with no
    // newline is still an answer.
    let eof = read_line_raw(&mut input).unwrap_err();
    assert_eq!(eof.kind(), std::io::ErrorKind::UnexpectedEof);
    let mut last = std::io::Cursor::new(b"y".to_vec());
    assert_eq!(read_line_raw(&mut last).unwrap().as_str(), "y");
}

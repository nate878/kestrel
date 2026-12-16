//! The real binary's output for a scripted `kestrel wallet restore` (plan Task 11,
//! `phrase_never_logged`): the words reach neither standard output nor standard error.

use std::io::Write as _;
use std::process::{Command, Stdio};

const ABANDON_ART: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";

#[test]
fn scripted_restore_never_shows_words() {
    let home = std::env::temp_dir().join(format!("kestrel-cli-bin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    for (answers, succeeds) in [
        (format!("{ABANDON_ART}\nmaybe\n"), false),
        (format!("{ABANDON_ART}\nn\npass\npass\n"), true),
        (format!("{ABANDON_ART}\nn\npass\npass\n"), false),
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_kestrel"))
            .args(["wallet", "restore"])
            .env("HOME", &home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A command may stop before reading every answer (a devnet build asks no passphrase;
        // an existing wallet is refused first): a closed pipe is not a failure.
        let _ = child.stdin.take().unwrap().write_all(answers.as_bytes());
        let out = child.wait_with_output().unwrap();
        let (stdout, stderr) = (
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        );
        assert_eq!(out.status.success(), succeeds, "{stdout}{stderr}");
        for text in [&stdout, &stderr] {
            assert!(!text.contains("abandon"), "{text}");
        }
        if succeeds {
            assert!(stdout.contains("k1q7 sl3g csrp cyle"), "{stdout}");
        }
    }
    std::fs::remove_dir_all(&home).unwrap();
}

//! The real binary, with and without the `devnet` feature (wallet-trust X1a, X1e). Run both:
//! `cargo nextest run -p kestrel-cli` and `cargo nextest run -p kestrel-cli --features devnet`.
#![allow(clippy::unwrap_used)] // Test helpers outside `#[test]` functions.

use std::process::{Command, Output, Stdio};

fn kestrel(home: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kestrel"))
        .args(args)
        .env("HOME", home)
        .env_remove("NO_COLOR")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn home(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("kestrel-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".kestrel")).unwrap();
    dir
}

/// X1e: help, a parse error and a command's error each start with the label, and `--json`
/// carries the network.
#[cfg(feature = "devnet")]
#[test]
fn devnet_outputs_labelled() {
    let home = home("labelled");
    let help = kestrel(&home, &["help", "send"]);
    assert!(String::from_utf8_lossy(&help.stdout).starts_with("  ◆ Kestrel · DEVNET\n\n"));
    let parse = kestrel(&home, &["sned"]);
    assert!(!parse.status.success());
    assert!(String::from_utf8_lossy(&parse.stderr).starts_with("  ◆ Kestrel · DEVNET\n\n"));
    for args in [
        &["balance"][..],
        &["history", "--json"],
        &["send", "1", "k1q"],
    ] {
        let out = kestrel(&home, args);
        assert!(!out.status.success(), "{args:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        let label = if args.contains(&"--json") {
            "DEVNET\n"
        } else {
            "  ◆ Kestrel · DEVNET\n\n"
        };
        assert!(err.starts_with(label), "{args:?}: {err}");
        if args.contains(&"--json") {
            assert!(err.contains(r#""network":"DEVNET""#), "{err}");
        }
    }
}

/// X1a: a build without the feature, with the selector present, pins nothing: it neither reads
/// nor changes `~/.kestrel/devnet`, and says nothing of a devnet.
#[cfg(not(feature = "devnet"))]
#[test]
fn no_feature_ignores_selector() {
    let home = home("nofeature");
    let selector = home.join(".kestrel").join("devnet");
    std::fs::write(&selector, "/nonexistent/devnet\n").unwrap();
    let out = kestrel(&home, &["balance"]);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        err,
        "  ◆ Kestrel\n\n  ✗ This build has no chain to use yet: the testnet comes\n    with a later release.\n"
    );
    assert!(!String::from_utf8_lossy(&out.stdout).contains("DEVNET"));
    assert_eq!(
        std::fs::read_to_string(&selector).unwrap(),
        "/nonexistent/devnet\n"
    );
    let help = kestrel(&home, &["help"]);
    assert!(!String::from_utf8_lossy(&help.stdout).contains("DEVNET"));
}

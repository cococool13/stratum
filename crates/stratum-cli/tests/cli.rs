//! Runs the built program the way a person or a script would.
#![allow(clippy::unwrap_used)]

use std::process::{Command, Output};

fn stratum(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_stratum")).args(args).output().unwrap()
}

#[test]
fn json_output_is_only_json() {
    for args in [&["rules", "--json"][..], &["myths", "--json"], &["plan", "--json"], &["rules", "game-mode", "--json"]] {
        let out = stratum(args);
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap_or_else(|e| panic!("{args:?}: {e}"));
    }
}

#[test]
fn output_to_a_file_has_no_colour_codes() {
    let out = stratum(&["rules"]);
    assert!(out.status.success() && !out.stdout.contains(&0x1b));
}

#[test]
fn mistakes_are_explained_and_fail() {
    for (args, says) in [
        (&["apply", "no-such-rule"][..], "no-such-rule"),
        (&["test", "flat-mouse"], "work right away"),
        (&["image", "--iso", "nope.iso", "--out", "x.iso"], "microsoft.com"),
    ] {
        let out = stratum(args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains(says), "{args:?}");
    }
}

#[cfg(not(windows))]
#[test]
fn nothing_can_be_changed_outside_windows() {
    let out = stratum(&["apply"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("needs Windows"));
}

//! Runs the built program the way a person or a script would.
#![allow(clippy::unwrap_used)]

use std::process::{Command, Output};

fn stratum(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_stratum")).args(args).output().unwrap()
}

#[test]
fn json_output_is_only_json() {
    for args in ["rules", "myths", "plan", "rules game-mode", "pc", "status"] {
        let args: Vec<&str> = args.split(' ').chain(["--json"]).collect();
        let args = args.as_slice();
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
        (&["second", "make", "--iso", "nope.iso"], "microsoft.com"),
        (&["apply", "--file", "nope.txt"], "nope.txt"),
    ] {
        let out = stratum(args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains(says), "{args:?}");
    }
}

#[cfg(not(windows))]
#[test]
fn nothing_can_be_changed_outside_windows() {
    for args in [
        &["apply"][..],
        &["apply", "--changed-back"],
        &["gpu", "undo"],
        &["bios", "set", "rebar"],
        &["focus"],
        &["second", "remove"],
    ] {
        let out = stratum(args);
        assert!(!out.status.success(), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("needs Windows"), "{args:?}");
    }
}

/// The example board stands in for a real one, so the whole path is exercised except the write.
#[cfg(not(windows))]
#[test]
fn bios_settings_are_found_by_name() {
    for (args, says) in [
        (&["bios", "set", "Global C-state Control", "Sideways"][..], "Disabled"),
        (&["bios", "set", "Warp Drive", "Enabled"], "bios list"),
    ] {
        let out = stratum(args);
        assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains(says), "{args:?}");
    }
    let out = stratum(&["bios", "list", "c-state"]);
    assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("Global C-state Control"));
}

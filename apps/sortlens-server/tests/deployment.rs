//! The deployment limits of the server process (M8): how far a start exposes the library,
//! and what the process says about it. Before this slice `--bind lan` served the library on
//! every interface in plaintext with no acknowledgement, so a pairing code and a bearer
//! token crossed the network unencrypted by default. A LAN bind now serves the pinned TLS
//! identity the process prints, `--allow-plaintext-lan` is the one way back to plain HTTP,
//! and every start prints a `deployment` line naming what it exposes.

use sortlens_testkit::Fixture;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// A library directory the process can open if it gets that far.
fn library(name: &str) -> (Fixture, std::path::PathBuf) {
    let fixture = Fixture::new(name);
    let library = fixture.root().join("library");
    (fixture, library)
}

fn server(library: &std::path::Path, extra: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_sortlens-server"))
        .arg("--library")
        .arg(library)
        .arg("--port")
        .arg("0")
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the server process starts")
}

/// Start the real process and collect its startup lines until `stop` accepts them. A start
/// that exits early, or says nothing before the deadline, fails with the lines it did print.
fn start_and_read(library: &std::path::Path, extra: &[&str], stop: impl Fn(&[String]) -> bool) -> (Child, Vec<String>) {
    let mut child = server(library, extra);
    let stdout = child.stdout.take().expect("the start's lines are piped");
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    let mut lines = Vec::new();
    loop {
        match rx.recv_timeout(Duration::from_secs(20)) {
            Ok(line) => {
                lines.push(line);
                if stop(&lines) {
                    return (child, lines);
                }
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("the start never reached the line the test waits for ({error:?}); lines: {lines:#?}");
            }
        }
    }
}

fn deployment(lines: &[String]) -> &str {
    lines
        .iter()
        .find(|line| line.starts_with("deployment "))
        .map(String::as_str)
        .unwrap_or_else(|| panic!("the start states its deployment limit; lines: {lines:#?}"))
}

#[test]
fn a_lan_bind_without_the_opt_in_serves_pinned_tls_and_says_so() {
    let (_fixture, library) = library("deployment-pinned");
    let (mut child, lines) = start_and_read(&library, &["--bind", "lan"], |lines| {
        lines.iter().any(|line| line.starts_with("deployment "))
    });
    let _ = child.kill();
    let _ = child.wait();
    let listening = lines
        .iter()
        .find(|line| line.starts_with("listening "))
        .unwrap_or_else(|| panic!("the start's listening line; lines: {lines:#?}"));
    assert!(
        listening.starts_with("listening https://0.0.0.0:"),
        "a LAN bind serves the pinned identity, not plaintext: {listening:?}"
    );
    let fingerprint = lines
        .iter()
        .find(|line| line.starts_with("tls fingerprint sha256:"))
        .unwrap_or_else(|| panic!("the pinned identity is printed: {lines:#?}"));
    assert_eq!(
        fingerprint.rsplit(':').next().map(str::len),
        Some(64),
        "the printed pin is the SHA-256 the phone types: {fingerprint:?}"
    );
    let deployment = deployment(&lines);
    assert!(deployment.contains("pinned TLS"), "it says the wire is pinned TLS: {deployment:?}");
    assert!(deployment.contains("Internet"), "it names the deployment limit: {deployment:?}");
}

#[test]
fn the_explicit_plaintext_lan_opt_in_starts_and_says_what_it_exposes() {
    let (_fixture, library) = library("deployment-opt-in");
    let (mut child, lines) = start_and_read(&library, &["--bind", "lan", "--allow-plaintext-lan"], |lines| {
        lines.iter().any(|line| line.starts_with("deployment "))
    });
    let _ = child.kill();
    let _ = child.wait();
    let listening = lines
        .iter()
        .find(|line| line.starts_with("listening "))
        .unwrap_or_else(|| panic!("the opt-in's listening line; lines: {lines:#?}"));
    assert!(
        listening.starts_with("listening http://0.0.0.0:"),
        "the opt-in is a plaintext wire, not a pinned one: {listening:?}"
    );
    assert!(
        !lines.iter().any(|line| line.starts_with("tls fingerprint ")),
        "a plaintext start prints no identity to pin: {lines:#?}"
    );
    let deployment = deployment(&lines);
    assert!(deployment.contains("plaintext"), "it says the wire is plaintext: {deployment:?}");
    assert!(
        deployment.contains("unencrypted") && deployment.contains("Internet"),
        "it says what crosses it and where it must not go: {deployment:?}"
    );
}

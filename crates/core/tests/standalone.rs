//! The swap core stands on its own: its folder builds wherever it is copied, it links no server,
//! database, metrics or Geyser crate, it holds no key, signing or submission, and it is released
//! with a semantic version named in the changelog.
//!
//! The copy build and `cargo tree` run offline against the repository's lockfile, with the
//! caller's `CARGO_TARGET_DIR`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

fn core_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn repo_root() -> PathBuf {
    core_dir().join("..").join("..")
}

fn cargo() -> Command {
    Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string()))
}

fn manifest() -> String {
    std::fs::read_to_string(core_dir().join("Cargo.toml")).expect("crates/core/Cargo.toml")
}

/// The value of `key = "..."` in the manifest's `[package]` table.
fn package_field(manifest: &str, key: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_package = l == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        let Some((k, v)) = l.split_once('=') else { continue };
        if k.trim() == key {
            let v = v.trim();
            return v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).map(str::to_string);
        }
    }
    None
}

/// Every `.rs` file under `dir`.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries {
        let p = e.unwrap().path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let p = e.path();
        if p.is_dir() {
            if e.file_name() == "target" {
                continue;
            }
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

// open-source/trades-solana/quote-and-swap-api.R42
#[test]
fn manifest_inherits_nothing_from_the_workspace() {
    let manifest = manifest();
    let inherited: Vec<&str> = manifest
        .lines()
        .filter(|l| !l.trim_start().starts_with('#') && l.contains("workspace"))
        .collect();
    assert!(inherited.is_empty(), "crates/core/Cargo.toml refers to the workspace:\n{}", inherited.join("\n"));
}

// open-source/trades-solana/quote-and-swap-api.R42
#[test]
fn a_copy_of_the_folder_builds_on_its_own() {
    let tmp = std::env::temp_dir().join(format!("flow-trades-core-standalone-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let copy = tmp.join("core");
    copy_dir(&core_dir(), &copy);
    // Pin the versions the repository builds with; cargo drops the entries the core never uses.
    std::fs::copy(repo_root().join("Cargo.lock"), copy.join("Cargo.lock")).unwrap();
    let out = cargo().args(["build", "--offline", "--color", "never"]).current_dir(&copy).output().unwrap();
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(
        out.status.success(),
        "a copy of crates/core does not build on its own:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The crate names in the core's normal dependency tree, down to `depth` (all of it when `None`).
fn normal_tree(depth: Option<u32>) -> (String, HashSet<String>) {
    let mut cmd = cargo();
    cmd.args(["tree", "-p", "flow-trades-core", "-e", "normal", "--prefix", "none", "--offline", "--color", "never"]);
    if let Some(d) = depth {
        cmd.args(["--depth", &d.to_string()]);
    }
    let out = cmd.current_dir(core_dir()).output().unwrap();
    assert!(out.status.success(), "cargo tree failed:\n{}", String::from_utf8_lossy(&out.stderr));
    let tree = String::from_utf8_lossy(&out.stdout).to_string();
    let names = tree.lines().filter_map(|l| l.split_whitespace().next()).map(str::to_string).collect();
    (tree, names)
}

// open-source/trades-solana/quote-and-swap-api.R42
#[test]
fn normal_dependencies_name_no_server_crate() {
    let (tree, names) = normal_tree(None);
    let linked: Vec<&str> = ["axum", "rusqlite", "prometheus", "yellowstone-grpc-client", "tonic", "clap"]
        .into_iter()
        .filter(|c| names.contains(*c))
        .collect();
    assert!(linked.is_empty(), "the core links server crates: {linked:?}");
    // tower-http reaches every Solana RPC client through reqwest's client-side layers, so only the
    // core depending on it directly is a server dependency.
    let (_, direct) = normal_tree(Some(1));
    assert!(!direct.contains("tower-http"), "the core depends on tower-http directly");
    // The tree is the core's own and reaches the Solana crates it builds swaps with, so an empty
    // or unresolved tree cannot pass.
    assert!(names.contains("solana-sdk"), "the core's dependency tree does not reach solana-sdk:\n{tree}");
}

// open-source/trades-solana/quote-and-swap-api.R48
#[test]
fn sources_hold_no_keys_signing_or_submission() {
    // The scan covers the modules the core is made of, so an empty crate cannot pass.
    for part in ["src/pool", "src/quote", "src/execution", "src/build.rs"] {
        assert!(core_dir().join(part).exists(), "the core has no {part}");
    }
    let mut files = Vec::new();
    rust_files(&core_dir().join("src"), &mut files);
    let banned: HashSet<&str> = [
        "Keypair",
        "keypair",
        "read_keypair_file",
        "Signer",
        "Signers",
        "try_sign",
        "partial_sign",
        "try_partial_sign",
        "sign_message",
        "send_transaction",
        "send_transaction_with_config",
        "send_and_confirm_transaction",
        "send_and_confirm_transaction_with_spinner",
        "send_raw_transaction",
        "sendTransaction",
        "sendBundle",
        "send_bundle",
    ]
    .into_iter()
    .collect();
    let mut offenders = Vec::new();
    for f in &files {
        let src = std::fs::read_to_string(f).unwrap();
        for (i, line) in src.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            let hit = code
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|t| banned.contains(t))
                || code.contains(".sign(");
            if hit {
                offenders.push(format!("{}:{}: {}", f.display(), i + 1, line.trim()));
            }
        }
    }
    assert!(offenders.is_empty(), "the core signs or submits:\n{}", offenders.join("\n"));
}

// open-source/trades-solana/quote-and-swap-api.R46
#[test]
fn the_core_is_version_0_5_0() {
    assert_eq!(package_field(&manifest(), "version").as_deref(), Some("0.5.0"));
}

// open-source/trades-solana/quote-and-swap-api.R46
#[test]
fn the_changelog_names_0_5_0() {
    let changelog = std::fs::read_to_string(repo_root().join("CHANGELOG.md")).unwrap_or_default();
    assert!(
        changelog.lines().any(|l| l.starts_with("## ") && l.contains("0.5.0")),
        "CHANGELOG.md has no 0.5.0 entry"
    );
}

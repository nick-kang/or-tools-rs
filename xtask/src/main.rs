//! Maintainer tasks:
//!
//! - `cargo xtask codegen <tag> [repo]` regenerates the bindings from an
//!   or-tools git tag. Needs `git`, `protoc` and libclang.
//! - `cargo xtask library [repo]` compiles that or-tools into a static library.
//!   Needs `git`, CMake and a C++ compiler.
//! - `cargo xtask checksums` records the libraries that the "Build or-tools"
//!   workflow published, so that the crate can download them.
//!
//! Users of the crates need none of this, because the output is committed or
//! published.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use serde_json::Value;

#[path = "../../crates/ortools-cpsat-sys/build/http.rs"]
mod http;
mod library;

const DEFAULT_REPO: &str = "https://github.com/google/or-tools.git";
const PROTOS: &[&str] = &[
    "ortools/sat/cp_model.proto",
    "ortools/sat/sat_parameters.proto",
];
const CP_SAT_HEADER: &str = "ortools/sat/c_api/cp_solver_c.h";
/// The GitHub repository whose releases hold the static libraries.
const LIBRARY_REPO: &str = "nick-kang/ortools-rs";
const PLATFORMS: &[&str] = &[
    "macos-aarch64",
    "macos-x86_64",
    "linux-aarch64",
    "linux-x86_64",
];

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask is inside the workspace");
    let generated = root.join("crates/ortools-cpsat-sys/src/generated");
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["codegen", tag] => codegen(&checkout(root, tag, DEFAULT_REPO)?, &generated, tag),
        ["codegen", tag, repo] => codegen(&checkout(root, tag, repo)?, &generated, tag),
        ["library"] => library(root, &generated, DEFAULT_REPO),
        ["library", repo] => library(root, &generated, repo),
        ["checksums"] => checksums(&generated),
        _ => Err("usage: cargo xtask codegen <tag> [repo] | library [repo] | checksums".into()),
    }
}

fn codegen(src: &Path, out: &Path, tag: &str) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(out)?;

    let protos: Vec<PathBuf> = PROTOS.iter().map(|p| src.join(p)).collect();
    prost_build::Config::new()
        .out_dir(out)
        // New or-tools versions add enum values and constraint types, which
        // must not break users' `match` expressions.
        .enum_attribute(".", "#[non_exhaustive]")
        .compile_protos(&protos, &[src])?;

    bindgen::Builder::default()
        .header(src.join(CP_SAT_HEADER).to_str().ok_or("non-UTF-8 path")?)
        .allowlist_function("SolveCp.*")
        .allowlist_type("SolveCp.*")
        .generate()?
        .write_to_file(out.join("cp_sat_ffi.rs"))?;

    add_notice(
        &out.join("operations_research.sat.rs"),
        &src.join(PROTOS[0]),
        tag,
    )?;
    add_notice(&out.join("cp_sat_ffi.rs"), &src.join(CP_SAT_HEADER), tag)?;

    if current_tag(out).ok().as_deref() != Some(tag) {
        // The libraries of the previous version don't match these bindings.
        fs::write(out.join("PREBUILT"), "")?;
    }
    let version = version(src)?;
    fs::write(out.join("VERSION"), format!("{version}\n"))?;
    fs::write(out.join("TAG"), format!("{tag}\n"))?;
    println!("generated bindings for or-tools {version} from {tag}");
    Ok(())
}

/// Starts `generated` with the copyright line of the or-tools file it came from,
/// which the license requires us to keep.
fn add_notice(generated: &Path, source: &Path, tag: &str) -> Result<(), Box<dyn Error>> {
    let source_text = fs::read_to_string(source)?;
    let copyright = source_text
        .lines()
        .next()
        .filter(|line| line.starts_with("// Copyright "))
        .ok_or_else(|| format!("no copyright line in {}", source.display()))?;
    let code = fs::read_to_string(generated)?;
    let notice = format!(
        "{copyright}\n\
         // Licensed under the Apache License, Version 2.0.\n\
         // Generated from or-tools {tag} by `cargo xtask codegen`. Do not edit.\n"
    );
    fs::write(generated, format!("{notice}\n{code}"))?;
    Ok(())
}

/// Shallow-clones `tag`, reusing an earlier clone of the same tag.
fn checkout(root: &Path, tag: &str, repo: &str) -> Result<PathBuf, Box<dyn Error>> {
    let dir = root.join("target/or-tools-src").join(tag);
    if !dir.join("Version.txt").exists() {
        let status = Command::new("git")
            .args([
                "-c",
                "advice.detachedHead=false",
                "clone",
                "--quiet",
                "--depth",
                "1",
                "--branch",
                tag,
                "--",
                repo,
            ])
            .arg(&dir)
            .status()?;
        if !status.success() {
            return Err(format!("could not clone {tag} from {repo}").into());
        }
    }
    Ok(dir)
}

fn library(root: &Path, generated: &Path, repo: &str) -> Result<(), Box<dyn Error>> {
    let tag = current_tag(generated)?;
    library::build(root, &checkout(root, &tag, repo)?, &tag)
}

fn checksums(generated: &Path) -> Result<(), Box<dyn Error>> {
    let tag = current_tag(generated)?;
    let url = format!("https://api.github.com/repos/{LIBRARY_REPO}/releases/tags/or-tools-{tag}");
    let release = serde_json::from_slice(&http::get(&url)?)?;
    fs::write(generated.join("PREBUILT"), prebuilt(&release, &tag)?)?;
    println!("recorded the static libraries for or-tools {tag}");
    Ok(())
}

/// The or-tools git tag that the bindings were generated from.
fn current_tag(generated: &Path) -> Result<String, Box<dyn Error>> {
    Ok(fs::read_to_string(generated.join("TAG"))?.trim().to_owned())
}

/// Lists `platform sha256 url` for the static libraries in a GitHub release.
fn prebuilt(release: &Value, tag: &str) -> Result<String, Box<dyn Error>> {
    let assets = release["assets"]
        .as_array()
        .ok_or("release has no assets")?;

    let mut lines = String::new();
    for platform in PLATFORMS {
        let name = format!("or-tools-cpsat-{tag}-{platform}.tar.gz");
        let asset = assets
            .iter()
            .find(|a| a["name"] == name.as_str())
            .ok_or_else(|| format!("the release has no {name}"))?;
        let sha256 = asset["digest"]
            .as_str()
            .and_then(|d| d.strip_prefix("sha256:"))
            .ok_or_else(|| format!("{name} has no SHA-256 digest"))?;
        let url = asset["browser_download_url"]
            .as_str()
            .ok_or("asset has no URL")?;
        lines += &format!("{platform} {sha256} {url}\n");
    }
    Ok(lines)
}

/// Reads `major.minor` from or-tools' `Version.txt`.
fn version(src: &Path) -> Result<String, Box<dyn Error>> {
    let text = fs::read_to_string(src.join("Version.txt"))?;
    let field = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
            .ok_or_else(|| format!("{key} missing from Version.txt"))
    };
    Ok(format!(
        "{}.{}",
        field("OR_TOOLS_MAJOR")?,
        field("OR_TOOLS_MINOR")?
    ))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn release(platforms: &[&str]) -> Value {
        let assets = platforms.iter().map(|platform| {
            let name = format!("or-tools-cpsat-v1-{platform}.tar.gz");
            json!({
                "name": name,
                "digest": "sha256:abc",
                "browser_download_url": format!("https://example.com/{name}"),
            })
        });
        json!({ "assets": assets.collect::<Vec<_>>() })
    }

    #[test]
    fn prebuilt_lists_every_platform() {
        let lines = prebuilt(&release(PLATFORMS), "v1").expect("the release is complete");
        assert_eq!(lines.lines().count(), PLATFORMS.len());
        assert!(lines.starts_with(
            "macos-aarch64 abc https://example.com/or-tools-cpsat-v1-macos-aarch64.tar.gz\n"
        ));
    }

    #[test]
    fn prebuilt_rejects_an_incomplete_release() {
        let error = prebuilt(&release(&PLATFORMS[1..]), "v1").expect_err("one is missing");
        assert!(error.to_string().contains("macos-aarch64"), "{error}");
    }
}

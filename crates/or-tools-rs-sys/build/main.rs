//! Finds and links or-tools. Nothing is generated or compiled here.

use std::path::{Path, PathBuf};
use std::{env, fs};

#[cfg(feature = "download")]
mod download;
#[cfg(feature = "download")]
mod http;

const STATIC_LIBRARY: &str = "libortools_cpsat.a";
/// The or-tools git tag of the bindings.
const TAG: &str = include_str!("../src/generated/TAG").trim_ascii();

fn main() {
    println!("cargo:rerun-if-changed=build");
    println!("cargo:rerun-if-changed=src/generated");
    println!("cargo:rerun-if-env-changed=ORTOOLS_PREFIX");
    if env::var_os("DOCS_RS").is_some() {
        return;
    }

    let prefix = env::var_os("ORTOOLS_PREFIX")
        .map(PathBuf::from)
        .or_else(local_prefix)
        .unwrap_or_else(default_prefix);
    let lib = prefix.join("lib").canonicalize().unwrap_or_else(|e| {
        panic!(
            "ORTOOLS_PREFIX should be an unpacked or-tools release, but {}/lib: {e}",
            prefix.display()
        )
    });
    if lib.join(STATIC_LIBRARY).exists() {
        link_static(&prefix, &lib);
    } else {
        link_shared(&lib);
    }
}

/// The library that `cargo xtask library` compiled, in a checkout of this
/// repository.
fn local_prefix() -> Option<PathBuf> {
    let prefix = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../third_party")
        .join(format!("or-tools-cpsat-{TAG}-{}", platform()));
    prefix.exists().then_some(prefix)
}

#[cfg(feature = "download")]
fn default_prefix() -> PathBuf {
    download::prefix(&platform()).unwrap_or_else(|e| {
        panic!(
            "could not download or-tools: {e}\n\
             To use your own copy, set ORTOOLS_PREFIX to an unpacked or-tools release."
        )
    })
}

#[cfg(not(feature = "download"))]
fn default_prefix() -> PathBuf {
    panic!("set ORTOOLS_PREFIX to an unpacked or-tools release, or enable the `download` feature")
}

/// The target platform, such as `macos-aarch64`.
fn platform() -> String {
    let variable = |name| env::var(name).expect("Cargo describes the target");
    format!(
        "{}-{}",
        variable("CARGO_CFG_TARGET_OS"),
        variable("CARGO_CFG_TARGET_ARCH")
    )
}

/// Links this project's own build of or-tools, which becomes part of the app.
fn link_static(prefix: &Path, lib: &Path) {
    let file = prefix.join("TAG");
    println!("cargo:rerun-if-changed={}", file.display());
    let found =
        fs::read_to_string(&file).unwrap_or_else(|e| panic!("cannot read {}: {e}", file.display()));
    check_version(TAG, found.trim(), lib);

    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=static=ortools_cpsat");
    // What the C++ code in it needs from the system.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-lib=c++");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
    } else {
        println!("cargo:rustc-link-lib=stdc++");
    }
}

/// Links an official or-tools release, which the app needs at runtime.
fn link_shared(lib: &Path) {
    // This can't tell release candidates apart: 10.0 RCs all report 10.0.0.
    let file = lib.join("cmake/ortools/ortoolsConfigVersion.cmake");
    println!("cargo:rerun-if-changed={}", file.display());
    let text = fs::read_to_string(&file)
        .unwrap_or_else(|e| panic!("cannot read or-tools version from {}: {e}", file.display()));
    let found = text
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("set(PACKAGE_VERSION \"")?
                .strip_suffix("\")")
        })
        .unwrap_or_else(|| panic!("no PACKAGE_VERSION in {}", file.display()));
    let want = include_str!("../src/generated/VERSION").trim();
    // `found` has a patch number too.
    let release = found.rsplit_once('.').map_or(found, |(release, _)| release);
    check_version(want, release, lib);

    // Cargo puts native search paths on the dynamic loader's path for
    // `cargo run` and `cargo test`, but only those inside the target directory.
    // Linking through OUT_DIR makes that work for dependent crates too.
    let link = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR")).join("lib");
    let _ = fs::remove_file(&link);
    #[cfg(unix)]
    {
        use std::os::unix;
        unix::fs::symlink(lib, &link).expect("symlink or-tools lib directory");
    }
    #[cfg(not(unix))]
    panic!("only macOS and Linux are supported so far");

    println!("cargo:rustc-link-search=native={}", link.display());
    println!("cargo:rustc-link-lib=dylib=ortools_core");
}

/// A mismatched library would silently ignore fields it doesn't know.
fn check_version(want: &str, found: &str, lib: &Path) {
    assert!(
        want == found,
        "bindings are for or-tools {want} but {} is {found}",
        lib.display()
    );
}

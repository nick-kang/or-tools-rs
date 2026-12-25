//! Downloads the prebuilt static library into a per-user cache, once per or-tools
//! version rather than once per target directory.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs, process};

use flate2::read::GzDecoder;
use sha2::Sha256;
use tar::Archive;

use crate::{TAG, http};

/// `platform sha256 url` lines, written by `cargo xtask checksums`.
const PREBUILT: &str = include_str!("../src/generated/PREBUILT");

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// The cached or-tools for `platform`, downloaded if missing.
pub fn prefix(platform: &str) -> Result<PathBuf> {
    let (sha256, url) = PREBUILT
        .lines()
        .find_map(|line| line.strip_prefix(platform)?.trim().split_once(' '))
        .ok_or_else(|| format!("there is no prebuilt library for {platform}"))?;

    // The hash in the name keeps a changed or different release apart.
    let cache = cache_dir()?;
    let prefix = cache.join(format!("{TAG}-{platform}-{}", &sha256[..12]));
    if prefix.exists() {
        return Ok(prefix);
    }

    // Unpack next to the destination, then rename, so that an interrupted or
    // concurrent build never leaves or sees a partial library.
    let partial = cache.join(format!(".partial-{}", process::id()));
    fs::create_dir_all(&partial)?;
    let installed = install(url, sha256, &partial, &prefix);
    let _ = fs::remove_dir_all(&partial);
    installed.map(|()| prefix)
}

fn install(url: &str, sha256: &str, partial: &Path, prefix: &Path) -> Result<()> {
    let tar_gz = fetch(url, sha256)?;
    Archive::new(GzDecoder::new(tar_gz.as_slice())).unpack(partial)?;
    match fs::rename(partial, prefix) {
        // Another build finished first.
        Err(_) if prefix.exists() => Ok(()),
        renamed => Ok(renamed?),
    }
}

fn cache_dir() -> Result<PathBuf> {
    let base = match env::var_os("XDG_CACHE_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => {
            let home = PathBuf::from(env::var_os("HOME").ok_or("HOME is not set")?);
            let caches = if cfg!(target_os = "macos") {
                "Library/Caches"
            } else {
                ".cache"
            };
            home.join(caches)
        }
    };
    Ok(base.join("ortools-cpsat-sys"))
}

fn fetch(url: &str, sha256: &str) -> Result<Vec<u8>> {
    use sha2::Digest;

    let bytes = http::get(url)?;
    let found = format!("{:x}", Sha256::digest(&bytes));
    if found != sha256 {
        return Err(format!("{url} has SHA-256 {found}, expected {sha256}").into());
    }
    Ok(bytes)
}

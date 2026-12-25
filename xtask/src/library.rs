//! Compiles or-tools' CP-SAT and everything it needs into one static library.
//!
//! or-tools only publishes shared libraries, which every app would have to ship.

use std::error::Error;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs, thread};

/// A change to or-tools' build files, which hard-code shared libraries.
struct Patch {
    file: &'static str,
    from: &'static str,
    to: &'static str,
    /// How often `from` must occur, to notice when or-tools changes the file.
    count: usize,
}

const PATCHES: &[Patch] = &[
    Patch {
        file: "cmake/cpp.cmake",
        from: "    SHARED\n",
        to: "    STATIC\n",
        count: 4, // One is in a comment.
    },
    Patch {
        file: "cmake/dependencies/CMakeLists.txt",
        from: "set(BUILD_SHARED_LIBS ON)",
        to: "set(BUILD_SHARED_LIBS OFF)",
        count: 2,
    },
    Patch {
        file: "cmake/dependencies/CMakeLists.txt",
        from: "set(protobuf_BUILD_SHARED_LIBS ON)",
        to: "set(protobuf_BUILD_SHARED_LIBS OFF)",
        count: 1,
    },
];

/// Parts of or-tools that CP-SAT doesn't use.
const DISABLED: &[&str] = &[
    "BUILD_EXAMPLES",
    "BUILD_FLATZINC",
    "BUILD_MATH_OPT",
    "BUILD_PACKING",
    "BUILD_ROUTING",
    "BUILD_SAMPLES",
    "BUILD_SCHEDULING",
    "BUILD_SHARED_LIBS",
    "BUILD_TESTING",
    "USE_COINOR",
    "USE_GUROBI",
    "USE_HIGHS",
    "USE_PDLP",
    "USE_SCIP",
    "USE_XPRESS",
];

/// The libraries CP-SAT is made of. The build also leaves Protobuf's compiler
/// and other tools behind.
const ARCHIVES: &[&str] = &[
    "libabsl_",
    "libortools_core.a",
    "libprotobuf.a",
    "libre2.a",
    "libutf8_",
];

/// Licenses of the code in the library, by name and path in the build folder.
/// Apps contain that code, so they have to be able to include these.
const LICENSES: &[(&str, &str)] = &[
    ("abseil", "_deps/absl-src/LICENSE"),
    ("eigen", "_deps/eigen3-src/COPYING.MPL2"),
    ("protobuf", "_deps/protobuf-src/LICENSE"),
    ("re2", "_deps/re2-src/LICENSE"),
    (
        "utf8_range",
        "_deps/protobuf-src/third_party/utf8_range/LICENSE",
    ),
];

/// Compiles the or-tools sources in `src`. Installs the result where this
/// repository's builds look for it, and packs it for a release.
pub fn build(root: &Path, src: &Path, tag: &str) -> Result<(), Box<dyn Error>> {
    let name = format!(
        "or-tools-cpsat-{tag}-{}-{}",
        env::consts::OS,
        env::consts::ARCH
    );
    let build = root.join("target/or-tools-static").join(tag);
    patch(src)?;
    compile(src, &build)?;

    let prefix = root.join("third_party").join(&name);
    if prefix.exists() {
        fs::remove_dir_all(&prefix)?;
    }
    fs::create_dir_all(prefix.join("lib"))?;
    fs::create_dir_all(prefix.join("licenses"))?;
    merge(&archives(&build)?, &prefix.join("lib/libortools_cpsat.a"))?;
    fs::copy(src.join("LICENSE"), prefix.join("licenses/or-tools"))?;
    for (component, license) in LICENSES {
        fs::copy(build.join(license), prefix.join("licenses").join(component))?;
    }
    fs::write(prefix.join("TAG"), format!("{tag}\n"))?;

    let package = root.join("target").join(format!("{name}.tar.gz"));
    run(Command::new("tar")
        .arg("-czf")
        .arg(&package)
        .arg("-C")
        .arg(&prefix)
        .arg("."))?;
    // Make the next build look for the library again.
    run(Command::new("cargo").args(["clean", "--quiet", "--package", "ortools-cpsat-sys"]))?;

    println!(
        "installed {}\npacked {}",
        prefix.display(),
        package.display()
    );
    Ok(())
}

fn patch(src: &Path) -> Result<(), Box<dyn Error>> {
    run(Command::new("git")
        .arg("-C")
        .arg(src)
        .args(["checkout", "--quiet", "--", "cmake"]))?;
    for Patch {
        file,
        from,
        to,
        count,
    } in PATCHES
    {
        let path = src.join(file);
        let text = fs::read_to_string(&path)?;
        let found = text.matches(from).count();
        if found != *count {
            return Err(format!(
                "or-tools changed {file}: expected {from:?} {count} times, found {found}. \
                 Update PATCHES so that it builds static libraries."
            )
            .into());
        }
        fs::write(&path, text.replace(from, to))?;
    }
    Ok(())
}

fn compile(src: &Path, build: &Path) -> Result<(), Box<dyn Error>> {
    let mut configure = Command::new("cmake");
    configure.arg("-S").arg(src).arg("-B").arg(build).args([
        "-DCMAKE_BUILD_TYPE=Release",
        "-DBUILD_DEPS=ON",
        // Rust's own minimum on Apple silicon.
        "-DCMAKE_OSX_DEPLOYMENT_TARGET=11.0",
    ]);
    if cfg!(target_os = "macos") {
        // Use only the dependencies that or-tools pins, not Homebrew's.
        configure.arg("-DCMAKE_IGNORE_PREFIX_PATH=/opt/homebrew;/usr/local");
    }
    configure.args(DISABLED.iter().map(|option| format!("-D{option}=OFF")));
    run(&mut configure)?;

    let jobs = thread::available_parallelism()?.to_string();
    run(Command::new("cmake").arg("--build").arg(build).args([
        "--target",
        "ortools_core",
        "--parallel",
        &jobs,
    ]))
}

/// The compiled parts of CP-SAT.
fn archives(build: &Path) -> Result<Vec<PathBuf>, Box<dyn Error>> {
    // Linux distributions differ in which of the two they use.
    let folder = ["lib", "lib64"]
        .map(|name| build.join(name))
        .into_iter()
        .find(|folder| folder.join("libortools_core.a").exists())
        .ok_or("the build produced no libortools_core.a")?;
    let mut archives = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.ends_with(".a") && ARCHIVES.iter().any(|prefix| name.starts_with(prefix)) {
            archives.push(path);
        }
    }
    archives.sort();
    Ok(archives)
}

/// Merges `archives` into one, so that their link order doesn't matter.
fn merge(archives: &[PathBuf], merged: &Path) -> Result<(), Box<dyn Error>> {
    if cfg!(target_os = "macos") {
        return run(Command::new("/usr/bin/libtool")
            .args(["-static", "-no_warning_for_no_symbols", "-o"])
            .arg(merged)
            .args(archives));
    }

    let mut script = format!("CREATE {}\n", merged.display());
    for archive in archives {
        script += &format!("ADDLIB {}\n", archive.display());
    }
    script += "SAVE\nEND\n";
    let mut ar = Command::new("ar").arg("-M").stdin(Stdio::piped()).spawn()?;
    ar.stdin
        .take()
        .ok_or("ar has no standard input")?
        .write_all(script.as_bytes())?;
    if !ar.wait()?.success() {
        return Err("ar could not merge the libraries".into());
    }
    Ok(())
}

fn run(command: &mut Command) -> Result<(), Box<dyn Error>> {
    let status = command
        .status()
        .map_err(|e| format!("cannot run {command:?}: {e}"))?;
    if !status.success() {
        return Err(format!("{command:?} failed").into());
    }
    Ok(())
}

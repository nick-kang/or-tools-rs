# Contributing

This file is for working on the crates themselves. To use them, see the
[README](README.md).

## Layout

| Path | Contents |
|---|---|
| `crates/ortools` | The safe API, and the only crate that apps add |
| `crates/ortools-cpsat-sys/src/generated` | Bindings and library checksums. Generated, never edited by hand |
| `crates/ortools-cpsat-sys/src/session.rs` | The safe wrapper around the C API, and the only unsafe code |
| `crates/ortools-cpsat-sys/build` | Downloads and links the static or-tools library |
| `xtask` | Generates the bindings and compiles the library |
| `.github/workflows/build-or-tools.yml` | Compiles the library for every platform and publishes it |
| `.github/workflows/release.yml` | Publishes the crates to crates.io |

They are two crates so that an or-tools update mostly changes generated code in
`ortools-cpsat-sys`, while the handwritten API stays put.

## Build and test

You need Rust 1.88 or later. The first build downloads the or-tools library.

```sh
cargo run --example jobshop
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all --check
```

To try a change in another project, run this there:

```sh
cargo add --path <this repository>/crates/ortools
```

## Conventions

- Follow [Google's Rust style guide](https://google.github.io/styleguide/rustguide.html).
  There are two deliberate exceptions: macros implement the repetitive
  operators and comparisons, and builder methods have bare names, such as
  `workers(4)`.
- Keep unsafe code in `session.rs`. The `ortools` crate forbids it.
- Keep the README to the bare essentials. Explanations and examples belong in doc
  comments, where `cargo test` runs them.
- Only wrap a constraint in its own method if that makes it easier to use. The
  rest are available through `add_proto` without any upkeep.

To add a constraint method, put it in `crates/ortools/src/cp_model.rs` and
test it in `crates/ortools/tests/cp_sat.rs`.

## The or-tools library

Google only publishes shared libraries, which every app would have to ship. So we
compile CP-SAT into a static library ourselves, and publish it in this
repository's releases.

To compile it on your machine, which takes a few minutes and needs `git`, CMake
3.25 or later and a C++ compiler, run:

```sh
cargo xtask library
```

This puts it in `third_party`. Builds in this checkout then use it instead of
downloading one. Delete the folder to go back.

Apps contain this library, so whoever distributes one also needs to include the
licenses of what's in it. They're in the library's `licenses` folder.

## Update or-tools

You also need `protoc` and libclang.

1. Regenerate the bindings from the release's git tag:

   ```sh
   cargo xtask codegen <tag>
   ```

2. Compile the library with `cargo xtask library`, run the tests, and fix what no
   longer compiles. If or-tools changed its build files, update `PATCHES` in
   `xtask/src/library.rs`.
3. Replace the old version in the README, then commit and push.
4. Run the "Build or-tools" workflow on GitHub. It compiles, tests and publishes
   the library for every platform.
5. Record what it published, then commit and push that too:

   ```sh
   cargo xtask checksums
   ```

Between steps 3 and 5 the crate can't download a library, so do them on a branch.

## Release the crates

1. Raise both versions in the root `Cargo.toml`, then commit and push.
2. Publish a GitHub release tagged `v<version>`.

The release workflow then tests both crates on every platform and publishes them
to crates.io. If it fails halfway, run it again.

It logs in through [Trusted Publishing](https://crates.io/docs/trusted-publishing),
which has to be set up once in each crate's settings on crates.io, with the
workflow `release.yml` and the environment `release`.

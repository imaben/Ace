# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

There are no tagged GitHub Releases yet. The crate version in the tree is
`0.1.0-preview`. Older history is summarized only where the existing git
commits already record it; this file does not invent past release dates.

## [Unreleased]

### Changed

- Refreshed the English and Chinese READMEs in a release-oriented layout, with
  real macOS screenshots of the connection, content, structure, and query views.

### Added

- Open-source project files: English and Chinese READMEs, contributor and
  security policies, this changelog, issue forms, and a pull request template.
- `LICENSE` and `NOTICE` for the Apache License 2.0 terms declared in
  `Cargo.toml`.
- `rust-toolchain.toml` pinning Rust 1.100.0 with `rustfmt` and `clippy`.
- A reproducible third-party license inventory and the script used to generate
  it.
- Additional unit tests for connection-string parsing, SQL classification, and
  settings file I/O.

### Changed

- CI now pins the same Rust 1.100.0 toolchain, runs `rustfmt` (non-blocking
  until the tree is fully formatted), and runs Clippy as a required check with
  a documented allowlist for existing lints.
- Workspace package metadata (`authors`, `repository`, `rust-version`) is now
  inherited by member crates so the MSRV pin is actually enforced.
- Relicensed the project from MIT to Apache License 2.0. Third-party notices
  remain in `THIRD_PARTY.md`.
- Set the workspace version to `0.1.0-preview` and aligned the data directory
  with the `com.ace.app` bundle identifier. Existing local data under
  `com.Ace.Ace` is not migrated.

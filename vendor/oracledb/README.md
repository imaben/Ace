# Oracle driver for Ace

This directory contains the library sources of [oracledb 26.0.0-beta.6](https://crates.io/crates/oracledb/26.0.0-beta.6)
from Oracle, upstream commit f1a0d1890d13128c73ba26034d9da70677f3df6c.
See LICENSE.txt and NOTICE.txt for licensing and attribution.

Ace uses the upstream Cargo.toml.orig with the example target removed and
rustls configured for ring, std, TLS 1.2 and logging, with defaults disabled.
In src/transport.rs the client certificate resolver still honors the process
provider and falls back to ring. The upstream fallback references AWS-LC
directly, so changing Cargo features alone would break compilation.

Only library sources and the Markdown files included by lib.rs are needed.
When upgrading, check whether upstream supports ring directly. If so, remove
the workspace patch and this directory. Otherwise refresh from the matching
crate, reapply both edits and check the release dependency tree for aws-lc-sys.

# Ace

[简体中文](README.zh-CN.md)

Ace is a cross-platform desktop database client for **MySQL**, **MariaDB**,
**PostgreSQL**, **KingbaseES** (PostgreSQL-compatible mode), and **SQLite**. It is an independent Rust remake of
[Sequel Ace](https://github.com/Sequel-Ace/Sequel-Ace), with a native GUI
built on [GPUI Kit](https://crates.io/crates/gpui-kit) 0.10.0.

The current source version is **0.1.0**.

## Download

Open [GitHub Releases](https://github.com/imaben/Ace/releases), expand **Assets** on a published release, and choose the package for your platform.

| Platform | Package |
|----------|---------|
| Windows x64 | NSIS `.exe` installer or portable `.zip` |
| macOS Apple Silicon | `.dmg` |
| Linux x86-64 | `.AppImage` |

Windows and macOS may show a system security prompt on first launch. The release workflow uses minisign signatures for in-app update verification.

## Features

- **Connections.** Save, group, search, and import or export connection favorites in Sequel Ace / Sequel Pro plist format. Connection options include TCP/IP, sockets, SSH tunnels, AWS RDS IAM, and TLS with CA and client certificates, depending on the engine.
- **Windows and tabs.** Open multiple windows and connection tabs, and duplicate connected tabs. On Windows, drag to reorder tabs, move them between Ace windows, or pull a tab out into a new window. Moving a tab preserves its live connection and workspace.
- **Browse and edit data.** Pin objects in the sidebar, page through rows, sort by column, filter by column or custom `WHERE`, and edit supported rows. The structure views expose engine-specific actions for columns, indexes, foreign keys, triggers, and table comments.
- **Run SQL.** Execute the current statement, selection, or entire editor. Use syntax highlighting, schema-aware completion, formatting, and `EXPLAIN`. Switch between result sets, revisit history and favorites, and restore SQL drafts per connection.
- **Import and export.** Import SQL files and export query results, the displayed page, or a selected table. Full-table export can apply the current filter and sort order. The desktop dialog supports SQL, CSV, JSON, XML, and HTML. The CLI also exports DOT, offers an interactive shell, and can start a local MCP server.
- **Settings and updates.** Choose a theme and language or follow system settings. The desktop app can check for updates and verify downloadable packages before you confirm installation. The CLI command `ace update-check` reports available updates, including pre-releases.
- **Try it locally.** The source tree includes a SQLite demo database at `demo/demo.db`.

## Known limitations

- Saved passwords are stored in the local `credentials.json` file. OS keychain integration and the Vault OIDC browser flow are pending.
- Keep-alive, disconnect detection, and automatic reconnect are pending.
- Row editing depends on the database engine and available row identifiers. Visual filter building, CSV column mapping, and full session-file compatibility are incomplete.

See the [feature checklist](FEATURES.md) for implementation details and remaining gaps.

## Build from source

### Requirements

- Rust **1.100.0** (see `rust-toolchain.toml`). `rustup` will install the
  pinned toolchain when you enter this directory.
- **Windows:** MSVC build tools and a Windows 10 or later SDK (`rc.exe`
  embeds the application icon).
- **macOS:** Xcode command line tools.
- **Linux:** development packages used in CI, including `pkg-config`,
  `libfontconfig1-dev`, `libfreetype-dev`, `libxkbcommon-dev`,
  `libxkbcommon-x11-dev`, `libxcb1-dev`, `libxcb-xkb-dev`,
  `libxcb-render0-dev`, `libxcb-shape0-dev`, `libxcb-xfixes0-dev`,
  `libx11-dev`, `libwayland-dev`, `libvulkan-dev`, `libssl-dev`, and `cmake`.

### Commands

```bash
git clone https://github.com/imaben/Ace.git
cd Ace
cargo build -p ace-app
cargo run -p ace-app
```

`cargo run -p ace-app` opens the GUI. You can also run the same binary with
subcommands:

```bash
# Print version and driver list
cargo run -p ace-app -- info

# One-shot query (example; use your own URL)
cargo run -p ace-app -- query 'sqlite://demo/demo.db' 'SELECT 1 AS ok'

# Interactive CLI shell
cargo run -p ace-app -- connect 'sqlite://demo/demo.db'
```

Release-profile builds are available with `cargo build -p ace-app --release`.
On macOS, `packaging/build-macos-app.sh` wraps a release binary in
`Ace.app`. `packaging/packager.toml` configures Windows NSIS and Linux AppImage packaging. A tag-triggered release workflow builds Draft
GitHub Release assets for maintainers to review and publish.

## Configuration, data, and uninstall

Ace stores settings and local data under the bundle identifier `com.ace.app`:

| File | Typical Windows location | Typical macOS location | Typical Linux location |
|------|--------------------------|------------------------|------------------------|
| `settings.toml` | `%APPDATA%\com.ace.app\config\settings.toml` | `~/Library/Application Support/com.ace.app/settings.toml` | `~/.config/com.ace.app/settings.toml` |
| `favorites.json` | `%APPDATA%\com.ace.app\data\favorites.json` | `~/Library/Application Support/com.ace.app/favorites.json` | `~/.local/share/com.ace.app/favorites.json` |
| `credentials.json` | `%APPDATA%\com.ace.app\data\credentials.json` | `~/Library/Application Support/com.ace.app/credentials.json` | `~/.local/share/com.ace.app/credentials.json` |
| `history.sqlite3` | `%APPDATA%\com.ace.app\data\history.sqlite3` | `~/Library/Application Support/com.ace.app/history.sqlite3` | `~/.local/share/com.ace.app/history.sqlite3` |
| `query_drafts.json` | `%APPDATA%\com.ace.app\data\query_drafts.json` | `~/Library/Application Support/com.ace.app/query_drafts.json` | `~/.local/share/com.ace.app/query_drafts.json` |

If the platform directories cannot be resolved, Ace falls back to a local
`.ace/` directory. Local development data previously stored under
`com.Ace.Ace` (or `%APPDATA%\Ace\Ace`) is not migrated automatically.

To uninstall a source build, delete the `ace` / `ace.exe` binary (and
`Ace.app` on macOS if you used the packaging script). Then delete the
directories above if you also want to remove favorites, passwords, query
history, and SQL drafts. The Windows installer includes an uninstaller.

Treat `credentials.json` as sensitive. It is a local JSON password store.

## Workspace crates

| Crate | Role |
|-------|------|
| `ace-core` | Domain models, connection info, settings |
| `ace-driver` | Driver / connection / dialect traits |
| `ace-mysql` | MySQL and MariaDB driver |
| `ace-postgres` | PostgreSQL and KingbaseES (PG-compatible mode) driver |
| `ace-sqlite` | SQLite driver |
| `ace-sql` | Split, classify, complete, and format SQL |
| `ace-net` | SSH tunnel, AWS IAM, Vault helpers |
| `ace-io` | Import / export and session formats |
| `ace-bundle` | `.saBundle` runner |
| `ace-mcp` | Local MCP HTTP server |
| `ace-store` | Settings, favorites, credentials, query history |
| `ace-ui` | GPUI desktop UI |
| `ace-update` | Release discovery, signature verification, and update installation |
| `ace-app` | Application binary (`ace`) |

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for build conventions, tests, and
pull-request expectations. Bug and feature reports are welcome via GitHub
Issues.

## Security

Please read [SECURITY.md](SECURITY.md) before reporting a vulnerability.
Do not attach real connection secrets to public issues.

## License

Ace is licensed under the [Apache License 2.0](LICENSE).
See also the [NOTICE](NOTICE) file.

This is an independent remake. It is not affiliated with Sequel Ace, and it
is not a fork of the Sequel Ace source tree. Sequel Ace itself is a separate
project with its own license.

Third-party Rust crates and their licenses are summarized in
[THIRD_PARTY.md](THIRD_PARTY.md), with a generated inventory in
[THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt).

## Acknowledgements

- [Sequel Ace](https://github.com/Sequel-Ace/Sequel-Ace) for the product
  inspiration and the favorites / session formats Ace aims to be compatible
  with.
- [GPUI](https://github.com/zed-industries/zed) and
  [GPUI Kit](https://crates.io/crates/gpui-kit) for the desktop UI toolkit.

<p align="center">
  <img src="assets/icons/ace-64.png" width="72" alt="Ace logo">
</p>

<h1 align="center">Ace</h1>

<p align="center"><b>A cross-platform database client — Sequel Ace, remade in Rust.</b><br>
Native GPUI UI for MySQL, MariaDB, PostgreSQL, KingbaseES, and SQLite.</p>

<p align="center">
  <a href="https://github.com/imaben/Ace/releases"><img src="https://img.shields.io/github/v/release/imaben/Ace?label=version&color=2563eb" alt="Latest release"></a>
  <a href="https://github.com/imaben/Ace/stargazers"><img src="https://img.shields.io/github/stars/imaben/Ace?style=flat&label=stars&color=2563eb" alt="GitHub stars"></a>
  <img src="https://img.shields.io/badge/macOS%20%7C%20Windows%20%7C%20Linux-native-2563eb" alt="Platforms">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-2563eb" alt="Apache-2.0"></a>
</p>

<p align="center"><b>English</b> · <a href="README.zh-CN.md">简体中文</a></p>

<p align="center">
  <img src=".github/assets/hero.png" alt="Ace Query view running SELECT against the SQLite demo database">
</p>

<div align="center">

### Download

Open [GitHub Releases](https://github.com/imaben/Ace/releases), expand **Assets**, and pick the build for your platform:

| Platform | Package |
| --- | --- |
| **Windows x64** | NSIS `.exe` installer, or portable `.zip` |
| **macOS Apple Silicon** | `.dmg` |
| **Linux x86-64** | `.AppImage` |

[All releases](https://github.com/imaben/Ace/releases)

</div>

> [!NOTE]
> The current public version is **0.1.1**. Windows and macOS may show an unsigned-app security prompt on first launch. The release workflow attaches minisign signatures used by in-app update verification.

Ace aims to be a tool again in the traditional sense: open it and get to work, without piling on concepts or unrelated features. The UI stays restrained, the footprint stays light, and attention stays on connecting, browsing, and querying—the things you actually do every day. Professional, and clean enough.

## Why Ace

- **Native desktop UI.** Built with [GPUI Kit](https://crates.io/crates/gpui-kit) — not a WebView, Electron, or Tauri shell.
- **Several engines in one app.** MySQL, MariaDB, PostgreSQL, KingbaseES (PostgreSQL-compatible mode), and SQLite.
- **A familiar Sequel Ace workflow.** Favorites, Structure / Content / Query views, and Sequel Ace / Sequel Pro favorites plist import/export.
- **Easy to build from source.** `cargo run -p ace-app` opens the GUI; `demo/demo.db` is included for a local tryout.

If Ace is useful to you, a ⭐ on GitHub helps other people find it.

## Features

<table>
  <tr>
    <td width="50%" valign="top"><img src=".github/assets/connection.png" alt="New connection screen with engines and methods"><br><b>Connections</b><br>Favorite groups and search; TCP/IP, socket, SSH, AWS RDS IAM, and TLS. Import or export Sequel Ace / Sequel Pro plist favorites.</td>
    <td width="50%" valign="top"><img src=".github/assets/content.png" alt="Content view browsing the users table"><br><b>Browse and edit</b><br>Paging, column sort, WHERE filters, and row editing when identifiers allow. Pin objects in the sidebar.</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src=".github/assets/structure.png" alt="Structure view showing columns and indexes"><br><b>Structure</b><br>Columns, indexes, foreign keys, triggers, and table info, with engine-specific actions via the dialect layer.</td>
    <td width="50%" valign="top"><img src=".github/assets/query.png" alt="Query view with SQL and result grid"><br><b>SQL query</b><br>Run the current statement, selection, or entire editor. Highlighting, completion, formatting, EXPLAIN, history, and result sets.</td>
  </tr>
</table>

- **Windows and tabs.** Multiple windows and connection tabs; on Windows, drag to reorder, move between Ace windows, or tear a tab out.
- **Database sync.** Open the sync workspace from the toolbar or the table context menu (`Sync Table`) to compare same-engine databases across tabs or on the same server. Review and export additive DDL, insert missing rows or update changed rows by a single integer primary key. Target-only rows are retained.
- **Import / export.** Import SQL; export query results, the current page, or a selected table (SQL, CSV, JSON, XML, HTML). The CLI also exports DOT, opens a shell, and can start a local MCP server.
- **Settings and updates.** Theme and language can follow the system. The desktop app can check for updates and verify packages before you confirm install.

See the [feature checklist](FEATURES.md) for what is done and what is still open.

## Known limitations

- Saved passwords live in local `credentials.json`. OS keychain integration and the Vault OIDC browser flow are still pending.
- Keep-alive, disconnect detection, and automatic reconnect are not implemented yet.
- Row editing depends on the engine and available row identifiers. Visual filter building, CSV column mapping, and full session-file compatibility are incomplete.

## Install and run

### Release packages

See [Download](#download) above. There is no official Homebrew / Scoop / apt package — use GitHub Releases only.

### Build from source

You need:

- Rust **1.100.0** (see `rust-toolchain.toml`; `rustup` picks it up in this directory)
- **macOS:** Xcode command line tools
- **Windows:** MSVC build tools and a Windows 10+ SDK
- **Linux:** the CI development packages (`pkg-config`, `libfontconfig1-dev`, `libfreetype-dev`, `libxkbcommon-dev`, `libxcb*`, `libwayland-dev`, `libvulkan-dev`, `libssl-dev`, `cmake`, and related)

```bash
git clone https://github.com/imaben/Ace.git
cd Ace
cargo build -p ace-app --release
cargo run -p ace-app --release
```

On macOS, `packaging/build-macos-app.sh` wraps a release binary as `Ace.app`. `packaging/packager.toml` configures Windows NSIS and Linux AppImage packaging.

Useful subcommands:

```bash
cargo run -p ace-app -- info
cargo run -p ace-app -- query 'sqlite://demo/demo.db' 'SELECT 1 AS ok'
cargo run -p ace-app -- connect 'sqlite://demo/demo.db'
```

## Configuration, data, and uninstall

Ace stores data under the bundle id `com.ace.app`:

| File | Windows | macOS | Linux |
|------|---------|-------|-------|
| `settings.toml` | `%APPDATA%\com.ace.app\config\` | `~/Library/Application Support/com.ace.app/` | `~/.config/com.ace.app/` |
| `favorites.json` / `credentials.json` / `history.sqlite3` / `query_drafts.json` | `%APPDATA%\com.ace.app\data\` | same as above | `~/.local/share/com.ace.app/` |

If platform directories cannot be resolved, Ace falls back to a local `.ace/` directory. Treat `credentials.json` as sensitive.

To uninstall a source build, delete `ace` / `ace.exe` (and `Ace.app` if you packaged it). Delete the directories above only if you also want favorites, passwords, history, and drafts removed. The Windows installer includes an uninstaller.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Bug and feature reports are welcome via GitHub Issues. For vulnerabilities, read [SECURITY.md](SECURITY.md) first — do not attach real connection secrets to public issues.

## License and acknowledgements

Ace is licensed under the [Apache License 2.0](LICENSE) (see also [NOTICE](NOTICE)). This is an independent remake. It is **not** affiliated with Sequel Ace and is not a fork of the Sequel Ace source tree.

Third-party crates are summarized in [THIRD_PARTY.md](THIRD_PARTY.md), with a generated inventory in [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt).

- [Sequel Ace](https://github.com/Sequel-Ace/Sequel-Ace) for product inspiration and the favorites / session formats Ace aims to stay compatible with
- [GPUI](https://github.com/zed-industries/zed) and [GPUI Kit](https://crates.io/crates/gpui-kit) for the desktop UI toolkit

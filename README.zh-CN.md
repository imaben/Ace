<p align="center">
  <img src="assets/icons/ace-64.png" width="72" alt="Ace logo">
</p>

<h1 align="center">Ace</h1>

<p align="center"><b>跨平台数据库客户端，用 Rust 重写 Sequel Ace。</b><br>
原生 GPUI 界面，支持 MySQL / MariaDB / PostgreSQL / 人大金仓 / SQLite。</p>

<p align="center">
  <a href="https://github.com/imaben/Ace/releases"><img src="https://img.shields.io/github/v/release/imaben/Ace?label=version&color=2563eb" alt="Latest release"></a>
  <a href="https://github.com/imaben/Ace/stargazers"><img src="https://img.shields.io/github/stars/imaben/Ace?style=flat&label=stars&color=2563eb" alt="GitHub stars"></a>
  <img src="https://img.shields.io/badge/macOS%20%7C%20Windows%20%7C%20Linux-native-2563eb" alt="Platforms">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-2563eb" alt="Apache-2.0"></a>
</p>

<p align="center"><a href="README.md">English</a> · <b>简体中文</b></p>

<p align="center">
  <img src=".github/assets/hero.png" alt="Ace 查询视图：对 SQLite demo 库执行 SELECT 并展示结果">
</p>

<div align="center">

### 下载

打开 [GitHub Releases](https://github.com/imaben/Ace/releases)，在 **Assets** 中选择对应平台安装包：

| 平台 | 安装包 |
| --- | --- |
| **Windows x64** | NSIS `.exe` 安装包，或便携版 `.zip` |
| **macOS Apple Silicon** | `.dmg` |
| **Linux x86-64** | `.AppImage` |

[全部版本](https://github.com/imaben/Ace/releases)

</div>

> [!NOTE]
> 当前公开版本为 **0.1.1**。Windows / macOS 首次启动时系统可能弹出未签名安全提示；发布流程会为应用内更新附带 minisign 签名校验。

Ace 想做回传统意义上的工具：打开就能干活，不堆概念、不塞无关功能。界面保持克制，体积保持轻量，把注意力留给连接、浏览、查询这些真正每天要用的事——专业，且够干净。

## 为什么选 Ace

- **原生桌面体验。** 基于 [GPUI Kit](https://crates.io/crates/gpui-kit)，不是 WebView / Electron / Tauri。
- **多引擎一把梭。** MySQL、MariaDB、PostgreSQL、人大金仓 KingbaseES（PG 兼容模式）、SQLite。
- **熟悉的 Sequel Ace 工作流。** 收藏夹、多视图（结构 / 内容 / 查询等），并兼容 Sequel Ace / Sequel Pro 收藏夹 plist。
- **可从源码构建。** 一个 `cargo run -p ace-app` 就能打开图形界面；仓库附带 `demo/demo.db` 可本地试用。

如果 Ace 对你有用，欢迎点一颗 ⭐，让更多人看到。

## 功能一览

<table>
  <tr>
    <td width="50%" valign="top"><img src=".github/assets/connection.png" alt="新建连接页，支持多种数据库与连接方式"><br><b>连接管理</b><br>收藏夹分组与搜索，TCP/IP、Socket、SSH、AWS RDS IAM、TLS；可导入导出 Sequel Ace / Sequel Pro plist。</td>
    <td width="50%" valign="top"><img src=".github/assets/content.png" alt="内容视图浏览 users 表数据"><br><b>浏览与编辑</b><br>分页、列排序、WHERE 筛选，编辑符合条件的数据行；侧栏可置顶对象。</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src=".github/assets/structure.png" alt="结构视图展示字段与索引"><br><b>结构视图</b><br>字段、索引、外键、触发器与表信息；按方言提供引擎相关操作。</td>
    <td width="50%" valign="top"><img src=".github/assets/query.png" alt="查询视图执行 SQL 并显示结果"><br><b>SQL 查询</b><br>执行当前 / 选中 / 全部语句，语法高亮、补全、格式化与 EXPLAIN；可查看历史与结果集。</td>
  </tr>
</table>

- **窗口与标签。** 多窗口、多连接标签；Windows 上可拖动排序、跨窗口移动或拖出为独立窗口。
- **数据库同步。** 从顶部工具栏或表右键菜单「同步此表」打开独立同步标签页，支持在同引擎连接标签或同服务器不同库之间对比。可预览和导出结构 SQL，按单列整数主键补缺或更新，保留目标独有记录。
- **导入导出。** 导入 SQL；导出查询结果 / 当前页 / 选中表（SQL、CSV、JSON、XML、HTML）。命令行另支持 DOT、交互 Shell 与本地 MCP 服务。
- **设置与更新。** 主题与语言可跟随系统；桌面端可检查更新并在确认后安装（含签名校验）。

更细的完成度与待办见 [功能清单](FEATURES.md)。

## 已知限制

- 保存的密码位于本地 `credentials.json`。系统钥匙串集成与 Vault OIDC 浏览器登录尚未完成。
- Keep-alive、断线检测与自动重连尚未实现。
- 行编辑范围受方言与行标识限制；可视化筛选构建器、CSV 字段映射与完整会话文件兼容仍待完善。

## 安装与运行

### 下载安装包

见上方 [下载](#下载)。没有 Homebrew / Scoop / apt 等官方包源；请只从本仓库 Releases 获取。

### 从源码构建

需要：

- Rust **1.100.0**（见 `rust-toolchain.toml`，进入目录后 `rustup` 会使用该工具链）
- **macOS：** Xcode 命令行工具
- **Windows：** MSVC 构建工具与 Windows 10+ SDK
- **Linux：** CI 中的开发库（`pkg-config`、`libfontconfig1-dev`、`libfreetype-dev`、`libxkbcommon-dev`、`libxcb*`、`libwayland-dev`、`libvulkan-dev`、`libssl-dev`、`cmake` 等）

```bash
git clone https://github.com/imaben/Ace.git
cd Ace
cargo build -p ace-app --release
cargo run -p ace-app --release
```

macOS 可用 `packaging/build-macos-app.sh` 打成 `Ace.app`；`packaging/packager.toml` 配置了 Windows NSIS 与 Linux AppImage。

常用子命令：

```bash
cargo run -p ace-app -- info
cargo run -p ace-app -- query 'sqlite://demo/demo.db' 'SELECT 1 AS ok'
cargo run -p ace-app -- connect 'sqlite://demo/demo.db'
```

## 配置、数据与卸载

Ace 使用包标识 `com.ace.app`：

| 文件 | Windows | macOS | Linux |
|------|---------|-------|-------|
| `settings.toml` | `%APPDATA%\com.ace.app\config\` | `~/Library/Application Support/com.ace.app/` | `~/.config/com.ace.app/` |
| `favorites.json` / `credentials.json` / `history.sqlite3` / `query_drafts.json` | `%APPDATA%\com.ace.app\data\` | 同上 | `~/.local/share/com.ace.app/` |

无法解析平台目录时会回退到本地 `.ace/`。请将 `credentials.json` 视为敏感文件。

卸载源码构建：删除 `ace` / `ace.exe`（以及打包出的 `Ace.app`）；需要一并清除数据时再删上表目录。Windows 安装包自带卸载程序。

## 参与贡献

见 [CONTRIBUTING.md](CONTRIBUTING.md)。缺陷与功能建议请走 GitHub Issues。安全问题请先阅读 [SECURITY.md](SECURITY.md)，不要在公开 Issue 中附带真实连接机密。

## 许可证与致谢

Ace 使用 [Apache License 2.0](LICENSE)（另见 [NOTICE](NOTICE)）。这是独立重写，与 Sequel Ace **没有隶属关系**，也不是其源码 fork。

第三方依赖见 [THIRD_PARTY.md](THIRD_PARTY.md) 与 [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt)。

- [Sequel Ace](https://github.com/Sequel-Ace/Sequel-Ace)：产品灵感与收藏夹 / 会话格式兼容目标
- [GPUI](https://github.com/zed-industries/zed) / [GPUI Kit](https://crates.io/crates/gpui-kit)：桌面 UI 工具包

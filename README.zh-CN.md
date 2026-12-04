# Ace

[English](README.md)

Ace 是面向 **MySQL**、**MariaDB**、**PostgreSQL**、**人大金仓 KingbaseES**（PostgreSQL 兼容模式）和 **SQLite** 的跨平台
桌面数据库客户端。它是用 Rust 重写的
[Sequel Ace](https://github.com/Sequel-Ace/Sequel-Ace) 独立实现，图形界面基于
[GPUI Kit](https://crates.io/crates/gpui-kit) 0.10.0。

当前源码版本为 **0.1.0**。

## 下载

打开 [GitHub Releases](https://github.com/imaben/Ace/releases)，展开已发布版本的 **Assets**，选择对应平台的安装包。

| 平台 | 安装包 |
|------|--------|
| Windows x64 | NSIS `.exe` 安装包或便携版 `.zip` |
| macOS Apple Silicon | `.dmg` |
| Linux x86-64 | `.AppImage` |

Windows 和 macOS 首次启动时可能显示系统安全提示。发布流程为应用内更新提供 minisign 签名。

## 功能

- **连接。** 支持收藏夹分组、搜索及 Sequel Ace / Sequel Pro plist 导入导出。可用连接方式视数据库而定，包括 TCP/IP、Socket、SSH 隧道、AWS RDS IAM，以及带 CA 和客户端证书的 TLS。
- **窗口与标签。** 支持多窗口、多连接标签和复制已连接标签。Windows 上可以左右拖动排序、拖到另一个 Ace 窗口，或拖出为独立窗口。移动标签会保留原连接和工作区状态。
- **浏览与编辑。** 支持侧栏对象置顶、分页、列排序、按列条件或自定义 `WHERE` 筛选，以及编辑符合条件的数据行。结构视图按数据库方言提供字段、索引、外键、触发器和表注释操作。
- **SQL 查询。** 可执行光标所在语句、选中语句或全文，支持高亮、基于库表结构的补全、格式化和 `EXPLAIN`。可切换多个结果集，查看查询历史和收藏，并按连接恢复 SQL 草稿。
- **导入导出。** 支持导入 SQL 文件，以及导出查询结果、当前页或选中表。整表导出可沿用当前筛选和排序。桌面导出支持 SQL、CSV、JSON、XML、HTML；命令行还支持 DOT 导出和交互式 Shell，也可启动本地 MCP 服务。
- **设置与更新。** 主题和语言可跟随系统，也可在设置页手动选择。桌面端可检查更新、验证下载包签名，并在确认后安装。`ace update-check` 可检查更新，包括预发行版。
- **本地试用。** 源码仓库附带 SQLite 示例库 `demo/demo.db`，无需启动数据库服务器。

## 已知限制

- 保存的密码位于本地 `credentials.json`。系统钥匙串集成和 Vault OIDC 浏览器登录尚未完成。
- Keep-alive、断线检测和自动重连尚未实现。
- 行编辑范围受数据库方言及可用行标识限制。可视化筛选、CSV 字段映射和完整会话文件兼容仍待完善。

实现范围和待补功能见 [功能清单](FEATURES.md)。

## 从源码构建

### 依赖

- Rust **1.100.0**（见 `rust-toolchain.toml`）。在本目录中，`rustup` 会使用该固定工具链。
- **Windows：** MSVC 构建工具以及 Windows 10 或更新的 SDK（`rc.exe` 用于嵌入应用图标）。
- **macOS：** Xcode 命令行工具。
- **Linux：** CI 中使用的开发库，包括 `pkg-config`、`libfontconfig1-dev`、
  `libfreetype-dev`、`libxkbcommon-dev`、`libxkbcommon-x11-dev`、`libxcb1-dev`、
  `libxcb-xkb-dev`、`libxcb-render0-dev`、`libxcb-shape0-dev`、`libxcb-xfixes0-dev`、
  `libx11-dev`、`libwayland-dev`、`libvulkan-dev`、`libssl-dev` 和 `cmake`。

### 命令

```bash
git clone https://github.com/imaben/Ace.git
cd Ace
cargo build -p ace-app
cargo run -p ace-app
```

`cargo run -p ace-app` 会打开图形界面。同一二进制文件也支持子命令：

```bash
# 打印版本和驱动列表
cargo run -p ace-app -- info

# 一次性查询（示例，请换成你自己的连接）
cargo run -p ace-app -- query 'sqlite://demo/demo.db' 'SELECT 1 AS ok'

# 交互式命令行
cargo run -p ace-app -- connect 'sqlite://demo/demo.db'
```

可用 `cargo build -p ace-app --release` 做发布配置构建。在 macOS 上，
`packaging/build-macos-app.sh` 会把 release 二进制打包成 `Ace.app`。
`packaging/packager.toml` 里有 Windows NSIS 和 Linux AppImage 的打包配置。推送 tag 后，发布工作流会生成 Draft GitHub Release 资产，再由维护者手动发布。

## 配置、数据与卸载

Ace 使用包标识符 `com.ace.app` 保存设置和本地数据：

| 文件 | Windows 典型路径 | macOS 典型路径 | Linux 典型路径 |
|------|------------------|----------------|----------------|
| `settings.toml` | `%APPDATA%\com.ace.app\config\settings.toml` | `~/Library/Application Support/com.ace.app/settings.toml` | `~/.config/com.ace.app/settings.toml` |
| `favorites.json` | `%APPDATA%\com.ace.app\data\favorites.json` | `~/Library/Application Support/com.ace.app/favorites.json` | `~/.local/share/com.ace.app/favorites.json` |
| `credentials.json` | `%APPDATA%\com.ace.app\data\credentials.json` | `~/Library/Application Support/com.ace.app/credentials.json` | `~/.local/share/com.ace.app/credentials.json` |
| `history.sqlite3` | `%APPDATA%\com.ace.app\data\history.sqlite3` | `~/Library/Application Support/com.ace.app/history.sqlite3` | `~/.local/share/com.ace.app/history.sqlite3` |
| `query_drafts.json` | `%APPDATA%\com.ace.app\data\query_drafts.json` | `~/Library/Application Support/com.ace.app/query_drafts.json` | `~/.local/share/com.ace.app/query_drafts.json` |

如果无法解析平台目录，Ace 会回退到本地 `.ace/` 目录。此前本地开发数据若写在
`com.Ace.Ace`（或 `%APPDATA%\Ace\Ace`）下，不会自动迁移。

卸载源码构建时，删除 `ace` / `ace.exe` 即可（若使用过打包脚本，同时删除
`Ace.app`）。如果也要清除收藏夹、密码、查询历史和 SQL 草稿，请再删除上表中的目录。
Windows 安装包自带卸载程序。

请将 `credentials.json` 视为敏感文件，它是本地 JSON 密码存储。

## 工作区 crate

| Crate | 作用 |
|-------|------|
| `ace-core` | 领域模型、连接信息、设置 |
| `ace-driver` | 驱动 / 连接 / 方言接口 |
| `ace-mysql` | MySQL 与 MariaDB 驱动 |
| `ace-postgres` | PostgreSQL 与人大金仓 KingbaseES（PG 兼容模式）驱动 |
| `ace-sqlite` | SQLite 驱动 |
| `ace-sql` | SQL 拆分、分类、补全与格式化 |
| `ace-net` | SSH 隧道、AWS IAM、Vault 辅助 |
| `ace-io` | 导入 / 导出与会话格式 |
| `ace-bundle` | `.saBundle` 运行器 |
| `ace-mcp` | 本地 MCP HTTP 服务 |
| `ace-store` | 设置、收藏夹、凭据、查询历史 |
| `ace-ui` | GPUI 桌面界面 |
| `ace-update` | 发现发行版、签名校验和更新安装 |
| `ace-app` | 应用程序二进制（`ace`） |

## 参与贡献

构建约定、测试和 Pull Request 要求见 [CONTRIBUTING.md](CONTRIBUTING.md)。
欢迎通过 GitHub Issues 提交缺陷或功能建议。

## 安全

报告漏洞前请先阅读 [SECURITY.md](SECURITY.md)。请勿在公开 Issue 中附加真实的连接机密。

## 许可证

Ace 使用 [Apache License 2.0](LICENSE)。另见 [NOTICE](NOTICE) 文件。

这是独立重写，与 Sequel Ace 没有隶属关系，也不是 Sequel Ace 源码仓库的 fork。
Sequel Ace 是采用其自身许可证的独立项目。

第三方 Rust crate 及其许可证见 [THIRD_PARTY.md](THIRD_PARTY.md)，完整清单见
[THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt)。

## 致谢

- [Sequel Ace](https://github.com/Sequel-Ace/Sequel-Ace)：产品灵感，以及 Ace 希望兼容的收藏夹 / 会话格式。
- [GPUI](https://github.com/zed-industries/zed) 与
  [GPUI Kit](https://crates.io/crates/gpui-kit)：桌面 UI 工具包。

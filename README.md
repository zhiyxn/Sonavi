# Sonavi

Sonavi（听屿）是一款轻量、简洁、跨平台的 Navidrome、Subsonic 与 OpenSubsonic 桌面音乐客户端。

基于 **Tauri v2 + Rust 原生音频引擎 + Vue 3** 构建，正式支持 **Windows 11 x64**、**macOS 13+ Intel x64** 与 **macOS 13+ Apple Silicon arm64**。

## 界面预览

Sonavi v0.2.0-rc.1 在 macOS Intel 上的实机截图，使用本地测试数据。点击图片查看原图。

[![浅色主题下的专辑库，展示十张专辑封面和底部播放栏](docs/screenshots/albums-light.png)](docs/screenshots/albums-light.png)

| 专辑详情 · 深色 | 播放队列 · 浅色 | 同步歌词 · 深色 |
| :---: | :---: | :---: |
| [![《潮汐来信》的专辑详情和当前播放曲目](docs/screenshots/album-dark.png)](docs/screenshots/album-dark.png) | [![音乐列表和右侧展开的播放队列](docs/screenshots/queue-light.png)](docs/screenshots/queue-light.png) | [![《把黄昏寄给你》的同步歌词，当前行以琥珀色高亮](docs/screenshots/lyrics-dark.png)](docs/screenshots/lyrics-dark.png) |

## English overview

Sonavi is a lightweight, native-feeling cross-platform desktop music client for **Navidrome, Subsonic, and OpenSubsonic** servers. One **Tauri v2 (Rust backend & native audio engine) + Vue 3 + TypeScript** codebase targets **Windows 11 x64, macOS 13+ Intel x64, and macOS 13+ Apple Silicon arm64**. MIT licensed.

- **Lightweight native architecture**: Rust audio engine (`symphonia` + `cpal`) with bounded chunked HTTP Range streaming (no full-track RAM buffering) and low-memory background playback—closing the window releases the WebView while Rust keeps playing;
- **Calm, native-inspired UI**: warm stone & amber light/dark themes with grouped sidebar navigation, translucent sticky toolbars, album/artist/playlist hero views, cover-thumb track tables, circular artist galleries, and an immersive lyrics view;
- **Full Subsonic / OpenSubsonic workflow**: token+salt authentication, capability probing with graceful degradation, multi-server account management (up to 20 saved profiles), server-side pagination with 500-track chunked browsing, in-page search, favorites, playlists, playback queue (shuffle / repeat / reorder), synced & plain lyrics, and scrobbling;
- **Transcoding & diagnostics**: original stream playback, optional MP3-compatible transcoding with `transcodeOffset` seeking, unified proxy policy, account-isolated cover cache (128 MiB LRU), and redacted diagnostics export;
- **Desktop integration**: Windows tray & macOS menu-bar controls, native OS media keys (SMTC / Now Playing), single-instance lock, safe restart, paused queue restore, Simplified Chinese / English UI, and update checks with browser download links;
- **Security boundaries**: credentials stored exclusively by the Rust backend in a local `AES-256-GCM` encrypted vault inside the app data directory (owner-only permissions, no OS Keychain prompts, no plaintext fallback), strict Tauri CSP (`default-src 'none'`), `withGlobalTauri: false`, and never bypassing TLS verification;
- **Releases**: the latest published pre-release is [v0.1.0-rc.8](https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.8) (legacy Electron build; verify with `SHA256SUMS.txt`). The Tauri v2 + Rust architecture is currently on `main` and awaiting its first cross-platform release build.

Project documentation is currently written in Chinese; an English translation is planned.

## 核心特性

- **轻量原生架构（Tauri v2 + Rust）**：独立 Rust 原生音频引擎（`symphonia` + `cpal`），采用有界分块 HTTP 流式传输与解码，不把整首无损音频读入内存；关闭窗口默认销毁 WebView 释放内存，由 Rust 后台持续播放、响应系统媒体键并上报播放记录；
- **克制安静的原生桌面界面**：暖石色与琥珀色浅/深双主题，提供分组侧栏、磨砂吸顶工具栏、顶部大封面 Hero 详情页、带迷你封面与等宽时长的音乐表格、圆形艺术家画廊、带封面播放队列与大视窗同步歌词；
- **开放协议优先**：使用标准 Subsonic / OpenSubsonic 协议连接 Navidrome 等服务器，支持 token+salt 认证与能力自动探测，不依赖私有 Web API；
- **多服务器管理**：支持保存最多 20 个服务器账号，切换前二次确认，凭据仅由 Rust 后端以本地 `AES-256-GCM` 加密保存于应用数据目录（不触发系统钥匙串弹窗，绝不回退明文）；
- **流畅音乐库浏览与检索**：支持音乐、专辑、艺术家服务端分页与页内搜索（音乐浏览支持按 500 首分块静默预取与本地瞬时翻页），以及收藏与完整歌单管理；
- **可靠播放与网络策略**：支持原始音频流、MP3 兼容转码（支持 `transcodeOffset` 进度跳转）、统一系统/直连/手动代理、按账号隔离的 128 MiB LRU 封面缓存与脱敏连接诊断导出；
- **桌面集成与双语**：Windows 托盘 / macOS 菜单栏播控、系统媒体键、单实例防多开、安全重启、暂停队列跨重启恢复、简体中文 / 英文界面切换，以及启动/手动检查更新（浏览器下载安装包）。

## 下载与构建

### 公开测试版下载

当前 GitHub Releases 最新公开安装包仍为上一代架构的 [v0.1.0-rc.8 Pre-release](https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.8)（历史版本见 [所有 Releases](https://github.com/zhiyxn/Sonavi/releases)）：

- Windows x64：`Sonavi-0.1.0-rc.8-win-x64.exe`
- macOS Intel x64：`Sonavi-0.1.0-rc.8-mac-x64.dmg`
- macOS Apple Silicon arm64：`Sonavi-0.1.0-rc.8-mac-arm64.dmg`

下载后请使用 Release 中的 `SHA256SUMS.txt` 校验文件完整性。当前 `main` 分支的 Tauri v2 + Rust 新版安装包将在完成三平台验证后发布。

### 从源码运行（Tauri v2 + Rust）

环境要求：Node.js `22.x`（参见 `.nvmrc`）、Rust stable 工具链，以及对应平台的 Tauri v2 系统构建依赖。

```bash
npm ci
npm run dev
```

常用命令：

- `npm run lint` / `npm run typecheck` / `npm test`：前端代码检查、类型检查与单元测试
- `npm run test:rust`：Rust 后端与音频引擎测试
- `npm run build:mac:x64` / `npm run build:mac:arm64` / `npm run build:win`：对应原生平台安装包构建

## 安装提示

公开测试版安装包均未经过正式商业签名与公证：

- Windows 可能显示 SmartScreen“未知发布者”提示；
- macOS 可能被 Gatekeeper 阻止首次启动。

请仅从本项目 GitHub Releases 下载并核对 SHA-256，切勿关闭 SmartScreen、Gatekeeper、TLS 或其他系统安全保护。确认文件可信后，macOS 用户可在“系统设置 → 隐私与安全性”中选择“仍要打开”。

## 当前状态

- `main` 分支已完成 **Tauri v2 + Rust 原生音频引擎**迁移、Electron 遗留清理、音乐页 `search3` 500 首分块预取与全新桌面 UI 重构；
- **macOS Intel x64** 已完成本机前后端测试、应用构建、真实服务器无损 FLAC 播放、500 首分页、歌词与 Scrobble 诊断验证；
- **Windows 11 x64** 与 **macOS Apple Silicon arm64** 的新 Tauri 架构实机运行、打包与物理听音仍待验证；
- Sonavi 仍处于 Pre-release 开发测试阶段，不代表正式稳定版。

## 开源协议

Sonavi 使用 [MIT License](LICENSE)。

## 文档

开发规范、架构设计、安全边界、测试报告与发布检查位于 [`docs/`](docs/)，包括 [架构说明](docs/ARCHITECTURE.md)、[测试报告](docs/TEST-REPORT.md)、[已知问题](docs/KNOWN-ISSUES.md) 和 [发布检查清单](docs/RELEASE-CHECKLIST.md)。

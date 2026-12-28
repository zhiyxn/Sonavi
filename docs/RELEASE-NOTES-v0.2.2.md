# Sonavi 0.2.2

`v0.2.2` 是 `v0.2.1` 的歌单大响应适配、播放器滑块交互优化与 CI 发布稳定性补丁版，同等支持 Windows 11 x64、macOS 13+ Intel x64 与 macOS 13+ Apple Silicon arm64。

## 下载

- Windows x64：`Sonavi-0.2.2-win-x64.exe`
- macOS Intel x64：`Sonavi-0.2.2-mac-x64.dmg`
- macOS Apple Silicon arm64：`Sonavi-0.2.2-mac-arm64.dmg`
- `SHA256SUMS.txt`：上述三份安装包的 SHA-256 校验值

## 相对 v0.2.1 的主要修复与改进

### 歌单大响应与慢服务适配
- **放宽歌单接口限额**：将 OpenSubsonic `getPlaylists`（全部歌单列表）与 `getPlaylist`（单个歌单详情）的默认超时由 12 秒提高到 45 秒、响应体上限由 1 MiB 提高到 16 MiB（与 `getArtists` 对齐），适配歌单数量较多或单歌单曲目较多的服务器；其余常规接口仍维持 12 秒 / 1 MiB 安全边界。
- **关闭歌单查询自动重试**：歌单列表与详情加载失败时不再默认连续重试 3 次，保留页面内的原地「重试」与顶部刷新入口，避免慢响应超时后的重复请求堆积。

### 播放器音量与进度条滑块交互
- **消除音量拖动圆点抖动**：`setVolume` 改为同步乐观更新，对发往 Rust 原生播放器的音量 IPC 进行单飞合并并在短保护窗口内忽略旧/迟到快照对音量的覆写；同时移除滑块圆点的 `group-hover:scale-105` 与 `transform` 过渡冲突、稳定 `volumeModelValue` 引用，解决 Windows DPI 下拖动圆点跳动与亚像素抖动。
- **优化播放进度条拖动体验**：为原生 `seek` 增加短保护窗口以防止松手瞬间被迟到的旧进度快照拉回，并在拖动进度条时同步预览左侧时间数字。

### 构建与发布流水线
- 隔离 CI `concurrency` 分组并仅在 PR 自动取消旧运行，普通 `push main` 不再抢占紧缺的 `macos-15` 资源池；打包与发布工作流将 Rust 单测/集成测试合并到对应平台打包节点同机串行执行（使用独立测试产物目录并在完成后清理，保持 `release-ci` 缓存纯净），将单次打包/发布对 `macos-15` 与 `windows-2025` 的并发申请从 2 台降为 1 台。

## 验证状态

- Windows x64（Node.js v22.19.0）本地已完成 `node scripts/tauri-bundle.mjs validate-tag v0.2.2`、`npm run lint`（0 warning）、`npm run typecheck`、`npm test`（20 个测试文件 / 115 项测试）、`npm run build` 与 `git diff --check`，全部通过；详见 `docs/TEST-REPORT.md`。
- 本次 `v0.2.2` 必须由 GitHub Actions `Sonavi Tauri Release` 在 Windows x64、macOS Intel x64 与 macOS Apple Silicon arm64 原生 runner 上全部通过前端检查、高危依赖审计、Rust 单元与集成测试（含超 1 MiB 大歌单模拟测试）、打包与产物校验后自动发布。
- **未验证**：本地 Windows 环境未安装 Rust 工具链，Rust 测试待由 Release 工作流三平台门禁执行；Windows 11 x64（含不同 DPI 拖动滑块）、macOS Intel x64 与 macOS Apple Silicon arm64 实机运行、真实多歌单服务器响应及音频听音验收均标为未验证。

## 安全说明

- **未签名/未公证说明**：本版本尚未使用正式发行证书（Windows 安装包未进行 Authenticode 签名；macOS Intel 包未签名、Apple Silicon 包可能仅含 ad-hoc 签名，两个 macOS 包均未公证）。下载后请务必核对 `SHA256SUMS.txt`，切勿关闭 Gatekeeper、SmartScreen 或 TLS 证书校验；可信文件如被 macOS 拦截，请通过“系统设置 → 隐私与安全性 → 仍要打开”放行。

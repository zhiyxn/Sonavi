# Sonavi 0.2.1

`v0.2.1` 是 `v0.2.0` 的桌面体验与封面修复补丁版，同等支持 Windows 11 x64、macOS 13+ Intel x64 与 macOS 13+ Apple Silicon arm64。

## 下载

- Windows x64：`Sonavi-0.2.1-win-x64.exe`
- macOS Intel x64：`Sonavi-0.2.1-mac-x64.dmg`
- macOS Apple Silicon arm64：`Sonavi-0.2.1-mac-arm64.dmg`
- `SHA256SUMS.txt`：上述三份安装包的 SHA-256 校验值

## 相对 v0.2.0 的主要修复与改进

### 播放器与系统媒体控制封面
- **修复底部播放条封面缺失**：
  - 为从旧版暂停队列恢复且缺少 `coverArtId` 的曲目补充基于标准 OpenSubsonic `getSong` 的后台封面回补，并持久化回队列状态；
  - 修复锁屏/休眠唤醒轮换会话句柄后，从 `<KeepAlive>` 缓存页面点播歌曲导致封面 404 的问题（自动为同活跃会话重签当前 epoch 封面句柄，并在网络恢复后刷新所有页面查询）；
  - 为底部播放条、队列抽屉与歌词头部封面补充加载失败降级占位、URL 变更重置与网格尺寸约束。
- **系统控制中心 / SMTC 封面同步**：
  - 复用 Rust 本地封面缓存将当前曲目封面原子落盘为应用数据目录内的本地 `file://` 图片供系统媒体控制展示（macOS 控制中心 Now Playing 与 Windows SMTC），不向系统暴露认证 URL 或 WebView 私有协议；仅在元数据或封面变更时刷新，并在停止播放、断开连接或退出时清理临时封面文件。

### 状态栏 / 系统托盘交互
- **点击状态栏图标优先弹出快捷菜单**：左右键点击状态栏/系统托盘图标均直接弹出控制菜单（显示 Sonavi、播放/暂停、上一首、下一首、重启 Sonavi、真正退出 Sonavi），仅在点击「显示 Sonavi」时显示或重建主窗口。

### 构建与发布流水线
- 新增 CI 专用 `release-ci` profile（thin LTO + `codegen-units = 16`）并拆分前端检查、Rust 单测与三平台打包作业及独立缓存键，提升三平台 CI 与发布构建效率；本地默认构建仍保留 fat LTO 配置。

## 验证状态

- macOS Intel x64 本地已完成 `node scripts/tauri-bundle.mjs validate-tag v0.2.1`、`npm run lint`（0 warning）、`npm run typecheck`、`npm test`（20 个测试文件 / 111 项测试）、`npm run build`、`cargo test --locked --offline`（43 项单元测试 + 2 项本地 HTTP/Symphonia 集成测试），全部通过；详见 `docs/TEST-REPORT.md`。
- 本次 `v0.2.1` 必须由 GitHub Actions `Sonavi Tauri Release` 在 Windows x64、macOS Intel x64 与 macOS Apple Silicon arm64 原生 runner 上全部通过前端检查、Rust 测试、高危依赖审计、打包与产物校验后自动发布。
- **未验证**：Windows 11 x64 与 macOS Apple Silicon arm64 实机运行、状态栏菜单交互、macOS 控制中心 / Windows SMTC 封面渲染（含 WebP 编码兼容性），以及真实 Navidrome 服务器听音与锁屏/休眠复验。

## 安全说明

- **未签名/未公证说明**：本版本尚未使用正式发行证书（Windows 安装包未进行 Authenticode 签名；macOS Intel 包未签名、Apple Silicon 包可能仅含 ad-hoc 签名，两个 macOS 包均未公证）。下载后请务必核对 `SHA256SUMS.txt`，切勿关闭 Gatekeeper、SmartScreen 或 TLS 证书校验；可信文件如被 macOS 拦截，请通过“系统设置 → 隐私与安全性 → 仍要打开”放行。

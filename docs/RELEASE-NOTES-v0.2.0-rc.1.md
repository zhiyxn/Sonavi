# Sonavi 0.2.0-rc.1 测试版

这是 Sonavi 完成 **Tauri v2 + Rust 原生音频引擎** 架构切换与 **EchoBox 风格全站 UI 重构** 后的首个跨平台候选测试版，同等面向 Windows 11 x64、macOS 13+ Intel x64 与 macOS 13+ Apple Silicon arm64 用户试用。

本版本以 GitHub **Pre-release** 形式提供，未标记为 Latest 或正式稳定版。

## 下载

- Windows x64：`Sonavi-0.2.0-rc.1-win-x64.exe`
- macOS Intel x64：`Sonavi-0.2.0-rc.1-mac-x64.dmg`
- macOS Apple Silicon arm64：`Sonavi-0.2.0-rc.1-mac-arm64.dmg`
- `SHA256SUMS.txt`：上述三份安装包的 SHA-256 校验值

## 相对 v0.1.0-rc.8 的主要变化

### 架构与原生音频引擎
- 全面移除 Electron 宿主与构建链路，切换为 **Tauri v2 + Rust** 桌面宿主，显著缩小安装包体积并降低驻留内存占用。
- 启用 Rust 原生唯一音频引擎（`symphonia` 解码 + `cpal` 音频输出 + `souvlaki` 系统媒体控制），支持有界异步分块流式传输（`tokio::sync::mpsc` 背压控制与零延迟切歌取消）、原生 Range 跳转、兼容转码回退、音频设备热插拔自动重建与关窗释放 WebView 后台播放。

### EchoBox 风格 UI 与浏览体验
- 保留 Sonavi 暖石色画布与琥珀色强调（浅色/深色双主题），重做全站布局与交互：统一吸顶玻璃工具栏、专辑/艺术家/歌单顶部大封面 Hero（含「播放全部」「随机播放」）、带 40px 迷你封面的通透表格式曲目列表、正圆头像艺术家画廊、按需展开的新建歌单面板、78px 纤薄底部播放栏（带封面队列抽屉与大视窗沉浸式歌词）以及 macOS 分组列表式设置页。
- 优化音乐页 `search3` 500 首分块拉取与本地切片翻页体验，临近块尾自动静默预取。
- 修复切回专辑列表页时因占位塌陷与切页过渡滚动事件导致的滚动位置乱跳问题。
- 为 `getCoverArt` 补充标准 `size=600` 缩放参数并将单张封面安全上限提升至 `12 MiB`，大幅降低大图封面的带宽、内存占用与队列延迟。

### 凭据安全、诊断与桌面生命周期
- 移除系统钥匙串依赖，改为 Rust 后端管理的本地 `AES-256-GCM` 加密凭据库（`appDataDir` 内随机 256 位主密钥 + 每条随机 96 位 Nonce + `profile_id` AAD 校验，`0600` 权限，不写明文），解决未签名 macOS 包反复弹钥匙串授权窗的问题，并保持启动自动登录与多服务器切换。
- 重构面向 Tauri v2 + Rust 的脱敏诊断体系（Schema v6），Release 构建自动启用 `Lean` 精简日志（上限 60 条 / 64 KiB / 紧凑 JSON，保留 P50/P95 延迟与异常追踪），设置页隐藏冗长日志列表仅保留一键「导出诊断日志」。
- 修复应用重启生命周期（改用 `app.request_restart()` 确保安全释放单实例锁与音频资源，并在退出/重启前保存主窗口位置与尺寸）及 macOS App Nap 合并定时器引发的休眠/唤醒误报。

## 验证状态

- macOS Intel x64 本地已完成 `npm audit --audit-level=high`（0 critical / 0 high）、`npm run lint`（0 warning）、`npm run typecheck`、`npm test`（20 个测试文件 / 107 项测试）、`npm run build`、`cargo test`（21 项 Rust 单元测试 + 1 项本地 HTTP/Symphonia 集成测试）、`cargo check --release` 与 `node scripts/tauri-bundle.mjs validate-tag v0.2.0-rc.1` 校验；本机 macOS Intel x64 已完成一轮 Schema v6 实机点播/切歌/关窗后台播放复测，详细记录见 `docs/TEST-REPORT.md`。
- Windows x64、macOS Intel x64 与 macOS Apple Silicon arm64 必须在本次 GitHub Actions 原生 runner 上全部通过 `Sonavi Tauri Release` 门禁（前端/Rust 测试、高危依赖审计、原生 `tauri build` 打包与产物校验）后，才会自动创建本 Pre-release。
- Windows 11 x64 与 macOS Apple Silicon arm64 实机安装、桌面托盘/媒体键、重启恢复与物理听音验收目前为**未验证**，欢迎在对应系统试用并反馈。

## 已知限制与升级说明

- **首次从 v0.1.0-rc.x 升级需重新登录**：`v0.2.0-rc.1` 已从 Electron 迁移至 Tauri v2 并将凭据存储切换为本地 `AES-256-GCM` 加密库，不会自动读取旧版系统钥匙串或旧 Electron `userData` 中的凭据与设置。首次启动后请重新填写服务器信息并勾选记住密码，后续打开将自动登录。
- 下载后请先核对 `SHA256SUMS.txt`，退出旧版 Sonavi 后再执行安装。
- 依赖审计中高危/严重漏洞为 0 项，仅保留开发期构建/测试工具链中的中危建议，不影响打包运行产物。

## 重要安全说明

本候选版尚未使用正式发行证书：Windows 安装包未进行 Authenticode 签名；macOS Intel 包未签名，Apple Silicon 包可能仅含 ad-hoc 签名；两个 macOS 包均未公证。操作系统可能提示未知发布者或拦截首次启动。

请仅在确认安装包来自本项目 GitHub Release 且 SHA-256 与 `SHA256SUMS.txt` 一致后再运行。不要关闭 Gatekeeper、SmartScreen、TLS 证书校验或其他系统安全保护；可信文件如被 macOS 拦截，请通过“系统设置 → 隐私与安全性 → 仍要打开”放行。

# Sonavi 0.2.0

`v0.2.0` 是 Sonavi 切换至 **Tauri v2 + Rust 原生音频引擎** 与 **EchoBox 风格全站 UI** 后的首个 `0.2.0` 发行版，同等支持 Windows 11 x64、macOS 13+ Intel x64 与 macOS 13+ Apple Silicon arm64。

## 下载

- Windows x64：`Sonavi-0.2.0-win-x64.exe`
- macOS Intel x64：`Sonavi-0.2.0-mac-x64.dmg`
- macOS Apple Silicon arm64：`Sonavi-0.2.0-mac-arm64.dmg`
- `SHA256SUMS.txt`：上述三份安装包的 SHA-256 校验值

## 相对 v0.2.0-rc.1 的主要修复与改进

### 音频引擎、流传输与播放稳定性
- **保留底层传输失败分类**：音频流错误在网络边界剥离请求 URL，播放器仅接收固定分类与安全文案；`BoundedRangeStream` 使用可重置的错误状态记录并透传断流、超时与 Range 重开失败，避免解复用器或格式探测将传输中断误判为正常结束或格式不支持；修复服务端返回定长 `206` 子区间时提前结束的问题。
- **队列与状态机加固**：修复随机播放首曲固定顺序、原生快照 `canGoNext` 状态同步、停止/清空后隔离旧播放任务代号与迟到事件、主动清空队列同步清除当前账号磁盘副本，以及 `Loading` 状态下切换播放/暂停的状态同步。
- **定位、回退与 Scrobble 修正**：修复暂停恢复后按原始或 `transcodeOffset` 偏移起播；初始定位失败时正确归类网络/取消原因并在真定位失败后重置进度，避免重试死循环；原始解码失败回退 MP3 转码时同步更新当前条目的流模式与跳转能力；无时长元数据曲目保留已探测时长；按真实累计听取时长与经过时间判定自然结束补报，排除显式跳转，同时不再误伤锁屏恢复、断流自动恢复或切换策略后的续播。
- **恢复封面与系统锁屏/休眠监听**：队列持久化保留同会话封面资源 ID 并在恢复与唤醒时重建句柄；macOS 接入 `NSDistributedNotificationCenter` 与 `NSWorkspace` 锁屏/休眠通知，Windows 接入独立隐藏窗口监听 `WM_WTSSESSION_CHANGE` 与 `WM_POWERBROADCAST`，配合时钟差兜底在全部挂起原因解除后统一刷新连接与句柄并保持暂停。

### 数据安全、界面与体验
- **歌单与凭据库保护**：歌单移除歌曲期间直至最新详情返回前锁定按索引删除，刷新失败隐藏旧详情防止错删；凭据索引与加密库仅在文件不存在时初始化，拒绝覆盖损坏文件、未知版本或缺失密钥的非空库；单条密文损坏时支持重新保存密码覆盖修复，删除密文或写索引失败时保留/回滚数据避免静默丢失。
- **更新检查与诊断边界**：更新检查的请求与正文读取共享 10 秒超时并按块限制在 1 MiB 以内，兼容大小写无关的 `Content-Type`；封面网络错误入诊断前先剥离 URL。
- **文档与双语完善**：补齐 11 条后端新增错误与状态文案的 `en-US` 英文翻译；更新 README 界面预览截图（浅色/深色）与 Tauri v2 架构文档。

## 从 v0.1.0-rc.x 升级的主要变化

- 架构由 Electron 切换为 **Tauri v2 + Rust 原生音频引擎**（`symphonia` + `cpal` + `souvlaki`），支持关窗释放 WebView 低内存后台播放。
- 重做 EchoBox 风格全站布局（浅色/深色主题、专辑/艺术家/歌单 Hero、迷你封面曲目表、正圆头像艺术家画廊、78px 底部播放栏、封面队列抽屉与沉浸式歌词）。
- 凭据改用本地 `AES-256-GCM` 加密库（`appDataDir`，Unix `0600` 权限，不写明文），不再依赖系统钥匙串。
- 诊断升级至 Schema v6，Release 构建默认启用 `Lean` 精简日志模式。

## 验证状态

- macOS Intel x64 本地已完成 `node scripts/tauri-bundle.mjs validate-tag v0.2.0`、`npm run lint`（0 warning）、`npm run typecheck`、`npm test`（20 个测试文件 / 111 项测试）、`npm run build`、`cargo check --release` 与 `cargo test`（41 项单元测试 + 2 项本地 HTTP/Symphonia 集成测试），全部通过；详见 `docs/TEST-REPORT.md`。
- 本次 `v0.2.0` 必须由 GitHub Actions `Sonavi Tauri Release` 在 Windows x64、macOS Intel x64 与 macOS Apple Silicon arm64 原生 runner 上全部通过测试、高危依赖审计、打包与产物校验后自动发布。
- **未验证**：Windows 11 x64（含 MSVC 实机安装、托盘与锁屏/Modern Standby 休眠）、macOS Apple Silicon arm64 实机、真实 Navidrome 服务器听音与系统锁屏/唤醒交付。

## 升级与安全说明

- **从 v0.1.0-rc.x 升级需重新登录**：本地加密库不会自动迁移旧版系统钥匙串或旧 Electron `userData` 中的凭据与设置。
- **未签名/未公证说明**：本版本尚未使用正式发行证书（Windows 安装包未进行 Authenticode 签名；macOS Intel 包未签名、Apple Silicon 包可能仅含 ad-hoc 签名，两个 macOS 包均未公证）。下载后请务必核对 `SHA256SUMS.txt`，切勿关闭 Gatekeeper、SmartScreen 或 TLS 证书校验；可信文件如被 macOS 拦截，请通过“系统设置 → 隐私与安全性 → 仍要打开”放行。

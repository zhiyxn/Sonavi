# 架构决策记录

## D001：Windows 与 macOS 从首版起同等支持

- 日期：2026-09-13
- 状态：已接受，覆盖旧约定

撤销所有“Windows 优先、macOS 后续适配”及相反方向的单平台优先约定。首版正式目标是 Windows 11 x64、macOS 13+ x64 与 macOS 13+ arm64。验证证据按平台分别记录，缺少环境时写“未验证”，不改变范围。

## D002：单仓库、单 renderer、最小平台适配

- 日期：2026-09-13
- 状态：已接受

共享客户端、认证、数据、播放、缓存、设置、页面与组件。实际操作系统差异集中到 `src/main/platform/` 和未来少量 main 系统服务中。禁止分别复制 Windows/Mac 页面，也不预建与真实需求无关的适配框架。

## D003：P01 使用原生窗口装饰

- 日期：2026-09-13
- 状态：已接受

BrowserWindow 使用 `frame: true` 与 `titleBarStyle: default`。设计图的 macOS 标题栏不进入共享 renderer，避免 Windows 假按钮和 macOS 双重控制。定制标题栏如有明确需求，须在后续阶段重新决策并双平台验证。

## D004：Electron 44.3.0 与 macOS 13 基线

- 日期：2026-09-13
- 状态：已接受

截至核验日，Electron 官方稳定版本页列出 44.3.0；Electron 44 官方说明 macOS 13 Ventura 或更高版本为最低运行要求。因此 P01 锁定 `electron@44.3.0`，与既定 macOS 13 基线一致。electron-vite 锁定 5.0.0，Node 锁定 22.19.0，满足其 Node 22.12+ 要求。升级 Electron 时必须重新核对三个目标架构、最低系统与 safeStorage 行为。

来源：

- https://releases.electronjs.org/release/v44.3.0
- https://www.electronjs.org/blog/electron-44-0
- https://electron-vite.org/guide/

## D005：P01 不实现后台播放承诺

- 日期：2026-09-13
- 状态：已接受

P01 当时采用 Windows 关闭即退出、macOS 关闭后可重建窗口的基础行为；该段生命周期决定已由 D017 的 P09 正式规则取代。P01 界面当时的 AudioEngine 仍是占位。

## D006：原始解压资料保持只读参考

- 日期：2026-09-13
- 状态：已接受

`Sonavi_UI_v0.1/` 和 `navidrome-vibe-coding-kit/` 保留原貌。它们包含历史单平台优先描述，不再是执行规范；根 `AGENTS.md` 与根 `docs/` 是当前唯一执行文档。这一选择既保存原始依据，也避免改写历史参考包。

## D007：公共 Subsonic token 认证与 main 网络边界

- 日期：2026-09-13
- 状态：已接受

P02 首选 Subsonic 1.13+ 的 token/salt 认证：每次请求生成至少 6 字符的随机 salt，并计算 UTF-8 `md5(password + salt)`。密码不作为 `p` 参数发送；连接 URL 不跟随重定向，避免认证参数被带到未确认目标。renderer 只能调用固定的连接测试 IPC，不能发起任意 URL 请求。响应同时检查 HTTP 层、内容类型、1 MiB 大小上限、JSON 结构与 `subsonic-response.status`。

来源：

- https://opensubsonic.netlify.app/docs/api-reference/
- https://opensubsonic.netlify.app/docs/endpoints/ping/
- https://opensubsonic.netlify.app/docs/endpoints/getopensubsonicextensions/
- https://opensubsonic.netlify.app/docs/endpoints/getmusicfolders/

## D008：safeStorage 不可用时仅会话使用

- 日期：2026-09-13
- 状态：已接受

CredentialStore 使用当前锁定 Electron 44.3.0 类型中存在的异步 `isAsyncEncryptionAvailable`、`encryptStringAsync` 与 `decryptStringAsync`。只有系统加密成功后才写入 userData；不可用、加密失败或文件写入失败均返回 `session-only`，绝不落盘明文。恢复时遵循 `shouldReEncrypt` 完成密钥轮换；显式“退出并忘记账号”才删除本机密文。safeStorage 密文与当前系统用户/密钥链绑定，不设计跨机器复制。未签名 macOS 开发包的加密往返只作为本机开发证据，不能替代签名后升级稳定性验证。

来源：https://www.electronjs.org/docs/latest/api/safe-storage

## D009：保留 shadcn-vue + Tailwind CSS 技术路线

- 日期：2026-09-13
- 状态：已接受

原始 `navidrome-vibe-coding-kit/PROMPTS.md` 已明确指定 `shadcn-vue + Tailwind CSS`。P03 核对当前官方文档后锁定 Tailwind CSS 4.3.3 与 `@tailwindcss/vite` 4.3.3，建立 `components.json`、`@` alias、`cn()` 和项目持有的 Button 组件源码。Sonavi UI 包与 `tokens.css` 仍是视觉事实来源，Tailwind theme 映射既有 tokens；不为采用组件工具而重写已完成的连接页。

来源：

- https://www.shadcn-vue.com/docs/installation/vite
- https://www.shadcn-vue.com/docs/components-json
- https://tailwindcss.com/docs/installation/using-vite

## D010：P03 使用不透明媒体 scheme 与流式响应

- 日期：2026-09-13
- 状态：已接受

renderer 不获得上游地址、用户名、salt 或 token，只获得绑定当前 main 会话的随机媒体句柄。`sonavi-media` scheme 在 ready 前注册，并由 default Session 的 `protocol.handle` 处理。main 使用 Electron Session、`redirect: manual` 和 `format=raw` 请求封面/音频，只转发安全响应头及 200/206/416，以保留背压的流返回；不缓冲整首歌曲，不跨 IPC 传 Base64，不通过 `bypassCSP` 放宽安全策略。新连接会轮换会话 ID；退出、忘记账号和真正退出会撤销旧媒体句柄并中止活动请求。

来源：https://www.electronjs.org/docs/latest/api/protocol

## D011：P04 以 queueEntryId 和 generation 隔离播放状态

- 日期：2026-09-14
- 状态：已接受

AudioEngine 使用单一枚举状态而非跨组件布尔组合，并以 generationId 隔离每次媒体来源。切歌会释放旧 HTMLAudioElement 的事件监听；play/pause 命令另有递增序号，迟到的旧 Promise 不能把当前曲目或加载中暂停改为错误。全局仍只有一个引擎和一个活动音频宿主，页面组件不创建 Audio。

队列唯一性以随机 `queueEntryId` 为准，服务端 `trackId` 只标识歌曲，所以重复歌曲可独立删除和重排。队列项携带当前 server/account/session 范围，不跨失效会话恢复媒体句柄。随机顺序在当前队列生命周期内稳定，上一首沿实际播放历史返回。自然 ended 遵循单曲循环；手动下一首忽略单曲循环。P04 当时未持久化队列；P09 的恢复设计见 D017。

## D012：P05 使用公共只读端点和可取消搜索

- 日期：2026-09-14
- 状态：已接受

首页使用 `getAlbumList2(type=newest)`，全部专辑使用可分页的 `getAlbumList2(type=alphabeticalByName)`；艺术家与详情使用 `getArtists` / `getArtist`，搜索使用 `search3`。这些端点同时属于 Subsonic/OpenSubsonic 公共协议，不依赖 Navidrome 私有 Web API。`getArtists` 的完整响应在 renderer 采用窗口化渲染，真实超大资料库仍需验证响应大小边界。

搜索在 renderer 防抖并由 TanStack Query 发出取消信号；renderer 只能通过随机 requestId 和固定 preload 方法取消 main 内对应请求。sessionId、requestId、查询长度和分页均由 main 校验，会话轮换时统一中止旧请求。P05 不实现收藏或歌单写操作。

来源：

- https://opensubsonic.netlify.app/docs/endpoints/getalbumlist2/
- https://opensubsonic.netlify.app/docs/endpoints/getartists/
- https://opensubsonic.netlify.app/docs/endpoints/getartist/
- https://opensubsonic.netlify.app/docs/endpoints/search3/

## D013：P06 写入后重新读取服务器事实

- 日期：2026-09-14
- 状态：已接受

收藏使用公共 `getStarred2` / `star` / `unstar`，歌单使用 `getPlaylists` / `getPlaylist` / `createPlaylist` / `updatePlaylist` / `deletePlaylist`，不调用 Navidrome 私有 Web API。renderer 只通过固定、类型化 preload 方法提交当前会话及受限业务参数；main 校验发送者、会话和参数后才用其持有的凭据调用协议端点。

部分旧协议服务器的写端点（尤其 `createPlaylist`）成功时可以不返回实体，因此客户端不依赖 mutation 响应构造本地对象，也不乐观伪造成功。写入成功后仅失效当前会话相关查询并重新读取服务器事实；权限、会话或服务器失败保留已有数据。歌单添加参数保留顺序和重复歌曲，删除按协议的零基 `songIndexToRemove` 精确定位重复项。

来源：

- https://opensubsonic.netlify.app/docs/endpoints/getstarred2/
- https://opensubsonic.netlify.app/docs/endpoints/star/
- https://opensubsonic.netlify.app/docs/endpoints/unstar/
- https://opensubsonic.netlify.app/docs/endpoints/getplaylists/
- https://opensubsonic.netlify.app/docs/endpoints/getplaylist/
- https://opensubsonic.netlify.app/docs/endpoints/createplaylist/
- https://opensubsonic.netlify.app/docs/endpoints/updateplaylist/
- https://opensubsonic.netlify.app/docs/endpoints/deleteplaylist/

## D014：用户指定图片作为统一品牌源

- 日期：2026-09-14
- 状态：已接受

用户提供的 1254×1254 不透明 PNG 直接作为 Sonavi 当前标志，不做生成式改绘。仓库保留 `build/icon.png` 作为打包品牌源，并保留内容相同的 renderer 资源用于侧栏品牌位和页面图标；两份文件以 SHA-256 校验确认与用户源图一致。

Windows 与 macOS 继续使用同一源图，分别由 electron-builder 的现有平台构建流程转换为所需应用图标格式，不建立平台专属品牌设计。此变更只接入品牌资源，不代表已完成 P10 的安装器、签名、公证或发布验收。

## D015：P07 按能力选择歌词端点，并以真实播放累计时间上报

- 日期：2026-09-14
- 状态：已接受

结构化歌词只在连接阶段探测到 `songLyrics` 扩展时通过 `getLyricsBySongId` 获取，否则使用兼容性更广的 `getLyrics`；端点选择和凭据都留在 main。首轮只实现扩展 v1 的整行时间戳，不请求 v2 `enhanced=true`，以免在当前阶段引入逐词 cue、翻译和发音层的额外产品语义。

`scrobble(submission=false)` 只在队列项实际进入 `playing` 后发送。完成上报不直接信任进度条位置，而累计相邻的真实正向播放进度；seek 跳跃不计时。阈值固定为曲长 50% 与 240 秒中的较小者，同一 `queueEntryId` 最多发送一次 now-playing 和一次 submission，避免 timeupdate、组件重绘及重复曲目 ID 造成重复上报。上报失败不打断播放，P07 不实现离线补发。

来源：

- https://opensubsonic.netlify.app/docs/endpoints/getlyricsbysongid/
- https://opensubsonic.netlify.app/docs/endpoints/getlyrics/
- https://opensubsonic.netlify.app/docs/endpoints/scrobble/

## D016：P08 使用单一 Electron Session、显式播放策略与能力约束转码 seek

- 日期：2026-09-14
- 状态：已接受

API、封面与音频统一使用 `session.defaultSession`，代理配置只有 system、direct、fixed_servers 三种互斥状态。代理切换执行 `setProxy` 后调用 `closeAllConnections`，并撤销现有媒体句柄、停止当前播放；代理应用失败即失败，不静默改为直连。手动代理首版不接受 URL 内嵌凭据，避免代理密码进入 renderer、日志或设置文件。

播放策略分为原始、MP3 兼容转码和自动。码率仅允许 128/192/256/320 kbps。自动策略不是无限格式探测器：已知 Chromium 媒体类型先使用原始流并最多回退一次 MP3，未知类型直接转码。实际策略和原因随 TrackSummary 返回，避免界面把所有格式写成“兼容”。

音乐转码 seek 只在服务器连接探测已返回 `transcodeOffset` 扩展时开放。每次 seek 由 main 生成新的 `stream(timeOffset)` 不透明句柄；AudioEngine 用偏移加片段进度维持完整歌曲时间线，歌词和 scrobble 不读取片段局部时间。未声明能力时禁用，而不是发送猜测参数。

诊断日志采用 main 内存环形结构，只保留阶段、状态、内容类型、分类、耗时和建议，最多 200 条且导出不超过 256 KiB。URL、账号、认证参数、代理地址、资源 ID 和响应正文不记录。TLS 和证书验证保持 Electron 默认安全行为。

来源：

- https://opensubsonic.netlify.app/docs/endpoints/stream/
- https://opensubsonic.netlify.app/docs/extensions/
- https://www.electronjs.org/docs/latest/api/session
- https://www.electronjs.org/docs/latest/api/structures/proxy-config

## D017：P09 隐藏同一播放宿主、Media Session 与账号隔离缓存

- 日期：2026-09-14
- 状态：已接受；取代 P01 的关闭窗口生命周期规则

Windows 与 macOS 默认关闭动作统一为隐藏既有 BrowserWindow，不销毁承载唯一 AudioEngine 的 renderer。用户可将关闭动作改为 `quit`；托盘/菜单栏提供独立“真正退出”，macOS Cmd+Q 和应用退出菜单同样调用 `app.quit()`。最小化保留原生行为。Windows 从托盘、macOS 从菜单栏或 Dock 显示同一窗口，不复制 UI，也不在组件散布平台判断。

媒体键与系统媒体信息只使用 Chromium Media Session，不注册 Electron `globalShortcut` 的媒体键，避免双重触发。应用内部只绑定无修饰键 Space，并排除输入框、文本区、选择框、按钮、链接、contenteditable 和 textbox。睡眠/锁屏只暂停；恢复/解锁清理旧连接和媒体句柄、刷新数据并保持暂停，不绕过用户意图自动续播。

`DesktopStateService` 只在 `userData` 保存主题、音量、关闭动作、窗口状态和暂停队列的纯元数据。队列文件不含 sessionId、密码、认证 URL 或媒体句柄，以 main 从规范服务地址和用户名生成的 SHA-256 账号哈希隔离；恢复必须先有当前有效连接并重新生成媒体句柄。忘记账号会删除队列与该账号封面缓存。

封面缓存位于账号哈希目录，资源 ID 也只作哈希文件名；单项 5 MiB、单账号 128 MiB并按最近访问时间淘汰。只有图片、HTTP 200、无 Range、Content-Length 已知且在上限内才可缓冲。音频不进入缓存并继续流式传输，因此该能力不构成离线下载。

来源：

- https://www.electronjs.org/docs/latest/api/tray
- https://www.electronjs.org/docs/latest/api/browser-window
- https://www.electronjs.org/docs/latest/api/power-monitor
- https://developer.chrome.com/docs/media-and-audio/media-session

## D018：P10 只在原生目标验证包，并把签名状态作为显式证据

- 日期：2026-09-15
- 状态：已接受

Windows x64、macOS x64 和 macOS arm64 继续由同一 electron-builder 配置生成，但每个候选必须在对应系统运行 `verify:package` 与打包应用 Electron 冒烟。验证器记录安装包 SHA-256、单一目标架构、应用标识、版本、核心资源与签名状态；CI 不上传包，跨主机生成文件也不等同于实机安装兼容。

main 的唯一外部运行时依赖 Zod 在 electron-vite 中内联，electron-builder 排除全部 `node_modules`，避免把约 55 MiB 构建期依赖和 source map 带进 ASAR。ASAR 设 16 MiB 发布前上限作为回归门槛。macOS 删除 Electron 模板中 Sonavi 未使用的相机、麦克风、蓝牙与音频采集说明；Developer ID 候选只预置 JIT/可执行内存 entitlements，不为当前能力添加 `disable-library-validation`。

签名、公证凭据只由本机密钥链或受保护 CI secret 提供。无凭据时产物必须标记为 unsigned/ad-hoc 开发测试包；正式候选使用 `SONAVI_REQUIRE_SIGNING=1` 使验证器拒绝非发行签名文件，并另行验证 macOS 公证 ticket。不会要求用户关闭 Gatekeeper、SmartScreen、TLS 或 Electron 安全开关。

来源：

- https://www.electronjs.org/docs/latest/tutorial/code-signing
- https://www.electron.build/v26/docs/mac/
- https://www.electron.build/docs/features/code-signing/code-signing-win/
- https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution

## D019：区分无证书包、linker ad-hoc seal 与正式发行签名

- 日期：2026-09-15
- 状态：已接受

Apple Silicon Electron 主可执行文件即使 electron-builder 明确跳过应用签名，也可能携带 linker 生成的 ad-hoc seal。它没有签名身份、不封装应用资源，不能按完整已签名 bundle 执行资源封印校验，更不能声明为 Developer ID 签名。验证器只对该 seal 校验代码页并记录 `ad-hoc`；ASAR、图标、Info.plist、DMG 与 SHA-256 继续由独立检查覆盖。`SONAVI_REQUIRE_SIGNING=1` 同时拒绝 `unsigned`、`ad-hoc` 与非 Developer ID 身份。

Windows 无证书开发包先从 PE Optional Header 的 Certificate Table 判断是否存在 Authenticode 数据。不存在时直接记录 `unsigned`，不依赖 PowerShell 模块；存在时才在 Windows 目标机调用 `Get-AuthenticodeSignature` 校验证书状态和发布者。目标路径通过子进程环境变量传入，不拼接到 PowerShell 命令文本。

来源：

- https://developer.apple.com/documentation/security/seccodesignatureflags/adhoc
- https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.security/get-authenticodesignature

## D020：暂停队列保存必须可串行等待并在断开前 flush

- 日期：2026-09-15
- 状态：已接受

暂停队列仍只保存非敏感曲目元数据、当前位置和播放模式，不保存 sessionId、凭据或媒体 URL。renderer 的变更保存继续使用短防抖，但由单一串行协调器持有最新快照，避免旧写入覆盖新写入；断开连接前必须取消待触发 timer、提交最新队列并等待受限 IPC 返回。

真正退出由 main 发出固定的 `prepare-to-quit` 业务命令，renderer 完成同一 flush 后通过固定、校验 sender 的 IPC 确认，main 才继续退出；renderer 无响应时使用 5 秒超时兜底，避免应用无法退出。资源释放移到 `will-quit`，不得在可被取消的 `before-quit` 阶段提前销毁媒体和桌面集成状态。

Electron 冒烟不以固定睡眠推断落盘完成。测试在关闭隔离测试进程前读取该测试专属 `userData` 的 `desktop-state.v1.json`，只确认非敏感暂停队列的当前曲目已经持久化；真实音频流请求同样等待 fixture 实际收到 `/stream.view`，而不是用 UI 已进入 playing 代替网络事实。

## D021：候选下载只由标签驱动的完整原生闸门创建

- 日期：2026-09-15
- 状态：已接受

普通 push/PR CI 保持 `contents: read` 且不上传安装包。只有用户明确授权并推送与 `package.json` 完全一致的 `v*-rc.*` 标签时，独立发布工作流才在 Windows x64、macOS Intel x64 与 macOS arm64 原生 runner 重新执行依赖审计、lint、typecheck、测试、源码 Electron 冒烟、目标包构建、包验证和打包应用冒烟。任一目标失败都不会进入发布 job。

发布 job 使用局部 `contents: write` 权限，只从各目标临时 artifact 中提取三个安装包和三份验证 manifest，重新计算统一 `SHA256SUMS.txt`，创建或修复同标签 GitHub Pre-release。未签名 Windows、未签名 Intel macOS 与 ad-hoc Apple Silicon 包的说明固定进入 Release notes；不得标为 Latest 或正式稳定版，也不得引导用户关闭 SmartScreen、Gatekeeper、TLS 或其他安全保护。普通 electron-builder 命令继续使用 `--publish never`，仓库不保存发布凭据。

来源：

- https://docs.github.com/en/actions/concepts/security/github_token
- https://cli.github.com/manual/gh_release_create
- https://github.com/actions/upload-artifact/releases

## D022：媒体句柄使用会话密钥加密的无状态 token

- 日期：2026-09-16
- 状态：已接受；取代固定容量 FIFO 句柄表

renderer 继续只接收 `sonavi-media://media/<opaque-token>`，但 token 不再引用 main 中的全局 2,000 项 Map。main 使用进程内随机 AES-256-GCM 密钥加密媒体类型、会话、资源 ID、流策略和会话 epoch；URL 不暴露资源 ID、服务地址或认证参数。这样大库浏览、封面加载和大队列不会淘汰仍待播放的音频句柄，也不会让内存随每个资源句柄持续增长。

每个会话维护小型 epoch 与签发计数。断开、忘记账号、代理切换或生命周期清理时递增 epoch，使该会话此前签发的全部 token 立即失效；全局清理则轮换进程密钥。解密、认证标签、URL 结构、字段类型、会话存在性任一校验失败都拒绝请求。句柄只在当前进程有效，重启队列仍必须由 main 重新生成。

OpenSubsonic JSON 默认响应上限仍为 1 MiB；只有必须一次返回完整索引的 `getArtists` 使用独立 16 MiB 上限。该调整保持明确的内存边界，不把真实大型资料库问题扩散为所有端点的无限响应读取。

## D023：renderer 错误提醒使用 Sonner（危险确认部分已取代）

- 日期：2026-09-17
- 状态：错误通知部分保留；危险操作确认部分由 D025 取代

应用根节点只挂载一个项目持有的 shadcn-vue Sonner `Toaster`，并加载 `vue-sonner` 官方样式。瞬时错误由统一工具调用 `toast.error`，使用稳定 ID 合并同一错误；会阻断当前页面的查询失败仍保留带重试按钮的状态卡，toast 不作为唯一恢复路径。

最初以无限时长的 Sonner warning toast 承担删除歌单和退出并忘记账号的二次确认；P12-MI-019 复核基础组件职责后，确认流程改由 D025 的 AlertDialog 承担。Sonner 继续只负责非阻断通知。

来源：

- https://www.shadcn-vue.com/docs/components/sonner
- https://vue-sonner.vercel.app/

## D024：数据页使用会话缓存并由用户明确刷新当前视图

- 日期：2026-09-17
- 状态：已接受

首页、专辑、艺术家、搜索、收藏和歌单在应用外壳中保留已访问组件实例；设置页不进入该缓存。对应 TanStack Query 成功数据在当前连接会话内保持新鲜，禁用组件挂载和窗口聚焦自动重取，避免栏目切换造成重复的 OpenSubsonic 请求。搜索输入与结果、歌单当前详情等局部页面状态随实例保留。

每个数据页提供明确刷新按钮，但只调用当前列表、当前分页或当前详情的 `refetch`，不清除其他页面缓存。服务器写操作成功后仍按资源键失效并读取服务器事实；网络设置变化清除查询并轮换页面缓存，恢复/解锁、断开和忘记账号继续使用既有全局清理边界。该策略降低无意义请求，但不将服务端数据持久化到磁盘，也不跨连接会话共享。

## D025：基础交互组件优先使用项目持有的 shadcn-vue 源码

- 日期：2026-09-18
- 状态：已接受；取代 D023 中由 Sonner 承担危险确认的部分

renderer 的通用输入、复选、标签、选择、滑块和危险确认分别使用项目持有的 shadcn-vue Input、Checkbox、Label、Select、Slider 与 AlertDialog 源码。组件通过官方 CLI 引入，再按 Sonavi tokens、`@lucide/vue`、中文界面和 `exactOptionalPropertyTypes` 规则适配；依赖继续精确锁定，不因 CLI 自动改写而放宽版本范围。Sonner 只用于错误等非阻断通知，危险操作必须使用具有模态焦点管理和明确确认/取消语义的 AlertDialog。

业务导航、专辑/艺术家/歌单实体卡片、队列曲目和虚拟列表行仍可保留语义化原生按钮，因为这些是业务组合而不是通用控件重复实现。Slider 向 AudioEngine 提交前统一归一化浮点步进值，避免转码 `timeOffset` 因二进制小数尾差变成不稳定参数。该决定只统一 renderer 交互层，不改变 main IPC、安全边界或服务器写入条件。

## D026：封面上游有界并发与列表查询可归因诊断

- 日期：2026-09-18
- 状态：已接受

renderer 的列表图片使用浏览器原生懒加载，只在可视区域附近解析受限 `sonavi-media` URL；main 媒体协议再对所有缓存未命中的封面上游读取设置全局 6 并发上限。并发槽位覆盖完整响应读取，在成功、错误、消费者取消、会话撤销和服务释放时幂等归还。音频流不进入该队列，缓存命中也不占用上游槽位。

`getAlbumList2` 每个查询运行最多自动重试一次；未知写操作（特别是 scrobble）继续不自动重试，避免服务端已经执行但响应丢失时重复计数。手动重试由用户明确触发并重置尝试序号。

网络诊断导出最初升级为 schema v2，后由 D027 的缓冲事件扩展为 v3。列表请求只允许记录由 main 构造并再次过滤的 `listType`、页码、页大小和尝试序号；不得接受或写入 URL、账号、资源 ID、查询文本、凭据、token、Cookie、Authorization 或响应正文。该上下文用于区分 `newest` 与 `alphabeticalByName` 及自动重试，不扩大 renderer 权限。

## D027：播放缓冲只通过严格、无身份字段的诊断通道记录

- 日期：2026-09-18
- 状态：已接受

HTMLAudioElement 的 `waiting` 与 `stalled` 仍由 AudioEngine 统一转换为 `buffering`。独立 renderer 控制器对状态边沿去重：首次进入记录 `buffer-start`，离开缓冲、切换队列项或作用域销毁时记录 `buffer-end` 与单调时钟持续时间。诊断导出 schema 升级为 v3，并增加 `playback-buffer` 阶段；缓冲事件不伪装成音频 HTTP 请求，也不改变播放状态。

renderer→main 只允许严格的 `{ event, durationMs }`，事件限于 `buffer-start` / `buffer-end`，开始持续时间固定为 0，结束持续时间限制在一小时内。schema 拒绝所有未知字段，因此 queueEntryId、trackId、sessionId、URL、账号、凭据和任意文本不能进入该通道。上报失败被吞并为非阻断诊断缺失，不得影响 AudioEngine。

Logo 外链采用同一最小权限原则：preload 只暴露无参数 `openProjectHomepage()`；main 内固定目标为 `https://github.com/zhiyxn/Sonavi` 并调用系统 `shell.openExternal`。不得让 renderer 传入 URL，也不放宽现有新窗口与导航拒绝策略。

## D028：大型艺术家索引与音频断流使用有界、可诊断的恢复策略

- 日期：2026-09-19
- 状态：已接受

真实 macOS schema v3 诊断显示，其他 API、封面和 scrobble 正常时，`getArtists` 仍可连续触发八次固定 12 秒超时；同一日志还记录了一次持续 102 秒后以 `net::ERR_HTTP2_PROTOCOL_ERROR` 中断的 MP3 转码流，以及导出时尚未结束的缓冲区间。该证据不支持全局放宽 API 超时或关闭 TLS/HTTP2。

`getArtists` 单独使用一次 45 秒有界请求，renderer 禁止该查询的 TanStack 自动重试，只保留用户明确刷新。其他 API 继续使用 12 秒超时，艺术家响应仍受 16 MiB 上限保护。这样不会以四个连续全量索引请求加重慢服务器负载。

AudioEngine 对连续 `buffering` 设置 30 秒看门狗；超时后释放旧 HTMLAudioElement 与上游请求并进入带原因的错误态。player 只对 `stream` 或 `buffer-timeout`、且能保持时间线的 `native` / `transcode-offset` 队列项自动恢复一次；播放启动失败不自动重试，无法安全保持位置的转码流也不擅自从头播放。第二次失败保留显式“重试播放”，避免无限循环。

API 诊断升级为 schema v4。若请求已收到响应头但正文读取超时，记录 HTTP 状态、内容类型、响应头耗时和已读取字节数；这些字段只包含受限枚举或数字，不记录 URL、响应正文、资源 ID、账号、凭据、Cookie、Authorization 或 token。

## D029：歌曲格式标签复用受校验 MIME，并区分源格式与播放输出

- 日期：2026-09-19
- 状态：已接受

歌曲格式展示不增加新的服务端端点、IPC 参数或媒体探测请求。播放器只使用现有 `TrackSummary.contentType`：该字段来自公共 OpenSubsonic 响应，经过 main 解析、共享返回 schema 和 renderer 校验后才进入组件。renderer 去除 MIME 参数并只映射已知音频 MIME；未知、缺失或非音频值显示“未知格式”，不直接回显任意 MIME 子串，也不从不透明媒体句柄、URL、文件路径或响应正文推断。

源歌曲格式与实际传输输出是两个概念。原始流显示“FLAC · 原始音频”一类标签；兼容转码固定显示“FLAC → MP3 · 兼容转码”一类标签。该标签只负责解释现有播放计划，不改变 `NetworkPolicyService`、AudioEngine、seek、回退或诊断行为。窄窗口下视觉文本单行截断，完整受控标签和既有策略原因保留在原生 title 中。

## D030：设置页重启复用安全退出准备，不暴露通用进程控制

- 日期：2026-09-19
- 状态：已接受

renderer 只获得无参数 `restartApplication()`，不能指定可执行文件、命令行参数、工作目录、环境变量、延迟或目标进程。main IPC 先执行既有可信 BrowserWindow/main frame/origin 校验，再由 `DesktopIntegrationController` 幂等安排一次 Electron `app.relaunch()` 并调用 `app.quit()`。

重启不建立第二套清理逻辑。`app.quit()` 继续触发现有 `before-quit`：renderer 刷新暂停队列并回执，main 最长等待 5 秒后结束旧进程；媒体协议、媒体句柄和桌面集成仍在 `will-quit` 释放。这样 renderer 正常时保留最新暂停队列，renderer 异常时也不会无限等待。此入口依赖设置页和 main 尚能响应，不是操作系统级 watchdog；main 完全卡死时仍需由用户通过系统强制退出。

## D031：搜索结果使用显式分页并优先暴露歌曲区

- 日期：2026-09-20
- 状态：已被 D033 的纵向独立分页替代

搜索不再通过 IntersectionObserver 累积历史页。`search3` 继续让艺术家、专辑和歌曲共享同一受限 offset/size，每页最多 25 条同类结果；renderer 使用项目持有的 shadcn-vue Pagination，查询 key 加入当前页，翻页只替换当前页数据。公共响应没有总数，因此分页器与专辑列表一样只展示已确认页和下一可用页，不猜测总页数。

桌面宽度下歌曲区与艺术家/专辑发现区从同一垂直起点并排，窄屏时歌曲区优先显示，避免大量专辑把歌曲推到长页面底部。所有专辑列表直接展示既有、受校验的 `AlbumSummary.songCount`；不为数量另发请求，也不新增 IPC、权限或私有 Navidrome API。

## D032：慢服务器下限制读取重试并让封面压力可取消、可归因

- 日期：2026-09-20
- 状态：已接受

真实 schema v4 日志显示 `search3` 与 `getStarred2` 在已经收到 HTTP 200 响应头后正文读取超时；TanStack Query 默认三次重试把单次操作放大为四个连续 12 秒请求。搜索与收藏读取因此明确关闭自动重试，只保留界面中的用户刷新/重试。专辑列表既有的一次自动重试不变，写操作仍不自动重试。

列表封面以 IntersectionObserver 在视口外 240px 范围内才挂载图片，页面停用或组件卸载时移除图片节点；同一会话与资源复用相同加密封面 URL，复用索引每会话最多 10,000 项并随会话撤销清空。音频句柄、流式传输、六并发上游限制和安全校验均不改变。

诊断升级为 schema v5：封面记录纯数字 `queueMs` 与 `upstreamMs`，区分进入调度队列后的等待和取得槽位后的上游耗时。API 已收到响应头后正文超时时使用专门错误类型，只改善用户提示和诊断建议；不记录 URL、查询词、资源 ID、响应正文、账号或凭据。

## D033：搜索纵向排列并让专辑、歌曲独立分页

- 日期：2026-09-20
- 状态：已接受

搜索结果按艺术家、专辑、歌曲上下排列，不再用桌面双栏改变阅读顺序。专辑与歌曲分别保存页码、渲染分页器并报告 `hasMore`；共享请求 schema 使用独立的 `albumOffset` / `trackOffset`，main 映射到公共 `search3` 的 `albumOffset` / `songOffset`，艺术家始终取 offset 0 的首批结果。

两个分页仍合并为一次 `search3` 请求，避免慢服务器首屏请求翻倍。切换任一页只改变对应偏移量，另一页码保持不变；查询 key 同时包含两个页码，过期组合继续通过已有 requestId/AbortSignal 取消。没有新增 IPC 通道、私有 Navidrome API、服务器写入或权限。

## D034：托盘重启复用 main 的幂等安全退出流程

- 日期：2026-09-20
- 状态：已接受

Windows 托盘与 macOS 菜单栏在共享菜单模板中增加“重启 Sonavi”。该入口不通过 renderer 或 preload，也不新增任何 IPC；点击后只调用 `DesktopIntegrationController.requestRestart()`。

控制器继续以 `restartRequested` 防止重复安排，调用固定的 `app.relaunch()` 后进入既有 `app.quit()` / `before-quit` 路径。因此暂停队列刷新、5 秒超时、媒体句柄释放和新进程恢复与设置页重启保持同一套逻辑。托盘菜单不接受命令、路径、参数或环境变量，不扩大进程控制权限。

## D035：main 初始化前持有单实例锁，重复启动只唤醒原宿主

- 日期：2026-09-21
- 状态：已接受

Sonavi 在注册自定义协议、IPC、网络服务和 BrowserWindow 前调用 Electron `app.requestSingleInstanceLock()`。未取得锁的后续进程立即调用 `app.quit()`，不会创建第二个 renderer、AudioEngine、托盘或服务集合；锁持有者监听 `second-instance` 并只恢复、显示、聚焦既有主窗口。

单实例协调封装在 `src/main/platform/single-instance.ts`，但行为在 Windows 与 macOS 间共享，不复制平台实现。初始化阶段的多次重复启动合并为一次待处理窗口唤醒；主实例退出时移除监听器，Electron 随进程结束释放锁。该边界不接受第二实例参数、不引入深链或任意命令执行能力，也不改变安全重启的 `app.relaunch()` / 安全退出流程。

来源：

- https://www.electronjs.org/docs/latest/api/app#apprequestsingleinstancelockadditionaldata

## D036：多服务器只暴露非敏感 profile 摘要，切换成功后再轮换会话

- 日期：2026-09-21
- 状态：已接受

凭据存储升级为 `credentials.v2.json`，最多保存 20 个 profile。每个密码分别由 Electron `safeStorage` 加密；renderer 只获得随机 UUID、服务器地址、用户名和默认标记，不获得密码、密文、认证参数或任意文件能力。旧 `credentials.v1.json` 只有在 v2 原子写入成功后才删除，任何失败都不回退明文。

按已保存 profile 切换时，main 先用目标密文完成真实连接探测；失败则保留原会话和播放宿主，成功才更新默认 profile，并撤销旧会话的搜索、媒体请求和句柄。当前 profile 不允许从管理页直接删除；“退出并忘记账号”仍是删除当前 profile 的显式二次确认入口。这样多服务器管理复用同一个协议客户端、renderer 与 AudioEngine，不引入平台分叉或第二播放窗口。

## D037：音乐库浏览与页内搜索统一使用分类型的 `search3` 窗口

- 日期：2026-09-25
- 状态：已接受；取代 D024、D028、D031、D033 中关于首页、独立搜索页和完整艺术家索引的当前 UI 部分

公共 `getArtists` 返回完整索引，没有 offset/count；公共 `search3` 则为艺术家、专辑、歌曲分别提供独立的 offset/count，OpenSubsonic 还明确要求空查询返回全部数据。因此音乐页和艺术家页分别以空查询、仅开启当前类别 count 的 `search3` 窗口实现服务端浏览和分页，非空查询继续复用同一窗口完成页内搜索。艺术家详情仍使用 `getArtist`。专辑页为空查询时保留语义更明确的 `getAlbumList2(alphabeticalByName)`，非空时只请求 `search3` 的专辑窗口。

共享请求和 Zod schema 必须同时携带三类独立 offset/count；未参与页面的类别 count 为 0，至少一类 count 大于 0。返回值分别计算三类下一偏移与 `hasMore`，不根据不存在的总数猜测页数。旧 `getArtists` 能力可保留给兼容代码，但当前 UI 不再用它加载完整索引，也不再依赖其 16 MiB/45 秒特殊边界。

首页和独立搜索页从导航与状态模型中删除，连接后的默认栏目固定为专辑；音乐、专辑、艺术家各自保存输入、已提交查询和页码。现有 AbortSignal/requestId 取消、会话校验、纯文本元数据、不透明媒体句柄、收藏失效和来源详情链全部保留。该决定不新增 IPC 通道、服务端写入或 Navidrome 私有 API；不同服务器对空查询的实际兼容性仍需真实服务验证。

## D038：分页后的艺术家列表使用工作区自然滚动，搜索条统一吸顶

- 日期：2026-09-25
- 状态：已接受；取代 D005/D024 中当前艺术家 UI 仍需内部窗口化滚动的部分

艺术家列表已经由 D037 限制为每页最多 50 项，不再需要为一次性完整索引设计 480px 固定视口和 overscan。当前页完整渲染到普通文档流，`.workspace` 成为唯一纵向滚动容器；应用外壳既有的栏目/详情滚动键负责切换后的恢复。历史 10,000 项窗口化测试只代表旧完整索引方案的证据，不再描述当前 UI。

音乐、专辑和艺术家列表页共用一个吸顶搜索表单样式：`position: sticky`、`top: 12px`、`z-index: 20`，并在结果前保留 32px 下间距。页面标题随工作区滚动离开，搜索操作持续可达；艺术家分页后将搜索表单滚回可见区域。该调整只改变 renderer 布局和滚动状态，不改变查询、IPC、安全、播放或收藏边界。

## D039：界面语言作为受限桌面偏好，并与 Electron locale 裁剪保持一致

- 日期：2026-09-26
- 状态：已接受

Sonavi 只提供简体中文 `zh-CN` 与英文 `en-US`。语言进入 main 管理的 `DesktopPreferences`，与关闭动作、主题和音量一起原子持久化；旧版 `desktop-state.v1.json` 缺少语言时保留原有窗口、队列和其他偏好，并迁移为中文默认值。renderer 使用共享的轻量词典和响应式语言状态，不引入第二套页面、第三方国际化运行时或组件中的平台判断。服务端返回的用户数据不作为翻译键。

Windows/macOS 原生应用菜单、托盘/菜单栏和 main 原生保存对话框读取同一偏好；保存语言后 main 重建菜单，renderer 同步更新 `<html lang>` 与可见/可访问文案。preload API 仍只传递严格 schema 的完整桌面偏好，没有新增文件、进程、URL 或原始 IPC 能力。

构建只保留这两种 Electron locale，但使用各平台实际目录名：Windows 为 `zh-CN` / `en-US`，macOS 为 `zh_CN` / `en-US`。不能为了体积继续删除 Chromium、FFmpeg、GPU 回退或许可文件。locale 裁剪降低的是运行时资源和后续压缩包输入体积；DMG/NSIS 的真实下载收益必须在三个原生目标分别测量，不能由单个 macOS 解包样本外推。

## D040：仅查询公开 Release 的受限更新检查

- 日期：2026-10-07
- 状态：已接受

当前候选版以 GitHub Pre-release 发布，因此 `/releases/latest` 会漏掉候选版本。版本检查读取固定仓库的公开 Releases 列表，并在 main 内比较项目支持的 `major.minor.patch` 和 `-rc.N` 标签。正式版不提示候选版；候选版可提示更高候选版或正式版。草稿、标签不符和发布类型不一致的记录被忽略。

网络请求使用应用默认 Electron Session，继承既有代理与 TLS 策略，固定 HTTPS 端点，禁用凭据与自动重定向，并限制 10 秒和 1 MiB。preload 仅返回 `{status, version?, downloadAvailable?}`，打开页面只允许固定发布列表 URL；不向 renderer 暴露下载 URL、任意 URL 或系统安装能力。启动检查开关存在非敏感桌面偏好中，旧状态补默认启用值并保留现有数据。当前未签名/未公证候选包不引入自动下载、安装或静默重启；用户主动下载入口见 D041。

## D041：只对已发布的当前目标安装包提供直接下载

- 日期：2026-10-07
- 状态：已接受；D042/D043 曾取代下载方式，当前由 D044 恢复

用户可以在发现新版本后直接下载当前平台安装包。main 只接受公开 Release 中与 `Sonavi-${version}-${os}-${arch}.${ext}` 完全匹配且状态为 `uploaded` 的附件；支持 Windows x64、macOS Intel x64 和 macOS Apple Silicon arm64。下载地址由固定仓库、经版本规则验证的标签和确定的附件名在 main 中构造，不使用远端 `browser_download_url`，也不接受 renderer 提供的 URL、路径、版本或文件名。没有匹配附件时只显示发布页入口。

点击下载由 main 调用系统默认浏览器打开该附件的 GitHub 下载地址。此能力不会在应用中执行、安装或静默替换安装包；未签名候选版仍需用户按照操作系统提示完成安装。D044 恢复该下载方式。

## D042：用户主动下载时在应用内展示进度

- 日期：2026-10-07
- 状态：历史决定；已由 D044 取代

系统浏览器的下载进度无法反馈给 Sonavi 设置页。用户点击下载后，main 弹出系统保存对话框，通过默认 Electron Session 流式读取 D041 固定的附件地址；只接受 HTTPS GitHub 或 GitHub 附件域的成功响应，单文件最多 4 GiB。数据先写到所选目录的随机 `.part` 文件，完整读取后改为目标文件名；失败时清理临时文件。preload 只传校验过的字节进度和完成/取消结果，不暴露下载 URL、写文件或安装能力。此能力不会在应用中执行、安装或静默替换安装包；未签名候选版仍由用户手动安装。

## D043：已签名包自动下载、安装、重启与定向缓存清理

- 日期：2026-10-07
- 状态：历史决定；已由 D044 取代

用户明确要求免选保存位置，并在检查出更新后自动下载安装、重启。main 继续用固定 GitHub Releases 列表选择候选/正式版本，只在当前架构安装包、更新载荷（macOS ZIP / Windows NSIS EXE）和更新清单全部上传时构造固定版本的下载目录。`electron-updater` 读取该目录的 `latest.yml` / `latest-mac.yml` 并执行大小、SHA-512 与平台安装校验；preload 只暴露严格校验的状态和字节进度。用户无法从 renderer 指定路径、URL 或执行命令。

自动安装仅对当前包已具正式发行签名开放：macOS 要求 Developer ID 和严格 bundle 验证，Windows 要求有效 Authenticode 及更新配置的 `publisherName`，使下载的 NSIS 文件再次校验发布者。未签名/公证状态未知的现有 rc.7 不能充当自动更新已可用的证据；本地开发包只回退到固定发布页。发布 workflow 今后要求三目标签名通过，macOS 额外生成双架构 ZIP，并在上传前验证元数据中的载荷大小和 SHA-512。签名、公证和跨版本实机安装仍需在具备正式凭据的候选上验证。

更新器下载完成后，桌面生命周期先发送 `prepare-to-quit`，等待播放队列保存确认或 5 秒超时，再调用 `quitAndInstall`。更新器使用其系统缓存，应用不弹保存对话框；下载文件的绝对路径和目标版本写入 userData 的受限标记。新版本首次启动只删除位于 `sonavi-updater/pending` 且匹配本次目标版本的更新载荷与更新信息；macOS 另删更新器为差分更新保留的同目录 `update.zip` 副本。Windows 文件被安装器占用时保留标记并在下次启动重试，不删除用户数据或其他缓存。界面构建依赖移到 devDependencies，包内只带更新器运行时依赖，ASAR 仍受既有 16 MiB 上限约束。

## D044：RC 自动检测，安装包交由系统浏览器下载

- 日期：2026-10-09
- 状态：已接受；取代 D042/D043 的下载、安装和重启方案

用户最终选择由系统浏览器下载、自行安装，不在应用内选择保存位置、显示下载进度或执行安装重启。启动时自动检查开关默认启用；当前版本为 RC 时，公开 Releases 列表中的更高 RC 或正式版都可被发现，正式版只发现更高正式版。版本检测不要求当前包有签名，也不要求新版包含 ZIP、更新清单或签名；只有点击对应系统安装包时，main 才要求该 Release 存在名称精确匹配且状态为 `uploaded` 的 EXE/DMG。

main 从固定仓库、校验过的标签和当前平台文件名构造 HTTPS 下载地址，再调用系统浏览器。renderer 无法提供 URL、路径或文件名；发布页同样使用固定地址。缺少对应附件时仍提示版本并提供发布页入口。当前未签名 `v0.1.0-rc.7` 可以检测更高 RC；浏览器下载、操作系统安装提示及跨版本实机结果须分别验证。D043 的 `electron-updater`、自动安装、更新缓存清理和额外发布资产要求均不再适用。

## D045：并行测试前串行安装锁定的 Electron 运行时

- 日期：2026-10-09
- 状态：已接受

rc.8 本地从锁文件重新执行 `npm ci` 后，Electron 44.3.0 尚未安装运行时。两个 Vitest worker 首次加载 Electron 时分别触发 `index.js` 中的同步安装，向同一目录并发解压，导致文件已存在和两个测试套件加载失败。普通 CI 与候选发布 workflow 在 `npm ci` 后、测试前显式执行 `node node_modules/electron/install.js`，串行准备当前主机的平台与架构；不关闭并行测试、不删除断言，也不改变 Electron 版本或应用安全设置。

该命令使用锁定 Electron 的既有安装器和校验值，是 Windows/macOS 共用的 Node.js 入口。本地发布准备同样先执行该命令，再运行测试和冒烟；三目标最终证据以对应原生 runner 结果为准。

## D046：独立分支重构为 Tauri v2 + Rust 原生音频引擎（复用 Vue 3 前端）

- 日期：2026-12-27
- 状态：已接受（位于独立分支 `refactor/tauri-rust`，保留 `main` 分支 Electron `0.1.0-rc.8` 可回退）

为显著降低 Sonavi 在前台与后台播放时的常驻内存及安装包体积，本分支采用 Tauri v2（Rust 后端）重构桌面宿主，同时复用现有约 8,350 行 Vue 3 + TypeScript + Tailwind CSS + shadcn-vue + Pinia + TanStack Vue Query 前端界面，并继续同等支持 Windows 11 x64、macOS 13+ Intel x64 与 macOS 13+ Apple Silicon arm64。

核心架构决定：
1. **唯一原生音频引擎下沉至 Rust**：在 `src-tauri/src/audio/` 实现基于有界分块流式 HTTP Reader + `symphonia` 解码 + `cpal` 输出的原生 AudioEngine、播放队列状态机、自动回退转码、`transcodeOffset` seek、30 秒缓冲看门狗与后台 Scrobble 上报，避免整首歌曲读入内存，并彻底消除 macOS WKWebView 与 Windows WebView2 的音频编解码及 Range 流差异。
2. **关窗销毁 WebView 后台极低内存模式**：默认关闭动作改为真正销毁主 `WebviewWindow` 释放系统 WebView 进程，仅保留常驻 Rust 进程维持播放、托盘/菜单栏、系统媒体键（Windows SMTC / macOS NowPlaying）与 Scrobble 上报；重新打开窗口时前端从 Rust 瞬时水合会话与播放状态。
3. **凭据与安全边界不降级**：凭据改由系统原生密钥库（macOS Keychain / Windows Credential Manager）保存，不回退明文、不迁移 Electron `safeStorage` 私有密文（新架构首次启动重新登录）；封面通过 `sonavi-media` 自定义协议与 AES-256-GCM 不透明句柄提供，配合账号隔离 128 MiB LRU 缓存与全局 6 并发上限；保留严格 CSP、TLS 证书校验、统一代理策略与脱敏诊断边界。

## D047：音乐页按 500 首分块拉取与预取 `search3`，不做全量曲库同步

- 日期：2026-12-27
- 状态：已接受

部分支持内存快照的标准 Subsonic/OpenSubsonic 服务器允许使用空查询 `/rest/search3.view?query=&songCount=500&songOffset=...&artistCount=0&albumCount=0&f=json` 高速分页拉取歌曲。Sonavi 保持在线流式分页定位，不引入 30 万级全量曲库同步或本地曲库落盘，避免数十 MiB 额外常驻内存与启动同步等待，而是做以下标准协议适配：

1. **严格按实际返回数量累加偏移量**：Electron（`src/main/services/library-service.ts`）与 Tauri Rust（`src-tauri/src/library.rs`）的 `search3` 结果均改为以 `offset + actualReturnedLength` 计算 `artistNextOffset`、`albumNextOffset`、`trackNextOffset`，确保服务端实际返回条数小于请求值时不漏歌、不错位。
2. **有界放宽单页请求量与响应阈值**：共享 `SearchRequestSchema` 与 Rust 校验将 `artistCount`/`albumCount`/`trackCount` 上限从 50 放宽至 500；仅当 `search3` 单次请求总数超过 50 时启用 8 MiB 响应体上限与 25 秒超时，其余小页及接口继续保持 1 MiB / 12 秒边界。Rust HTTP 客户端启用 `pool_max_idle_per_host(16)` 复用热连接。
3. **音乐页分块切片与临近块尾预取**：`MusicPanel.vue` 空查询浏览使用 `useInfiniteQuery` 按 `songCount=500` 拉取块、界面仍按每页 30 首切片展示；块内翻页零额外网络请求，接近块尾（剩余 ≤ 2 页）时按 `trackNextOffset` 静默预取下一块直至服务端返回空列表，并对忽略 `songOffset` 重复返回相同曲目 ID 的异常服务器做去重终止保护。关键词搜索保持显式提交与 30 首分页。不硬编码任何特定服务器地址。

## D048：彻底移除 Electron 宿主、依赖与旧流水线，切换为纯 Tauri v2 + Rust 工程

- 日期：2026-12-27
- 状态：已接受（按用户确认执行并替换本地 `main` 分支）

随着 Tauri v2 + Rust 原生音频引擎（D046）、`search3` 快速分页优化（D047）及 EchoBox 风格全站 UI 重做落地，仓库不再维护两套并行的桌面宿主：

1. 删除 `src/main/`、`src/preload/`、`scripts/`（Electron 打包校验脚本）、`tests/e2e/electron-smoke.mjs`、仅测试 Electron 主进程的 18 个旧单元测试、`electron.vite.config.ts`、`electron-builder.yml`、`tsconfig.node.json`、`build/entitlements.mac*.plist` 及旧 `.github/workflows/release.yml`。
2. `package.json` 移除 `electron`、`electron-builder`、`electron-vite`、`playwright-core` 依赖，统一收口为纯 Tauri v2 + Vite + Vue 3 脚本；`.github/workflows/ci.yml` 切换为三目标 Tauri 跨平台验证流水线（Windows x64、macOS Intel x64、macOS arm64）并监听 `main` 分支。
3. 历史 Electron `v0.1.0-rc.8` 版本仍完整保存在 Git 标签与远端历史中，无需在工作区继续保留双套后端。

## D049：面向 Tauri v2 + Rust 原生音频引擎的脱敏诊断体系（Schema v6）

- 日期：2026-12-27
- 状态：已接受；取代 D035/P19 的 Electron Schema v5 诊断结构

基于用户真实 macOS 导出日志复盘，旧版 Schema v5 沿用 Electron/HTMLAudioElement 视角，存在 32 MiB 响应字节截断大体积 FLAC、音频流缺少 `responseHeadersMs`（TTFB）、Rust `symphonia` 解码与 `cpal` 音频设备状态完全不可见、`search3` 500 首大页与普通搜索无法区分、封面磁盘缓存命中/未命中与 5 MiB 超限缺失统计，以及 Tauri 关窗销毁/重建 WebView 与休眠唤醒生命周期不可见等盲区。

新架构下诊断体系升级为 **Schema v6**：
1. **顶层元信息与聚合摘要**：导出 JSON 新增 `runtime`（`host: "tauri-v2-rust"`、`platform`、`arch`、`appVersion`）与 `summary`（总条目/错误条目、封面缓存命中/未命中次数、音频流打开/回退转码/自动恢复/设备重建次数、WebView 销毁/重建次数、API 与封面上游耗时 P50/P95）。
2. **新增三类原生阶段与错误分类**：阶段扩展为 8 类，新增 `audio-decode`（`symphonia` 探测、解码就绪、回退转码、自动恢复、缓冲看门狗超时）、`audio-output`（`cpal` 音频设备初始化失败与热插拔重建）和 `desktop-lifecycle`（`window-closed-background`、`window-recreated`、`system-suspend`、`system-resume`、`proxy-reset`）；错误分类新增 `decode` 与 `audio-device`。
3. **补齐关键性能指标与 1 GiB 字节上限**：`responseBytes` 上限由 32 MiB 放宽至 1 GiB（完整记录 24-bit/192kHz Hi-Res FLAC）；`BoundedRangeStream` 与 `CoverProtocolService` 均记录精确 `responseHeadersMs`（TTFB）与封面 5 MiB 超限诊断。
4. **白名单 `requestContext` 与零敏感信息红线不变**：仅放行三种严格正则/解析白名单格式：`getAlbumList2`（`listType/page/size`）、`search3`（`kind/offset/count/hasQuery`，绝不记录查询关键词）与 `audio-decode`/`audio-output`（`src=<rate>Hz/<ch>ch,out=<rate>Hz/<ch>ch,seekable=<bool>`，绝不记录音频设备名称或歌曲信息）。仍保持 200 条与 256 KiB 导出上限，禁止记录 URL、主机名、账号、凭据、token、salt、Cookie、资源 ID、本地路径、音频设备名或响应正文。

## D050：移除系统钥匙串依赖，改用 Rust 本地 AES-256-GCM 加密凭据库

- 日期：2026-12-27
- 状态：已接受（按用户明确授权变更；取代 D046 第 3 条与 `AGENTS.md` 中关于系统原生密钥库的旧要求）

在未正式签名的 macOS 开发构建与 RC 候选包中，每次重新编译都会改变 ad-hoc 签名，导致 macOS Keychain 反复弹出系统密码授权框，严重干扰日常打开与自动登录体验。经用户明确选择方案，全平台移除 `keyring` 依赖（不再调用 macOS Keychain / Windows Credential Manager），改由 Rust 后端 `LocalEncryptedSecretBackend` 管理凭据：

1. **本地加密落盘与文件权限**：在 `appDataDir` 生成随机 256 位主密钥（`credentials.key`）并以 `AES-256-GCM`（每条随机 96 位 Nonce + `profile_id` 作为 AAD 认证绑定）加密保存凭据至 `credentials.vault.v1.json`，索引文件 `credentials.v3.json` 仍不含任何密码；所有文件均通过临时文件 + `0o600` 权限（Unix）+ 原子重命名写入。
2. **保留功能与安全红线**：保留下次启动自动登录（`connection_restore`）与最多 20 个已保存服务器切换/删除；继续严禁明文落盘，严禁凭据进入 renderer store、`localStorage`、日志或认证 URL，密文损坏或鉴权失败时不回退明文。
3. **安全边界说明**：该方案以操作系统当前用户目录隔离与文件级加密取代系统钥匙串硬件隔离，不提供系统锁屏级钥匙串拦截，已在前端文案、`README.md` 与 `AGENTS.md` 中如实表述为“本地加密”。旧版保存在 macOS Keychain / Windows Credential Manager 中的凭据不会自动迁移，更新后需重新登录一次以写入本地加密库。

## D051：原生播放状态与系统锁屏监听（2026-12-27）

- Rust 负责下一首可用性、当前流策略、队列持久化和任务代号。会话失效仅释放内存队列，主动清空同步删除当前账号的暂停队列。队列只保存已在后端解析并核对会话的封面资源 ID，重新连接时再生成句柄。
- 凭据库仅在目标文件不存在时初始化。读取失败须保留原数据，密文删除失败须保留索引供重试。播放器错误文案不得包含请求 URL。
- 锁屏与睡眠通知独立于 WebView。macOS 13+ x64/arm64 采用 Xcode 命令行工具与系统 Foundation/AppKit，使用锁文件已有的 objc2-foundation、objc2-app-kit 和 block2。Windows 11 x64 使用 MSVC 和 Windows SDK 的 Wtsapi32、User32、Kernel32，由 windows-sys 绑定。仅在对应目标编译，原生事件交付须分别实机验证。

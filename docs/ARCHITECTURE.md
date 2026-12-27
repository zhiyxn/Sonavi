# Sonavi 架构

更新日期：2026-12-27

## 单工程与共享边界

当前基线为 v0.2.0-rc.1。Windows 11 x64、macOS 13+ Intel x64 和 Apple Silicon arm64 共用一套 Tauri v2 工程、Vue 3 界面与 Rust 业务代码。历史版本技术决策保留在 DECISIONS.md。

```text
Vue 3 / TypeScript / Pinia / TanStack Vue Query
  ↓ 业务命令                     ↑ 播放快照、桌面事件
src/renderer/src/bridge/tauri-bridge.ts
  ↓                             ↑
src-tauri/src/lib.rs  ·  AppState
  ├─ connection / credentials / opensubsonic / library
  ├─ network / cover / media_handles / diagnostics / update_check
  ├─ audio/engine → audio/stream → audio/decoder → cpal
  └─ desktop_state / platform（窗口、托盘、媒体键、锁屏）
```

## 当前目录职责

- `src/renderer/src/` 负责交互、页面状态、查询与应用样式。Pinia 接收原生播放快照，组件只发出业务操作。浏览器测试使用的音频适配器不在 Tauri 环境启动。
- `src/shared/` 定义 TypeScript 数据契约与 Zod 校验。受限 bridge 映射到 `lib.rs` 注册的命令，由 Rust 解析参数、校验会话并执行操作。
- `src-tauri/src/` 保存连接、音乐库、网络策略、缓存、设置与原生播放器状态。`platform/` 集中平台差异。
- `tests/unit/` 为 Vitest 测试。Rust 单测位于所属模块，`src-tauri/tests/` 用本地 HTTP 服务验证协议与原生逻辑。

## 安全模型

Tauri 配置禁用全局注入，CSP 从 `default-src 'none'` 开始，仅开放必要来源。renderer 不读取文件系统、任意 URL、密码库或系统命令。封面请求使用 `sonavi-media` 不透明句柄，Windows 使用对应 localhost 映射。句柄由会话和撤销代号约束。

Rust 使用 `app_data_dir()` 管理最多 20 个账号。索引与 AES-256-GCM 密文分开，Unix 临时文件在创建时限制到 0600。读取错误、格式错误、未知版本或非空库丢失密钥均阻止写入。删除密文失败则保留索引并向界面报错。加密不能防护已经具备同一用户目录读取权限的进程。

网络客户端默认验证 TLS，拒绝自动重定向，明文 HTTP 需用户确认。认证信息仅由后端用于上游请求。网络错误进入播放器之前移除请求 URL，界面收到固定错误文案。诊断导出另做脱敏。

## P04 播放核心

`NativeAudioEngine` 持有队列、播放任务代号、状态和进度。每个队列项有独立的 `queueEntryId`。随机播放固定当前首曲，只打乱剩余项，上一首沿历史返回。快照中的 `canGoNext` 由引擎计算，托盘和播放栏共用同一规则。

停止任务时取消旧流并推进代号。解码事件、自动恢复、转码回退与自动下一首都须匹配有效任务。暂停队列不提前打开流，开始播放时原始模式使用本地定位，兼容模式按服务端能力请求时间偏移。

## P05 音乐库与搜索

应用外壳不再挂载首页或独立搜索页，连接后的默认视图固定为专辑。`LibraryPanel.vue` 在空搜索时使用受限 `AlbumListType=alphabeticalByName` 和公共 `getAlbumList2`，每页请求 30 张；提交关键词后只请求 `search3` 的专辑窗口。两条路径共享专辑详情、歌曲数量、收藏和播放队列语义，查询 key 明确区分 session、已提交关键词和页码。

`MusicPanel.vue` 使用公共 `search3` 的歌曲窗口：空查询每块最多请求 500 首，按实际返回数量推进偏移，在本地按 30 首切页并预取。非空查询每次请求 30 首。`ArtistsPanel.vue` 使用同一公共端点的艺术家窗口，每页 50 位；当前页由 `ArtistList.vue` 完整放入工作区自然文档流，不再建立固定高度的内部滚动窗口。艺术家详情仍通过 `getArtist`。旧 `getArtists` 客户端能力保留给兼容和既有测试，但当前艺术家页面不再获取无分页的完整索引。

共享搜索请求为 artist/album/track 分别携带 offset/count，Rust 将 track 映射为协议 `songOffset/songCount`；未参与当前页面的类别 count 固定为 0。共享返回结构分别提供 `artistHasMore`、`albumHasMore`、`trackHasMore` 及下一偏移。公共响应没有总数，所以 shadcn-vue Pagination 只展示已确认页和下一可用页，不猜测总页数。输入与已提交关键词分离，只有 Enter 或搜索按钮会更新查询；空输入会恢复浏览模式。

TanStack Query 为每次 `search3` 提供 AbortSignal 并设置 `retry: false`。renderer 生成随机 requestId，通过 `library_cancel_search` 取消过期搜索。Rust 校验 sessionId、requestId、三个 offset 与三个 count，断开或轮换账号时取消该会话全部活动搜索。搜索结果只返回纯文本元数据和不透明媒体句柄，renderer 不能访问任意 URL，也没有新增 Navidrome 私有接口。

音乐、专辑、艺术家、收藏与歌单组件由 `KeepAlive` 保留已访问实例，避免栏目切换重建搜索条件、详情来源链、歌单详情和查询观察器；设置页不缓存。服务器读取按 session 与资源键在当前连接会话内保持新鲜，禁用挂载和窗口聚焦自动重取，各页刷新按钮只 `refetch` 当前列表、分页或详情。工作区是音乐、专辑和艺术家列表的唯一纵向滚动容器，已有栏目/详情键继续保存其滚动位置；三页搜索表单统一使用 `position: sticky; top: 12px`，并以 32px 下间距分隔结果。收藏/歌单写入仍按资源失效并重读服务器事实；恢复或解锁后将查询标为失效并刷新活跃查询，保留原生暂停位置。代理变更、断开和忘记账号会清除查询缓存，代理变更同时轮换页面缓存实例。

设置页在同一共享组件中呈现平台、服务器、协议、播放/网络策略、关闭动作、主题、当前账号封面缓存与安全退出；平台行为由 Rust 适配，不在 Vue 组件读取 `process`。

版本检查由Rust 的 `update_check.rs` 通过 reqwest 读取固定的 Sonavi GitHub Releases API，沿用既有代理和 TLS 策略；请求和正文共用 10 秒期限，按块读取最多 1 MiB。候选版可检测更高 RC 或正式版，正式版只检测更高正式版。Rust 仅核对当前平台安装包的固定名称与 `uploaded` 状态，并构造固定仓库下载地址；不信任远端附件 URL。受限 bridge 只暴露无参数检查、打开当前安装包链接和固定发布页方法；renderer 不传 URL、路径或安装命令。`checkUpdatesOnStartup` 默认开启并控制启动后台检查；结果保存在共享 Pinia 更新状态中，设置页无需再次检查即可显示下载入口。失败不阻断启动。下载进度由系统浏览器显示，安装由用户完成。

renderer 根节点只挂载一个项目持有的 shadcn-vue Sonner `Toaster`。连接、设置、收藏/歌单 mutation、查询、播放和上报错误通过统一通知工具调用 `toast.error`，稳定 ID 避免同一错误重复堆叠；阻断当前页面的加载错误仍保留带重试按钮的状态卡。删除歌单与退出并忘记账号不再调用原生 `window.confirm`，而使用项目持有的 shadcn-vue AlertDialog；取消或关闭不执行操作，确认后才进入既有受限 IPC/服务调用，组件同时阻止重复确认。Input、Checkbox、Label、Select 与 Slider 同样由官方 shadcn-vue 源码引入并按 Sonavi tokens 和严格 TypeScript 规则适配；业务导航、实体卡片和虚拟列表继续保留语义化按钮。

## P06 收藏与歌单

收藏与歌单继续使用同一个 OpenSubsonic 客户端、LibraryService 和受限 bridge。`getStarred2`、`star`、`unstar` 负责艺术家、专辑和歌曲收藏；成功写入后 TanStack Query 只失效当前 session 的收藏、音乐库、详情和搜索查询，失败则保留已有数据，不在客户端乐观伪造服务端状态。

歌单读取使用 `getPlaylists` / `getPlaylist`，写入使用 `createPlaylist` / `updatePlaylist` / `deletePlaylist`。协议重复参数由 URL 构造器按原顺序追加；创建/追加保留队列重复项，删除歌曲传递服务端歌单中的零基索引，从而能精确删除某一个重复项。旧服务器在创建或其他写操作成功时可以只返回空成功响应，因此 mutation 只返回受校验的 `{ changed: true }`，随后通过固定读取端点刷新服务器事实。

移除歌曲后的详情刷新完成前锁定索引操作，读取失败时先重试详情。凭据只由 Rust 持有；renderer 不能选择端点或参数名，只能提交受限 sessionId、资源 ID、名称、公开布尔值、歌曲 ID 数组和非负索引。P06 不持久化收藏/歌单副本，也不引入平台分叉、原生依赖、歌词、scrobble 或后台播放宿主。

## P07 歌词与播放上报

连接成功后，`ConnectionService` 在 Rust 内同时保存凭据和经过协议校验的服务器能力副本。`LibraryService` 只在能力列表声明 `songLyrics` 时调用 `getLyricsBySongId`；否则调用兼容的 `getLyrics`。结构化响应保留多个歌词版本、语言、offset、同步标记和毫秒行时间；`xxx`/`und` 作为未指定语言处理。未请求 songLyrics v2 的 enhanced cue/翻译能力，旧版歌词按换行映射为非同步行。

`LyricsPanel.vue` 通过 TanStack Query 按 session + track 缓存歌词，直接读取唯一 player store 的 AudioEngine 进度；活动行判断使用 `startMs + offsetMs <= currentTimeMs`。浮层覆盖同步/非同步、多版本、加载、空、错误和重试状态，队列与歌词浮层互斥，避免窄窗口相互遮挡。

播放上报控制器不依赖播放器组件生命周期。队列项首次真正进入 `playing` 时发送 `scrobble(submission=false)` 并记录开始时间；仅累计相邻不超过 5 秒的正向播放进度，seek、倒退和大幅跳转不计入听取时长。累计达到 `min(duration × 50%, 240 秒)` 时发送一次 `submission=true`，两次上报使用同一播放开始时间，并按 `queueEntryId` 去重。未跳转且自然播放结束时允许补报。对超过 5 秒的进度变化，如果跳幅比实际经过的时间多出 1 秒以上，也按跳转处理。网络中断走错误路径。Rust 后台负责上报，失败不停止音频。

## P08 转码、网络策略与诊断

`network.rs` 统一管理系统、直连、手动代理策略，API、封面和音频使用独立连接池。策略变化时刷新队列播放信息，切换代理时重建连接池、撤销句柄并停止旧任务。

`audio/stream.rs` 通过有界通道传递 HTTP 分块，原始音频可使用 Range 和有界缓存。传输异常不能转换为正常曲终。Symphonia 负责解码，cpal 负责输出。自动模式下原始解码失败可回退一次 MP3，随后快照同步实际格式、跳转方式和原因。仅服务器声明 `transcodeOffset` 才能进行转码定位。网络故障只对可定位的播放任务尝试一次自动恢复。

Schema v6 的调试诊断上限为 200 条、256 KiB，Release 精简模式为 60 条、64 KiB。封面使用最多 6 个并发请求，单项 12 MiB，每账号 128 MiB，按 LRU 淘汰。应用不持久化音频。

## P09 桌面宿主、状态与缓存

默认关闭主窗口会释放 WebView，Rust 保留音频、会话、托盘和系统媒体控制。重新显示窗口时，bridge 读取当前快照。如果没有活动队列，才按账号哈希恢复磁盘上的暂停队列。单份暂停队列最多保存 1,000 首，包含歌曲元数据与封面资源 ID，不保存会话句柄。主动清空同时清除当前账号的磁盘副本，断开时保留副本。

Windows 独立隐藏窗口接收当前会话 WTS 通知和电源广播。macOS 在应用启动时注册分布式屏幕锁定通知与 NSWorkspace 休眠通知。锁屏与睡眠可重叠，全部解除后才刷新连接和句柄，保持暂停。时钟差检测用于补偿漏掉的休眠周期。

## P10 构建边界

Vite 构建共享的 `dist-renderer/`。Tauri 根据 `src-tauri/tauri.conf.json` 在 Windows x64 构建 NSIS、在两种 macOS 架构分别构建 DMG。`scripts/tauri-bundle.mjs` 配合 GitHub Actions 检查版本、产物与 SHA-256。安装、物理听音、媒体键和系统事件须在对应系统另行验收。

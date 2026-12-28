# 项目交接

更新日期：2026-10-09

## 当前目标与状态

P01～P30 的当前代码已完成并随提交 `cf25508` 进入 `main`。P31/P32 已完成；P33 的系统浏览器下载方式由 P36 恢复，P34/P35 的应用内下载和自动安装方案已废止。启动时自动检查默认开启，当前 RC 可检测更高 RC 或正式版；用户点击按钮后在系统浏览器下载对应 EXE/DMG，再自行安装。签名不是检测前提，现有未签名 `v0.1.0-rc.7` 可参与检查。真实跨版本升级、Windows/macOS arm64 本轮运行均未验证；完整证据见 `docs/TEST-REPORT.md`。

P11 原 Critical 已修复：媒体句柄改为会话密钥加密、带 epoch 的无状态 token，不再因 2,000 项 FIFO 淘汰；10,000 个后续封面句柄回归测试通过。用户真实 Windows 记录 `docs/Existing issues.md` 中的艺术家大响应、后续播放、scrobble 和 UI 问题均有针对性代码修复，但艺术家/scrobble 必须回到原服务器复验，不能仅凭 fixture 宣称关闭。

## 分支与工作区

- P11 审查起点为 `e304fb2`；新 logo `build/icon.png`、`src/renderer/src/assets/sonavi-logo.png` 与 `docs/Existing issues.md` 已随提交 `557b62d` 一并提交，工作区无未提交修改。
- P11 已按用户要求修改产品代码和审查文档，并随提交 `557b62d` 推送到 `main`；候选发布只在用户明确授权后执行。
- 分支：`main`；`1f23427 fix(p10): 稳定 macOS 冒烟与队列持久化` 随文档提交 `51cf322` 进入 run `34934352140`，三个原生目标的完整 CI 均通过。
- 提交 `9a7af94 ci(release): 添加跨平台候选发布流程` 将版本推进到 `0.1.0-rc.1`，增加标签驱动的 GitHub Pre-release 工作流、资产收集校验与候选版说明；`v0.1.0-rc.1` 已推送，但发布 run `34937503560` 被 Intel 源码冒烟失败阻断，未创建 Release。
- 提交 `54e15df test(e2e): 输出 CI 失败摘要` 为 Electron 冒烟增加脱敏 Check Summary 失败栈；断言与失败条件没有放宽。其 run `34938572347` 的三个目标全部通过，Intel 失败没有稳定复现。
- `v0.1.0-rc.2` 发布 run `35036809845` 再次被 Intel 源码 Electron 冒烟阻断；Windows x64 与 Apple Silicon arm64 通过，发布 job 跳过，未创建 Release。
- 提交 `6842e3d` 修复歌单写后刷新等待和断开连接时空队列覆盖暂停队列的竞态，增加断开顺序回归测试；提交 `09b1ab0` 改为按断开前实际当前歌曲验证落盘与重启恢复。run `35039453442` 的三个目标完整通过。
- 提交 `cc33168 chore(release): 准备 v0.1.0-rc.3` 通过普通 CI run `35040182258` 后创建标签；release run `35040657787` 的三个目标与发布 job 全部通过，GitHub Pre-release 已创建并包含七个预期附件。该候选构建自 `cc33168`，不含 P11 修复。
- 提交 `557b62d fix(p11): resolve release candidate audit issues` 通过普通 CI run `35061052839` 后，版本推进到 `0.1.0-rc.4`，发布 job 的 Release notes 改为按 `docs/RELEASE-NOTES-${GITHUB_REF_NAME}.md` 解析并在缺失时失败。提交 `acb7c8c chore(release): 准备 v0.1.0-rc.4` 通过普通 CI run `35062596436` 后创建标签；release run `35063014155` 的三个目标与发布 job 全部通过，GitHub Pre-release 已创建并包含七个预期附件。
- `release/` 与 `artifacts/` 被忽略；本机 DMG、manifest 和截图不会随提交上传。
- 原始参考包保持未修改；不得重置或丢弃当前 P10 工作区。

## P10 已完成代码

- `scripts/verify-package.mjs` 固定三个首版目标，在对应系统检查安装包、应用可执行文件、架构、版本、应用标识、ASAR、运行时图标、签名状态和 SHA-256，并在 `release/<version>/` 写本地 manifest。
- macOS 检查单一 Mach-O 架构、`LSMinimumSystemVersion=13.0`、DMG 结构和 codesign；区分 Intel `unsigned`、arm64 linker `ad-hoc` 与 Developer ID。Windows 先检查应用 PE x64/Certificate Table，有表才调用 Authenticode。`SONAVI_REQUIRE_SIGNING=1` 会拒绝 unsigned/ad-hoc/非发行身份。
- `scripts/run-packaged-smoke.mjs` 只允许在目标平台/架构启动对应打包应用，复用完整 Electron fixture；普通 CI 在安装包生成后依次执行包验证和包内冒烟，不上传文件。
- `scripts/prepare-release.mjs` 强制候选标签与 `package.json` 版本一致，只收集三个安装包和三份验证 manifest，并为六个文件生成统一 `SHA256SUMS.txt`。`.github/workflows/release.yml` 只有在三个原生目标重新通过完整闸门后才创建 Pre-release。
- `electron.vite.config.ts` 将 main 唯一外部运行时依赖 Zod 内联；electron-builder 排除 `node_modules`。macOS x64 ASAR 从约 55 MiB 降至 1,959,330 字节，验证器以 16 MiB 作为回归上限。
- macOS Info.plist 删除 Sonavi 未使用的相机、麦克风、蓝牙和音频采集说明；签名配置使用 `build/entitlements.mac.plist` 与 inherit 文件，仅保留 Electron 所需 JIT/可执行内存能力。
- renderer ESLint 继续禁止 Node/`process`，并新增禁止 localStorage、sessionStorage 和 `v-html`；凭据、持久化和 HTML 注入边界没有放宽。
- P07 scrobble、P08 转码 seek 和初次 HTMLAudioElement 流请求冒烟均使用最长 10 秒的真实请求条件等待，降低慢 CI 上的时序误报，不删除断言或降低功能要求。
- 暂停队列保存由防抖、串行协调器管理；显式 flush 会保存最新快照并等待 IPC 完成。断开连接前执行 flush；真正退出由 main 发出 `prepare-to-quit`，renderer flush 后确认再退出，并有 5 秒超时兜底。E2E 在关闭进程前确认隔离 userData 中的非敏感队列状态已经落盘。
- `docs/RELEASE-CHECKLIST.md` 记录三个目标的命令、签名/公证 secret 名称、安装/升级矩阵、发布闸门、回滚和 0.1.0 变更摘要，不包含真实凭据。

## 本轮实测

- `git diff --check` 与 `npm run lint`：最终复验通过，0 warning。
- `npm run typecheck`：最终复验通过；生产构建与源码 Electron 冒烟也重复通过三套类型检查。
- 当前 Windows 主机：Windows 10.0.26200 x64，Node.js v22.21.1，npm 10.9.4；未替代 macOS 或 Windows 11 最低目标实机。
- `npm test`：24 个文件、109 项通过；除显式 queue flush 定向测试外，新增断开时暂停/保存/清队列顺序、候选标签匹配、允许附件收集和 SHA-256 清单测试。
- `npm run test:e2e`：当前 Windows 源码 Electron 完整通过；最近一次启动约 489 ms，20 轮切页工作集增量约 51,188 KiB、媒体请求 +0；真实音频请求等待、队列落盘证据、退出握手与跨进程恢复均通过。
- `npm audit --audit-level=high --registry=https://registry.npmjs.org`：0 vulnerabilities。
- `npm run build:mac:x64`：通过，生成 `release/0.1.0/Sonavi-0.1.0-mac-x64.dmg`；无 Developer ID，明确跳过签名。
- `npm run verify:package -- mac-x64`：通过；DMG 137,343,264 字节，SHA-256 `f5afe1f70024d71cdf319b561f4a59d0fb7c8fb4ffe682b889b6f6855a648074`，x64、`com.sonavi.desktop`、0.1.0、macOS 13.0、未签名。
- `npm run build:mac:arm64` 与 `npm run verify:package -- mac-arm64`：当前 Intel 主机交叉构建/结构验证通过；DMG 133,110,010 字节，目标 arm64，签名状态 `ad-hoc`；严格发行门禁按预期拒绝。
- `npm run build:win`：当前 Windows 主机对 `0.1.0-rc.1` 通过；生成未签名 x64 NSIS，文件名包含完整候选版本。
- `npm run verify:package -- win-x64`：候选包通过；NSIS 113,417,840 字节，SHA-256 `be1d1d1bb9d56394ae38e3270cf692c627bb3383de6480b97efa28458e489a8a`，应用 x64、0.1.0-rc.1、ASAR/图标正常、签名状态 `unsigned`。
- `npm run test:e2e:package -- win-x64`：候选包完整通过；启动约 745 ms，20 轮切页工作集增量约 48,480 KiB、媒体请求 +0，包含持久化与退出握手验证。
- `npm run test:e2e:package -- mac-x64`：修复后完整复跑通过；启动约 1770 ms，20 轮切页工作集增量约 51,872 KiB、媒体请求 +0。
- 最终 DMG 通过校验后只读挂载，`Sonavi.app` 复制到临时安装目录并再次完整冒烟：启动约 1111 ms，切页工作集增量约 47,148 KiB、媒体请求 +0；验证后已卸载 DMG 并清理临时目录。
- 安装后冒烟覆盖安全偏好/CSP/preload、连接、两页专辑、流媒体、队列、歌词、scrobble、收藏/歌单、转码/seek、诊断、关闭隐藏、暂停队列、凭据跨进程恢复/删除与 safeStorage。
- 截图 `artifacts/screenshots/p10-macos-x64-dmg-installed.png` 与 `p10-macos-x64-dmg-installed-desktop.png` 已目视检查，无明显文字截断、重叠或应用级横向溢出。

## 已推送 CI 事实

GitHub Actions run `34912793294` 对应提交 `ce82e9e`，三个 job 的 lint、typecheck 和 105 项测试均通过：

- Windows x64：源码 Electron、NSIS、包验证与包内 Electron 冒烟全通过；
- macOS Apple Silicon arm64：源码 Electron、arm64 DMG 与包验证通过；包内冒烟在 UI 已进入 playing、fixture 请求尚未抵达测试数组时同步断言失败；
- macOS Intel x64：源码 Electron 冒烟完成主要业务与性能段，断开后重启时暂停队列曲目未在 30 秒内显示，后续打包跳过。

run `34934352140` 已确认 `1f23427` 的两处修复在 Windows x64、macOS Intel x64 与 macOS arm64 的源码和打包应用完整冒烟均通过。

候选 release run `35036809845` 对 `v0.1.0-rc.2` 再次执行门禁：Windows x64 和 macOS Apple Silicon arm64 通过，macOS Intel x64 源码冒烟失败，因而没有创建 Release。后续公开检查注释定位并修复三处慢速 runner 时序问题；普通 CI run `35039453442` 已确认 Windows x64、macOS Intel x64 与 macOS arm64 的源码、打包、包验证和打包应用冒烟全部通过。

版本提交 `cc33168` 的普通 CI run `35040182258` 与标签发布 run `35040657787` 均在三个目标完整通过。Release `https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.3` 为非草稿 Pre-release、不是 Latest；附件包含三个安装包、三个验证 manifest 与一份覆盖六个文件的 `SHA256SUMS.txt`。

标签 `v0.1.0-rc.4` 的 Release 为 `https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.4`，非草稿 Pre-release、不是 Latest（仓库当前没有 Latest）；附件为三个安装包、三个验证 manifest 与一份覆盖六个文件的 `SHA256SUMS.txt`。

## 未验证与发布阻断项

- Windows 11 x64 当前 P10 NSIS 的实际安装、开始菜单/图标、卸载保留 userData、桌面行为和物理听音；当前 Windows 构建 10.0.26200 的未安装目录包不替代这些验收。
- macOS Apple Silicon 当前 P10 arm64 的修复后包内冒烟、安装、Dock/菜单栏/图标、桌面行为和物理听音；`ce82e9e` 的原生包验证已经通过。
- macOS Intel 的 Developer ID 签名、公证/stapling、隔离属性下 Gatekeeper 首次启动、Finder/Dock 图标遮罩、菜单栏逐项、物理媒体键、睡眠/锁屏和扬声器听音。
- 三个平台的真实服务器、真实大型资料库、最低系统版本和跨候选升级；0.1.0 是首个候选，没有旧公开版本迁移样本。
- Windows Authenticode 与 macOS Developer ID/公证均无真实凭据，本轮没有索取、使用或伪造签名成功。

## P11 问题修复复验（2026-09-16）

- 修复内容：无状态加密媒体句柄与会话撤销、`getArtists` 独立 16 MiB 上限、ended scrobble、播放错误手动断点重试、专辑错误重试、生产 CSP、自动分页、设置 Select、主题/滚动条/状态宽度及文案/入口修正。
- `npm run lint`、`npm run typecheck`、`npm test`、`npm run build` 和 `npm run test:e2e` 均通过；Vitest 为 24 个文件、115 项。
- 源码 Electron 冒烟通过；启动 694 ms，20 轮切页内存增量 51,720 KiB、媒体请求 +0。数值是单次样本，不是性能承诺。
- Windows x64 NSIS 构建和包验证通过：安装包 112,788,192 字节，SHA-256 `72a5be09328afe0cceff365e85414880acd19e06c32cbae1265abebe0c5b9aac`，应用 unsigned，ASAR 1,862,401 字节。
- Windows 打包应用完整冒烟通过；启动 814 ms，20 轮切页内存增量 51,308 KiB、媒体请求 +0。
- 生产 CSP 已直接检查为 `connect-src 'self'`，不含 `ws://localhost:*`。
- 新 logo 与 `docs/Existing issues.md` 随提交 `557b62d` 提交并推送；P11 修复本身没有配置签名、公证或自动更新，也没有创建 Release。

## 诊断分类修正（2026-09-16）

- 背景：用户导出的真实运行诊断里，6 次 API 请求（`durationMs` 12002–12015、无 HTTP 状态）被记为 `cancelled`，推荐语误导为“因切换连接、代理或播放项目取消”；同一个音频请求出现 `cancelled` 与 `broken-stream` 两条互相矛盾的记录。
- 修正：`network-diagnostics.ts` 新增 `timeout` 分类与显式中断原因（`timedOut` / `cancelledByCaller`）；`transport.ts` 由 `client.ts` 传入端点名与中断原因；`media-protocol.ts` 改为单一终态记录，消除 `cancel()` 与 `pull()` 的竞争；条目新增 `operation`、`errorName`、`errorDetail`，错误文本写入前替换 URL 与 `u/p/t/s/token/apikey/salt` 参数值。
- 验证：`npm run lint`、`npm run typecheck`、`npm test`（24 文件、122 项）均通过；新增回归测试在回退源码后确实失败（12 秒超时被断为 `cancelled`、媒体请求双记录），恢复修正后通过。本机为 Node.js v24.13.0，与 `.nvmrc` 的 22.19.0 存在偏差，最终以三目标 CI 为准。
- 未改变：API 超时仍是固定 12 秒、Vue Query 仍是默认重试 3 次、消费者取消仍未主动中止上游 fetch；这三项留给后续决定。

当前可以进入真机测试；Blocker 0，Critical 0，Major 4。下一步先在原 Windows 服务器复验艺术家/scrobble和真实格式，再按 `docs/TEST-MATRIX.md` 完成 NSIS 安装、托盘/媒体键/睡眠/长时播放，以及 macOS Intel/arm64 的原生构建、安装和桌面矩阵。`v0.1.0-rc.4` 已可供下载；随后只在对应实机执行 `docs/RELEASE-CHECKLIST.md` 的安装、升级、真实服务器、物理听音与签名/公证矩阵。保留既有 RC 标签历史，不移动或改写任何既有标签；当前仍是测试版，不索取签名密钥、不将其标为 Latest 或正式稳定版。

## P12 真机回归启动（2026-09-16）

- P12 基线为 `main` / `fe5b07a`；不增加新功能。
- `docs/TEST-MATRIX.md` 已追加四态真机矩阵，macOS Intel/arm64 因当前无实机记为 `BLOCKED`。
- Windows 从当前源码重新生成未签名 `0.1.0-rc.4` x64 包并通过包验证；SHA-256 为 `54f2d19542a575763b98d76a68981bb9d69e5a7888ff7f8617631764a1d75b13`，没有发布或上传。
- `win-unpacked/Sonavi.exe` 已启动。当前 Codex 工具环境禁止原生 Windows UI 控制，下一入口是用户在 Sonavi UI 内手动输入真实凭据并反馈登录结果；凭据不得进入对话、日志、fixture 或文档。
- 用户已确认 Windows 未签名测试包自动恢复凭据并成功连接真实服务器；P12 A-01、A-06 为 `PASS`，未记录服务器地址或账号信息。下一入口是音乐库页面与真实播放人工回归。
- P12-MI-001 已完成小范围修复和自动回归；2026-09-17 新 Windows x64 包验证通过，NSIS SHA-256 为 `2ddf941740fd5129a7cea4e3aff54ee22475be7ea484fba41eff391bc92baec7`。下一入口是用 `win-unpacked/Sonavi.exe` 真机确认每次打开队列时当前歌曲进入可视区域；确认前 C-14 保持 `FAIL`、问题状态保持 `RETEST`。
- P12-MI-002 已根据浅色与深色截图将队列当前歌曲标题改为主题高对比正文色，主强调色仅用于左侧标记；按用户要求本批全部完成后统一构建与真机验证。
- P12-MI-003 已为主播放/暂停按钮增加独立高对比样式，避免播放器通用按钮规则覆盖白色图标与强调色悬停背景；继续等待本批其余问题，统一构建与真机验证。
- P12-MI-004 已让播放器底栏的队列外点击关闭队列，同时保留队列内部交互和队列按钮切换行为；继续等待本批其余问题，统一构建与真机验证。
- P12-MI-005 已统一移除七个共享页面眉题中的硬编码重复序号，只保留栏目名称；定向应用外壳测试通过，继续等待本批其余问题后统一构建与真机验证。
- P12-MI-006 已把艺术家完整索引成功结果改为当前连接会话内复用，并禁用窗口聚焦重取；首次 `getArtists` 仍为全量请求，必须在真实服务器计时复验。
- P12-MI-007 已为所有可用按钮增加小手光标、禁用按钮增加不可操作光标，并通过真实 CSS 计算样式测试；继续等待本批其余问题后统一构建与真机验证。
- P12-MI-008 已确认真实播放出现 scrobble 同步失败提示；功能已实现但至少一次真实上报失败。当前保持 `OPEN`，下一入口是设置页中 operation=`scrobble` 的脱敏诊断，不得记录或传递凭据。
- P12-MI-009 已让播放器底栏优先显示当前歌曲已有的受限封面 URL，无封面或未选歌时保留占位；继续等待本批其余问题后统一构建与真机验证。
- 2026-09-17 已完成本批统一闸门：lint、typecheck、25 文件/130 项测试与生产构建通过；新 Windows x64 未签名包构建及验证通过，NSIS SHA-256 为 `6fc49135d56aabdb7c8a02f6a66c4509804e0356ab23b415fe127e38a2d270b8`，ASAR 1,866,755 字节。下一入口是启动 `release/0.1.0-rc.4/win-unpacked/Sonavi.exe` 进行一轮集中复验；未发布或上传。
- P12-MI-010 在上述统一包启动后新增：首页“最近添加”和“全部专辑”进入详情前保存 workspace 滚动位置，返回后恢复；参数化定向测试 5/5、lint、typecheck 通过。当前运行包不含该修复，下一次统一构建后再复验。
- P12-MI-011 已按最新要求调整：首页、专辑、艺术家、搜索、收藏、歌单及详情分别保存并恢复滚动位置，设置页不保存且每次进入回到顶部；艺术家列表改为内部滚动后，其位置由应用外壳单独保存。连接、断开或忘记账号时全部清空。最新定向测试 11/11、lint、typecheck 与 26 文件/137 项全量测试通过；当前运行包不含该修复。
- P12-MI-012 在上述统一包启动后新增：搜索进入艺术家详情再打开专辑时继续激活“艺术家”，返回按钮回到原艺术家详情并恢复位置；艺术家来源不额外加载完整专辑列表。定向测试 11/11，25 文件/134 项全量测试、lint、typecheck 与生产构建通过；当前运行包不含 MI-010～MI-012，下一次统一构建后再复验。
- P12-MI-013 在上述统一包启动后新增：专辑详情固定标题、操作和专辑摘要，关闭 workspace 外层滚动，仅歌曲列表独立滚动并支持键盘焦点；相关定向测试 14/14，25 文件/135 项全量测试、lint、typecheck 与生产构建通过。当前运行包不含 MI-010～MI-013，下一次统一构建后再复验。
- P12-MI-014 已将搜索从 300ms 自动防抖改为显式提交：输入不发请求，按 Enter 或点击搜索按钮才搜索，空白输入不可提交；新增定向测试并完成 lint、typecheck 与 26 文件/136 项全量测试。按用户要求未重新构建或启动应用，当前运行包不含该改动。
- P12-MI-015 已让艺术家列表态占满播放器上方剩余空间并关闭 workspace 外层滚动，只有虚拟艺术家列表保留滚动条；列表使用 ResizeObserver 按实际高度计算渲染窗口，艺术家详情仍使用原外层滚动。定向测试 15/15、lint、typecheck 与 26 文件/137 项全量测试通过；未构建或重启当前测试包。
- P12-MI-016 已将首页和专辑从滚动自动续载改为项目持有的 shadcn-vue Pagination：每页 30 张，显示已知页码与上一页/下一页，首页和专辑分别保留当前页，翻页后置顶。官方 CLI 源码已按项目严格类型规则及中文文案适配；lint、typecheck 与 26 文件/139 项测试通过。按用户要求未重新构建或启动应用，当前运行包不含该改动。
- P12-MI-017 已通过官方 CLI 加入 shadcn-vue Sonner，并在根节点挂载唯一 Toaster。连接、设置、收藏/歌单、查询、播放和上报错误改用 Sonner；加载失败状态卡继续提供重试。删除歌单与退出并忘记账号已从原生 `window.confirm` 改为持久 Sonner 的确认/取消动作，并防止重复触发。lint、typecheck 与 28 文件/144 项测试通过；E2E 脚本已同步，但按用户要求未构建或启动应用。
- P12-MI-018 已让首页、专辑、艺术家、搜索、收藏和歌单在栏目切换时保留页面实例，查询结果在当前连接会话内复用并关闭挂载/窗口聚焦自动重取。各页新增只刷新当前列表、分页或详情的按钮；搜索条件/结果和歌单详情也会保留。收藏/歌单写入、网络设置变化、恢复/解锁、断开和忘记账号仍按原边界刷新或清空数据。lint、typecheck 与 28 文件/146 项测试通过；按用户要求未构建、未重启或打开新包。
- P12-MI-019 已通过官方 shadcn-vue CLI 引入并适配 Input、Checkbox、Label、完整 Select、Slider 与 AlertDialog。连接、搜索、歌单、设置、歌词和播放器已迁移；Sonner 只保留通知，删除歌单与忘记账号改由 AlertDialog 确认；业务导航和实体卡片继续保留语义化按钮。Node.js 22.21.1 下 lint、typecheck、28 文件/147 项测试、生产构建和 Windows 源码 Electron 完整冒烟通过；冒烟覆盖显式搜索、复选、Select 持久化、Slider 原始/转码 seek、歌单 CRUD、生命周期和凭据恢复/删除。未重新生成 Windows 安装包，macOS 两架构未验证。
- P12-MI-020 已修复播放器的两个 Slider 错位、控制区水平中心偏移，以及艺术家虚拟列表从 `KeepAlive` 恢复后需滚动才重绘的问题。Node.js 22.21.1 下 lint、typecheck、28 文件/148 项测试、生产构建和 Windows 源码 Electron 完整冒烟通过；冒烟新增 Slider 中心线与播放控制区 1px 以内的几何对齐断言。下一入口是用当前源码预览人工确认，再统一打包。
- P12-MI-021 已将清空当前账号封面缓存和断开连接纳入 shadcn-vue AlertDialog 二次确认，取消不调用 IPC；Sonner 关闭按钮使用官方属性移到右上。lint、typecheck、28 文件/148 项测试、生产构建与 Windows 源码 Electron 完整冒烟通过。同日真实诊断显示 28 个封面请求在 10 ms 内并发，且 `getAlbumList2` 以默认退避模式连续 12 秒超时；未见 `scrobble` 条目，因此该文件不能解释播放记录上报失败。
- 随后的真实记录已出现 `operation=scrobble`、无 HTTP 状态、`durationMs=12014`、`errorCategory=timeout`，证明请求进入了传输层但 12 秒内没有响应；该证据不能单独区分服务端、反向代理或链路等待。播放上报控制器已修复新队列项首次观察即为 `playing` 时重置后提前返回的问题，因此上一首超时不会让下一首等待后续进度事件才上报；未知结果仍不自动重试，避免重复计数。
- P12-MI-022 已为专辑列表图片增加原生懒加载/异步解码/低优先级，并在 main 媒体协议对缓存未命中的封面上游读取设置全局 6 并发队列；专辑页查询显式限制为最多一次自动重试，手动重试会重新从第 1 次计数。诊断导出升级到 schema v2，`getAlbumList2` 记录白名单化的 `listType/page/size` 和 `attempt`，不记录资源 ID、URL 或凭据。Node.js 22.21.1 下 lint、typecheck、28 文件/153 项测试、生产构建和 Windows 源码 Electron 完整冒烟通过；E2E 实际确认诊断页显示列表上下文、第 1 次尝试与 scrobble 条目。下一入口是真实服务器复验封面峰值、专辑最多两次请求及切歌后的新 scrobble。
- P12-MI-023 已将 `waiting` / `stalled` 收敛为脱敏 `buffer-start` 和 `buffer-end`，结束条目记录缓冲持续时间。renderer→main 的新 IPC 使用 strict schema，只允许事件枚举与 0～3,600,000 ms 整数，多带 `trackId` 等字段即拒绝；诊断导出升级到 schema v3。Logo 区域改为可访问按钮，调用无参数 preload 方法，由 main 固定打开 `https://github.com/zhiyxn/Sonavi`，不提供任意外链能力。Node.js 22.21.1 下 lint、typecheck、29 文件/157 项测试、生产构建和 Windows 源码 Electron 完整冒烟通过；E2E 验证多余身份字段被拒绝、诊断页显示 1234 ms 的 buffer-end，Logo 控件可访问。下一入口是真实网络缓冲和系统浏览器打开真机复验。

## P13 稳定性修复进展（2026-09-18）

- 用户人工用例发现 `PLAY-02`：Windows 上 FLAC 原始流 seek 后长时间缓冲，切歌无法恢复。脱敏日志确认 `audio/flac` / HTTP 206，一次缓冲持续 130456 ms，末次 `buffer-start` 到导出时已持续 553099 ms 且未结束。
- `P13-CR-001` 已记入 `docs/KNOWN-ISSUES.md`。已确认三个直接原因：受控 Slider 没有保存拖动临时值，媒体消费者取流时没有主动 abort 上游 fetch，以及“上一首”在当前进度超过 3 秒时隐式改为重播当前歌曲。已分别做最小修复。
- 三个回归检查在修复前均稳定失败；修复后播放器 19/19、媒体协议 17/17 通过。Node.js 22.21.1 下 lint、typecheck、29 文件/159 项 Vitest 和生产构建均通过；只有既有 Zod PURE 注释位置警告。
- 修复后的 Windows 源码预览已重新启动。下一入口是复测同一首 FLAC 的进度拖动、连续点击与切歌；通过前 Critical 仍为 1，不处理 Major/Minor。
- 歌曲格式展示是功能增强，按 P13 禁止项暂不实施，留待 P14 评估。
- 新反馈的歌词高亮不自动滚动与队列全页面点击外部收起已分别登记为 P13-MA-001、P13-MA-002；当前不越过 Critical 优先级实施。
- P13-CR-002 深色连接表单将输入背景硬编码为白色，与深色主题浅色前景冲突。现已改用主题 canvas token；样式定向 5/5、全量 29 文件/160 项、lint、typecheck 与构建通过，修复后 Windows 预览已启动待目视复验。
- 用户完成一轮人工测试：26 PASS、8 FAIL、1 NOT TESTED；`PLAY-02` 已通过，`P13-CR-001` 关闭。深色输入 `P13-CR-002` 尚缺明确目视结论。
- 新 Critical `P13-CR-003` 的根因是设置页无条件丢弃 `connectionsReset` 并触发 `player.stop()`。现已改为仅代理实际切换时停止和清理；普通播放设置保存保留队列与当前播放。回归测试修复前稳定失败，修复后应用外壳 9/9，完整 lint、typecheck、29 文件/161 项测试与生产构建通过。
- Windows 真机确认保存后队列 UI 保留，但 16:44 新诊断显示同一保存操作仍在 main 撤销 FLAC 流与全部媒体句柄，随后出现 20762 ms 和 18320 ms 长缓冲；因此 `P13-CR-003` 重新打开。现已让 main 也仅在 `connectionsReset=true` 时撤销会话资源，相关 3 文件/31 项、lint、typecheck、29 文件/162 项测试与生产构建通过。
- Windows 真机再次确认保存播放设置后的持续播放与队列行为正常，`P13-CR-003` 关闭。其余人工失败已登记为 `P13-MA-001`～`P13-MA-005` 与 `P13-MI-001`，未实施。当前只剩 `P13-CR-002` 深色连接输入的 Windows 目视复验；通过后 Blocker/Critical 清零并停止 P13，等待 P14。
- Windows 深色连接输入目视复验通过，`P13-CR-002` 关闭。P13 当前 Blocker 0、Critical 0，已按退出条件停止；未继续实施 `P13-MA-001`～`P13-MA-005`、`P13-MI-001` 或功能增强，等待用户明确进入 P14。
- 用户随后明确要求继续处理剩余 6 个逻辑问题，P14 启动。首项 `P13-MA-001` 已修复：同步歌词高亮索引变化后，将当前 `aria-current` 行居中滚入可视区。回归测试修复前滚动调用为 0，修复后歌词 4/4、lint、typecheck、29 文件/163 项全量测试通过；待真机复验，下一项为 `P13-MA-002`。
- `P13-MA-002` 已修复：队列点击外部判断扩展到 document 生命周期，队列内部与队列按钮仍排除。修复前主页面点击不关闭，修复后播放器 20/20、lint、typecheck、29 文件/164 项全量测试通过；待真机复验，下一项为 `P13-MA-003`。
- `P13-MA-003` 已修复：首页、专辑与艺术家分别持有专辑详情 ID，艺术家 ID 不再在离栏时清空。修复前返回艺术家栏时 ID 为 null；修复后应用外壳 10/10、lint、typecheck、29 文件/165 项全量测试通过；待真机复验，下一项为 `P13-MA-004`。
- `P13-MA-004` 在自动环境未重现真机关闭，但已将队列面板改为显式停止内部点击冒泡，并新增删除当前项/非当前项后保持展开的回归。播放器 21/21、lint、typecheck、29 文件/166 项全量测试通过；待 Windows 真机复验，下一项为 `P13-MA-005`。
- `P13-MA-005` 已修复：断开后若当前账号使用系统加密保存，ConnectPanel 提供无参数 restore 重新连接入口，不回填服务器凭据或密码；忘记账号后入口清除。相关 2 文件/11 项、lint、typecheck、29 文件/166 项全量测试通过；待真机复验，最后一项为 `P13-MI-001`。
- `P13-MI-001` 已修复：设置快捷键只忽略文本输入/选择/可编辑区域，空格播放仍忽略按钮与链接；侧栏按钮聚焦时快捷键恢复。修复前按钮目标不匹配，修复后定向 4/4、lint、typecheck、29 文件/166 项全量测试通过。
- 用户要求的 6 个逻辑问题均已完成最小修复，目前全部为 `RETEST`；未实现功能增强或引入 vue-router。最终 lint、typecheck、29 文件/166 项测试与生产构建通过，旧实例已停止，包含全部修复的 Windows 源码预览已启动。下一入口是按 `CURRENT-MANUAL-TEST-CASES` 集中复验 `PLAY-11`、`PLAY-05`、`LIB-02`、`LIB-07`、`PLAY-08`、`SET-02` 与 `LIFE-03`。
- 2026-09-18 已由电脑控制完成 Windows 真实窗口集中复验：歌词 seek 自动滚动、全页面点击外部收队列、删除当前/非当前队列项保持展开、断开后安全重连、侧栏聚焦时 `Ctrl+,` 均通过。栏目详情隔离因真实服务器艺术家全量索引 90 秒仍不可用、收藏无艺术家且通配搜索前 12 个艺术家无专辑而记为 `BLOCKED`，未观察到修复反例。人工清单现为 32 PASS、0 FAIL、2 BLOCKED、1 NOT TESTED；macOS Intel/arm64 未验证。复验结束后已重新打开当前源码预览；下一入口是在服务器能返回带专辑的艺术家时复验 `LIB-02` / `LIB-07`，再转入两种 macOS 架构真机矩阵。

## P15 macOS 播放日志修复（2026-09-19）

- macOS 脱敏日志确认 `getArtists` 八次 12 秒超时、一次 MP3 转码流在 102 秒后发生 HTTP/2 协议错误，并在导出时存在约 16 秒未结束缓冲；同期其余 API、108 次封面和 5 次 scrobble 均成功。
- `getArtists` 现为单次 45 秒、无自动重试；AudioEngine 连续缓冲 30 秒释放旧宿主，player 仅对可保持位置的流错误/缓冲超时按队列项自动恢复一次。
- 诊断导出升级 schema v4，新增状态、响应头耗时与已读字节数以区分“未收到响应头”和“正文读取过慢”，继续不记录 URL、正文、资源 ID 或凭据。
- Node.js 22.19.0 下 lint、typecheck、29 文件/172 项测试、生产构建和 macOS Intel 源码 Electron 完整冒烟通过；诊断裁剪导出分支也由回归测试确认保持 schema v4。第一次冒烟暴露脚本仍假设首页切回列表；按 P14 详情持久化语义修正测试后完整通过，产品代码未为测试回退。
- 下一入口：在真实 macOS 服务复验艺术家单次 45 秒、长缓冲退出和一次自动恢复，并按本地时间对照反向代理/Navidrome 的 HTTP/2 错误日志；Windows 11 与 macOS arm64 仍未验证。

## P12 流程重走（当前源码，2026-09-19）

- 用户要求重走 P12；本轮选择当前 `main` / `67126ea` 作为基线，不回退到旧 P12 的 `fe5b07a`，因此 P13～P15 的修复全部保留。
- 当前可用真机是 macOS 13.7.8 Intel x64；Windows 11 x64 与 macOS arm64 本轮没有新实机证据，继续标为未验证。
- Node.js 22.19.0 / npm 10.9.3 下，`npm run lint`、`npm run typecheck`、`npm test`（29 文件/172 项）和 `npm run build` 全部通过；构建只有既有 Zod PURE 注释位置提示。
- `npm run test:e2e` 首次在受限沙箱内因 Electron 无法启动而失败；获准在本机桌面环境运行后同一命令完整通过。源码冒烟启动样本 1504 ms，20 轮切页内存增量 55,792 KiB、媒体请求增量 0。
- 已重新构建 macOS x64 未签名 DMG。沙箱内 electron-builder 因无法解析 GitHub 失败一次，获准联网取得缺失 Electron 缓存后构建成功；没有发布或上传。
- `npm run verify:package -- mac-x64` 在本机环境通过：DMG 135,241,299 字节，SHA-256 `5a37c6579b978d03c17607f9528d2fb05018dc14914c7cbb634929b9a24b17ec`；应用为 x64、最低 macOS 13.0、签名状态 `unsigned`、ASAR 2,117,420 字节。
- `npm run test:e2e:package -- mac-x64` 完整通过；打包应用启动样本 1189 ms，20 轮切页内存增量 52,652 KiB、媒体请求增量 0。
- 当前未签名 macOS x64 测试包已经启动，并由用户确认自动恢复加密账号、进入真实主界面；本轮 `A-01`、`A-06`、`UI-01` 记为 `PASS`。没有记录服务器或账号信息。
- 用户随后确认首批只读检查全部通过：Logo 外链、栏目标题/按钮光标、首页与专辑独立分页、艺术家列表首次显示/单一滚动条/缓存恢复，以及显式提交搜索；对应 `UI-02`、`UI-03`、`LIB-01`、`LIB-03`、`LIB-05` 为 `PASS`。
- 第二批只读导航发现 `P12R-MA-001`：搜索和收藏结果点击专辑后，左侧都错误激活“专辑”，返回进入全部专辑列表而非原来源；`LIB-07` 记为 `FAIL`。代码核对确认两个入口复用的 `openAlbum()` 无条件切换到 `albums`，现有测试没有覆盖这些返回路径。问题已写入 `docs/KNOWN-ISSUES.md`，尚未修改代码。
- 同批 `LIB-02`、`LIB-04` 由用户确认 `PASS`：专辑详情内部滚动/返回位置、艺术家缓存/手动刷新符合预期。
- 用户随后明确补充新的来源保持要求：搜索结果点击艺术家不应切换到“艺术家”栏目，而应保留“搜索”并可返回原结果。当前 `openArtist()` 无条件切换到 `artists`，已登记为 `P12R-MA-002`；此前按旧用例文案记录的 `LIB-06 PASS` 已撤销并改为 `FAIL`，尚未修改代码。
- macOS Intel 基础播放人工批次全部通过：`PLAY-01`、`PLAY-02`、`PLAY-04`、`PLAY-05`、`PLAY-06`、`UI-04` 为 `PASS`。本轮证据覆盖真实物理听音、暂停/继续、原始流前后 seek、5 首以上队列连续切歌、队列定位/主题可读性/外部关闭、主按钮/封面，以及 Slider 与控制区几何布局。
- 高级播放中 `PLAY-07`、`PLAY-08`、`PLAY-09` 为 `PASS`；自然结束/循环/随机、重复项/重排/删除及逐曲 scrobble 符合预期。
- `PLAY-03` 为 `FAIL`，登记 `P12R-MA-003`：保存兼容转码后，从缓存专辑重新创建队列仍显示“原始音频”；手动刷新专辑后再播放则正确显示“兼容转码”。该对照确认根因是只改播放策略时未失效携带旧媒体句柄/播放计划的 renderer 查询缓存，main 策略和转码链路本身正常。后续应只刷新相关查询，不能回退为清空队列或中断当前播放。
- `PLAY-11` 为 `FAIL`，登记 `P12R-MI-001`：同步歌词自动居中时主题滚动条反复显示/隐藏；同步高亮、seek 定位、普通歌词和无歌词状态均正常。可以只隐藏歌词容器视觉滚动条而保留滚轮、键盘和程序化滚动；尚未修改代码。
- 用户要求先修复上述四项。`P12R-MA-001` / `002` 已让搜索与收藏分别保存专辑、艺术家及嵌套专辑状态，详情页保持来源侧栏，返回可逐级回到来源且不额外启用全量专辑/艺术家列表查询。
- `P12R-MA-003` 已在网络设置更新结果中区分 `playbackChanged` 与 `connectionsReset`。用户进一步明确：保存后应优先切换当前歌曲，做不到则至少下一曲生效。现在 renderer 通过受限 IPC 为现有队列重建播放句柄；服务器支持 `transcodeOffset` 时从当前进度换成新策略，不支持偏移时保持当前流、其余队列项立即采用新策略。查询缓存同步重取，代理切换仍沿用停止与清理边界。
- `P12R-MI-001` 已隐藏歌词容器的 Firefox/WebKit 视觉滚动条，保留 `overflow-y: auto`、滚轮、键盘和 `scrollIntoView` 自动居中。
- failure-first 定向回归中，四项首轮修复前 5 项失败；新增当前/下一曲策略测试在实现前 2 项失败。最终定向 2 文件/35 项、全量 29 文件/177 项、lint、typecheck、生产构建及源码 Electron 冒烟通过；E2E 明确断言只改播放策略后当前播放器标签直接变为“兼容转码”。
- 新 macOS x64 未签名包已覆盖生成并验证：DMG 135,242,879 字节，SHA-256 `cf4f8d7ef6c98a4c16ae732b5ec961df4e4f50fa989cd99bca753efbfc762efb`，ASAR 2,125,527 字节；打包应用完整冒烟通过，启动样本 1137 ms、20 轮切页内存增量 57,736 KiB、媒体请求增量 0。四项当前均为 `RETEST`，不能以自动结果代替真实服务器与物理听音结论。
- 用户要求由 Codex 直接检查设置批次。macOS 辅助功能接口不可用，因此先正常退出应用，再以仅监听 `127.0.0.1:9223` 的 Electron 调试端口重开同一真实包和同一 userData；所有脚本只输出布尔结果，不输出页面文本、服务器或媒体身份。
- `SET-01` 与 `LIB-08` 通过：清空缓存取消分支不改变缓存，确认分支清空当前账号封面缓存；随后封面元素和封面诊断重新出现，页面保持可操作，真实播放在滚动/加载期间保持 active 且进度继续前进。缓存内容已按正常浏览重新下载，未删除服务器数据或音频。
- `SET-02` 通过：取消保持连接；确认后连接表单三项为空且显示安全重连入口；重连成功，凭据没有回填 renderer。
- `SET-03` 通过：播放与桌面设置在实际进程重启后保持，并在断开/安全重连后保持一致。
- `SET-04` 通过：实时诊断存在 `getAlbumList2` 的白名单 `listType/page/size` 与尝试序号，封面阶段也有记录。
- `SET-05` 的实时隐私部分通过：当前诊断非空，不含服务器值或 `url/username/password/token/salt/cookie/authorization/trackId/resourceId/responseBody` 字段；schema v4 已由此前自动回归确认。本轮无法自动控制原生保存对话框，因此真实文件导出仍标 `BLOCKED`，不以代码结果冒充人工导出。
- `UI-05` 通过：使用不会生效的非法代理值安全触发一次错误通知，关闭按钮位于右上，点击后只关闭该通知且仍停留设置页；无效设置未持久化。
- 检查结束后已正常退出调试实例，确认 9223 端口不再监听，并按普通方式重新打开 Sonavi。
- 下一入口是应用外壳与音乐库只读人工矩阵，然后再进入真实播放、写操作和桌面生命周期。任何凭据、服务器地址、歌曲 ID 或媒体 URL 不得进入对话、日志说明或文档；网络问题只导出 schema v4 脱敏诊断。

## P16 歌曲格式展示（2026-09-19）

- 之前因 P13 稳定性闸门暂缓的歌曲格式展示已实现。播放器复用受校验的 `TrackSummary.contentType`，显示“FLAC · 原始音频”或“FLAC → MP3 · 兼容转码”一类标签；缺失、非音频和未知类型统一显示“未知格式”。不新增端点、IPC 或媒体探测，也不解析不透明媒体 URL。
- failure-first 旧实现按预期失败；最终定向 2 文件/31 项、lint、typecheck、29 文件/178 项测试、生产构建和获准后的 macOS Intel 源码 Electron 完整冒烟通过。冒烟验证 WAV fixture 的转码标签；启动样本 1288 ms，20 轮切页内存增量 50,364 KiB、媒体请求增量 0。
- 本轮没有重新生成或启动新的安装包，没有发布、上传或创建提交。该阶段当时的真实格式矩阵尚未验证；2026-09-20 已由用户确认 `PLAY-12` 为 `PASS`，但未单独执行的平台发布验收仍保持未验证。

## P17 设置页安全重启（2026-09-19）

- 设置页新增“应用恢复 / 重启 Sonavi”及 AlertDialog。取消不触发 IPC；确认调用无参数 preload 方法。main 校验可信发送者，只安排一次 `app.relaunch()` 并进入既有 `app.quit()`，从而复用暂停队列刷新、5 秒超时和 `will-quit` 资源释放。renderer 无法传入命令、路径、参数或目标进程。
- failure-first 两项按预期失败；最终定向 4 文件/18 项、lint、typecheck、30 文件/180 项测试、生产构建和获准后的 macOS Intel 源码 Electron 完整冒烟通过。冒烟覆盖打开/取消重启确认；启动样本 1389 ms，20 轮切页内存增量 61,288 KiB、媒体请求增量 0。
- `app-shell` 旧测试的 wrapper/查询清理串扰已通过“先卸载、后清空 DOM”修复，没有放宽原断言。实际确认重启会中断自动冒烟，尚未在 Windows 11 x64、macOS Intel x64 或 macOS arm64 执行；`LIFE-06` 保持 `NOT TESTED`。该入口也不能恢复完全无响应的 main，届时仍需系统强制退出。
- 本轮未生成安装包、未发布、未推送、未创建提交。下一入口是在当前源码或新测试包上执行 `LIFE-06`，确认旧进程退出、单一新进程启动、加密账号和暂停队列恢复。

## P18 搜索结果布局与专辑歌曲数量（2026-09-20）

- 已落实此前人工反馈：搜索输入框和按钮统一高度；桌面宽度下歌曲区与艺术家/专辑发现区并排，窄屏时歌曲区优先，避免歌曲被大量专辑推到页面末尾。搜索滚动续载改为 shadcn-vue Pagination，每页以相同 offset/size 请求最多 25 条艺术家、专辑和歌曲结果，翻页只展示当前页。
- 首页、全部专辑、艺术家详情、搜索和收藏中的专辑条目现在统一显示 `songCount`。后续人工测试发现长歌手名会把数量一起省略，现已将名称与数量拆为两个 flex 项：名称可省略，数量固定不收缩。数据复用既有共享 schema，无新增网络请求、IPC、权限或 Navidrome 私有接口。
- failure-first 新断言在旧实现按预期因找不到分页控件而失败。最终定向测试通过；Node.js 22.21.1 下 lint、三组 typecheck、31 文件/186 项 Vitest、生产构建与 Windows 源码 Electron 完整冒烟通过。E2E 实测输入框/按钮几何对齐、宽屏两栏同起点、专辑歌曲数和末页“下一页”禁用；启动样本 515 ms，20 轮切页内存增量 29,892 KiB、媒体请求增量 0。
- 当前只证明 Windows 自动化 fixture；真实大型搜索结果、Windows 人工界面、macOS Intel x64、macOS arm64 和新安装包均未验证。本轮未生成安装包、未发布、未推送、未创建提交。下一入口是执行 `LIB-09`。

## P19 慢响应与封面队列治理（2026-09-20）

- 用户提供的 schema v4 脱敏日志共 200 条且已达容量上限：18 次 API 中 13 次超时，全部为已收到 HTTP 200/JSON 响应头但正文 0 字节读完；`search3` 连续八次超时对应两批 TanStack 默认四次尝试，`getStarred2` 三次超时后第四次成功。181 条封面均成功，但 65 条总耗时超过 2 分钟、19 条超过 10 分钟；旧时长包含排队，无法归因到上游。
- 搜索与收藏读取现明确关闭自动重试，只保留用户操作；列表封面由 `DeferredCoverImage` 在视口附近挂载，停用时移除请求节点。同一会话/资源复用不透明封面 URL，索引有 10,000 项上限并在会话撤销时清理；音频流和六并发限制不变。
- schema v5 为封面增加纯数字 `queueMs/upstreamMs`，设置页同步展示。API 已有响应头时若正文超时，会显示“已收到响应头，但正文读取超时”及针对响应缓冲/上游读取的建议，不再误报为完全没有响应。
- failure-first 6 文件中 8 项按预期失败；最终定向 6 文件/62 项、lint、三组 typecheck、32 文件/193 项全量测试、生产构建和 Windows 源码 Electron 完整冒烟通过。冒烟启动样本 505 ms，20 轮切页内存增量 24,540 KiB、媒体请求增量 0，并直接校验完整诊断中的封面排队/上游字段。
- 2026-09-20 Windows 真实服务复验通过：用户确认 `LIB-08` 与 `SET-05` 为 `PASS`。新 schema v5 导出文件共 106 条、44,613 字节，SHA-256 为 `6ea1c922a434ed0758f2ac0d60974229220e14af15e60e43bdc22f3753eab400`；94 条封面全部返回 200 且无错误，总耗时平均 2.63 秒、P95 4.27 秒、最大 4.99 秒，全部具有 `queueMs/upstreamMs`。白名单检查未发现敏感键、URL、认证查询参数/请求头、资源身份或响应正文。
- 本次新日志没有 `search3` / `getStarred2`，因此搜索/收藏失败时单次 API 请求的真实慢服务证据仍待补齐；macOS Intel/arm64 与新安装包仍未验证。本轮未发布、未推送、未创建提交。

## P20 搜索纵向布局与独立分页（2026-09-20）

- 搜索结果已改为艺术家、专辑、歌曲上下排列。专辑和歌曲各有分页器与页码；专辑翻页只改变 `albumOffset`，歌曲翻页只改变映射到协议 `songOffset` 的 `trackOffset`，另一页码保持不变。
- renderer、preload 类型、main 输入校验、LibraryService 和 OpenSubsonic 客户端共用扩展后的严格 schema。两个偏移量仍合并到一次公共 `search3`，避免慢服务器首屏请求翻倍；艺术家固定取 offset 0 的首批结果。
- failure-first 搜索面板 2 项按预期失败。Node.js 22.21.1 下相关 6 文件/57 项与独立分页 2 文件/7 项通过；lint、三组 typecheck、32 文件/194 项全量测试、生产构建和 Windows 源码 Electron 完整冒烟通过。根据真机截图，两个分页器与内容统一增加 20px 上间距；最新冒烟同时断言纵向顺序、两个分页间距不少于 20px、单页下一页禁用及 960×640 无横向溢出。启动样本 706 ms，20 轮切页内存增量 24,172 KiB、媒体请求增量 0。
- 2026-09-20 用户确认 `LIB-09` 真实大型音乐库人工复验通过；搜索纵向布局、专辑/歌曲独立分页、分页间距、末页状态及五类专辑歌曲数量记为 `PASS`。本结果不外推为未单独执行的平台或安装包结论。
- `LIB-08` / `SET-05` 的 Windows 真实服务复验已在 P19 记录为 `PASS`。本轮未发布、未推送、未创建提交。

## P21 系统托盘安全重启（2026-09-20）

- 用户确认 `PLAY-12` 真实格式矩阵为 `PASS`；随后 `LIB-08`、`SET-05` 与 `LIFE-06` 也完成 Windows 人工复验。
- Windows 托盘与 macOS 菜单栏共享菜单新增“重启 Sonavi”。点击后直接复用 `DesktopIntegrationController.requestRestart()`：只安排一次 `app.relaunch()`，然后进入既有 `app.quit()` / 暂停队列刷新 / 5 秒超时流程。未新增 IPC、renderer 权限、命令、路径或参数。
- failure-first 定向测试首先准确因缺少菜单项失败，实现后 1 文件/5 项通过。Node.js 22.21.1 下 lint、三组 typecheck、32 文件/194 项全量测试、生产构建与 Windows 源码 Electron 完整冒烟通过；冒烟启动样本 608 ms，20 轮切页内存增量 47,192 KiB，媒体请求增量 0。
- 首次使用 `electron-vite dev` 启动的预览在重启后出现空白；进程检查确认当时 5173 开发服务已退出，新 Electron 进程无法继续读取开发 renderer URL。该现象不属于打包加载路径。
- 改用已构建、不依赖 5173 的 `electron .` 入口后，用户确认 Windows 托盘重启后主界面正常显示与操作，真实听音正常；读取只发现一个 Sonavi Electron 主进程。Windows 当前构建入口记为 `PASS`，macOS Intel/arm64 菜单栏仍待各自实机验收。
- 用户进一步确认设置页取消/确认重启分支均通过，`LIFE-06` 在 Windows 记为 `PASS`。
- 用户最后确认 `LIB-02` / `LIB-07` 均为 `PASS`，两级来源链正确；并指出全程仍在收藏上下文时“返回艺术家详情”可能被误解为跳到顶级艺术家栏目。当前已将专辑详情按钮改为“返回艺术家专辑”，返回目标不变。failure-first 旧实现 2 项按预期失败；实现后定向 1 文件/11 项、lint、三组 typecheck、32 文件/194 项全量测试和生产构建通过。重启后用户目视确认当前测试未发现问题。
- Windows 当前源码人工矩阵仍为 37 PASS、0 FAIL、0 BLOCKED、0 NOT TESTED；该结果不外推到 macOS 或新安装包。
- 用户说明当前只有 Windows 与 macOS Intel 真机，并确认 macOS Intel 当前版本已试用、未发现问题；暂只把明确执行的用例记为 `PASS`，不把未逐项执行的完整矩阵自动通过。Apple Silicon arm64 因无实机保持“未验证”，不缩减产品支持范围。
- macOS Intel 菜单栏安全重启已由用户明确确认未发现问题：单实例、加密账号、暂停队列与主界面恢复通过，`LIFE-06` / F-07 在 macOS Intel 记为 `PASS`。
- 用户确认 Windows EXE（NSIS 安装程序）与 macOS x64 DMG 均能正常安装、启动、真实播放并卸载，账号/设置数据保留未发现问题。未提供本轮文件哈希或构建提交，因此该证据不外推为最新 `main` 安装包、签名/公证或完整桌面集成通过。
- 下一入口可补齐 Windows 安装/卸载细项与 macOS x64 图标/Dock 细项；P19 的搜索/收藏失败单请求证据可在慢服务再次复现时补取。arm64 继续依赖 CI 构建证据并等待未来实机运行验收。

## v0.1.0-rc.5 发布结果（2026-09-20）

- 用户明确授权发布 GitHub Pre-release；既有标签保持不变，新候选使用 `v0.1.0-rc.5`。
- `README.md` 已改为下载、功能、未签名安装提示、平台验证状态和文档入口；内部开发阶段与命令保留在 `docs/`，不再占据下载页主体。
- README 的界面预览使用 `docs/images/` 中的浅色歌单与深色专辑详情截图；内容来自受控 fixture，不含真实账号或服务器信息。
- 新增标准 MIT `LICENSE`，`package.json` 与 lockfile 的 license 字段同步为 `MIT`。
- 候选说明位于 `docs/RELEASE-NOTES-v0.1.0-rc.5.md`，明确三种目标安装包、人工证据、arm64 实机未验证及未签名/未公证风险。
- Node.js 22.19.0 下 lint、typecheck、32 文件/194 项测试、生产构建与 `validate-tag` 通过。本机重新安装 Electron 44.3.0 后，源码 E2E 仍在当前 Windows 桌面会话出现 renderer `Target crashed`；真实 Windows/macOS Intel 安装播放证据未发现对应问题。
- 标签 `v0.1.0-rc.5` 的 release run `35517541553` 在三个原生目标完整通过，并创建非草稿、非 Latest 的 Pre-release：`https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.5`。附件为三个安装包、三个 manifest 与 610 字节的 `SHA256SUMS.txt`，共七个。
- 同提交的 main run `35517517625` 中 Windows 与 macOS arm64 通过，macOS Intel 打包冒烟因测试时间竞态失败：测试在播放中的 4 秒 fixture 上读取预期标题后，曲目在断开确认期间自然前进；持久化文件正确记录动作发生时的最新索引。E2E 现先暂停并等待“继续播放”状态后再取快照；既有单元测试继续验证断开处理会暂停、保存且保存先于会话撤销，产品代码不变。
- 下一入口：等待测试稳定性修复的普通 CI；rc.5 已可作为明确标注未签名/未公证的测试版下载。macOS arm64 实机仍保持未验证。

## P22 应用单实例与重复启动唤醒（2026-09-21）

- 用户反馈 Windows 每次打开都会新建播放窗口。代码核对确认 main 未调用 `app.requestSingleInstanceLock()`，每次启动都会独立注册服务并创建 BrowserWindow/AudioEngine。
- 新增 `SingleInstanceController`：主实例在协议、IPC、服务和窗口初始化前持锁；后续进程取锁失败立即退出。`second-instance` 只调用既有 `DesktopIntegrationController.showWindow()`，因此最小化/隐藏窗口会被恢复并聚焦，不创建新窗口。
- 初始化期间的重复启动会合并为一次待处理唤醒；`will-quit` 移除监听器。未新增 preload/renderer API、命令行处理、服务端写入或凭据路径。
- failure-first 定向测试因模块不存在按预期失败；实现后 4 项通过。Node.js 22.19.0 下 lint、三组 typecheck、33 文件/198 项全量测试与生产构建通过。
- Windows 源码 Electron 完整冒烟通过：先隐藏原窗口，再从真实 Electron 可执行文件以相同 userData 启动第二进程；后续进程正常退出，主实例仍只有一个 BrowserWindow，且窗口 ID、webContents ID 与隐藏前一致并重新可见。启动样本 614 ms，20 轮切页内存增量 30,956 KiB、媒体请求增量 0。
- 修复提交为 `7a67f01`，已推送到 `main`；`v0.1.0-rc.5` 标签已更新到同一提交。release run `35553393327` 的 Windows x64、macOS Intel x64、macOS arm64 release gate 与发布 job 全部通过，main run `35553362610` 也三平台通过。
- 既有 rc.5 Pre-release 已在 2026-09-21 10:20（Asia/Shanghai）完成附件替换：三个安装包、三个 manifest 与 `SHA256SUMS.txt` 共七个。自动包内冒烟通过不等于 macOS 重复启动实机验证；Windows/macOS 新包人工安装与双启动仍未执行。

## P23 服务器管理（2026-09-21）

- `CredentialStore` 已从单账号 v1 扩展为最多 20 个 profile 的 v2；旧文件在 v2 原子落盘成功后迁移删除，每项密码仍独立使用 `safeStorage`，列表输出不含密码或密文。
- main/preload/renderer 增加固定的列表、按 UUID 连接和删除方法。管理页支持添加、更新凭据、切换和删除非当前账号；连接页可直接选择已保存账号，密码框始终为空。
- 切换先探测目标连接；失败保留当前会话，成功后才设为默认，并清理旧搜索、查询、媒体请求、句柄与播放器状态。断开仍保留 profile，忘记账号只删除当前 profile。
- failure-first 存储测试在旧实现上按预期失败；最终 `npm run lint`、三组 typecheck、35 文件/204 项 Vitest、生产构建均通过。新增外壳用例确认进入添加表单不会先断开当前会话，并可取消返回。
- Windows 源码 Electron 完整冒烟通过：在隔离 userData 中添加同地址第二账号、切换回首账号、删除非当前账号，随后继续通过音乐库、播放、队列、歌词、收藏/歌单、网络诊断、单实例、凭据恢复/删除与 safeStorage 往返。最终启动样本 569 ms，20 轮切页内存增量 38,860 KiB、媒体请求增量 0。
- E2E 首轮在受限沙箱内因 GPU 子进程无法启动而失败，获准在沙箱外运行后正常；业务流程首次运行又暴露 AlertDialog 关闭事件先清空删除候选项，已将确认回调改为 capture 阶段触发，并用组件与 Electron 测试复验。
- 功能提交 `c7423b5` 已推送；`v0.1.0-rc.5` 已更新到该提交。真实多服务器完整人工矩阵和凭据更新仍需按 `SET-06` 补齐，不得在反馈或截图中记录真实服务器与账号。

## P24 深色模式歌词高亮对比度（2026-09-21）

- 用户在当前 Windows 测试中反馈深色模式的同步歌词高亮不清晰。根因是 `.lyrics-lines.synced li.active` 使用 `--sonavi-accent-subtle`；深色值 `#4a3622` 在歌词面板 `#272a24` 上仅约 1.28:1。
- 高亮文字已改用 `--sonavi-accent`；深色值 `#d18a43` 与面板对比度约 5.15:1，字重仍为 650。未改歌词数据、时间同步、自动居中或 AudioEngine。
- failure-first 测试先稳定得到旧变量；修复后定向 2 文件/11 项、lint、三组 typecheck、35 文件/205 项全量测试和生产构建通过。测试同时门禁高亮变量和深色对比度不低于 4.5:1。
- 用户重启当前 Windows 源码构建后确认未发现问题。改动已包含在 `c7423b5` 和新 rc.5 三目标包中；macOS 深色真实歌词仍未单独人工验证。

## P25 服务器切换二次确认（2026-09-21）

- 用户要求服务器切换增加二次确认。管理页现在先保存目标 profile 摘要并打开 AlertDialog；取消/关闭只清空候选项，确认后才向应用外壳发出 profile ID。
- 确认文案明确成功后会停止当前播放并加载目标服务器，连接失败保留当前会话。既有 main/preload 契约、安全切换顺序和凭据边界没有变化。
- failure-first 测试先证明旧按钮会立即 emit；实现后同一用例覆盖取消不 emit、确认只 emit 目标 UUID。最终 lint、三组 typecheck、35 文件/205 项测试、生产构建及 Windows Electron 完整冒烟通过。
- 最终冒烟实际点击“确认切换”，随后继续完成音乐库、播放、网络、单实例与凭据恢复/删除流程；启动样本 546 ms，20 轮切页内存增量 37,040 KiB、媒体请求增量 0。
- 用户在当前 Windows 真实服务器上确认未发现问题。功能已随 `c7423b5` 推送并进入新 rc.5；macOS 切换确认仍未单独人工验证。

## v0.1.0-rc.5 服务器管理重打结果（2026-09-21）

- 功能提交：`c7423b5 feat(connection): add secure server management`，已推送到 `main`；标签 `v0.1.0-rc.5` 已更新到该提交。
- main run `35577259996` 完成且成功；release run `35577304234` 的 Windows x64、macOS Intel x64、macOS arm64 release gate 与 `Create GitHub Pre-release` 全部成功。
- rc.5 Release 仍是非草稿、非 Latest 的 Pre-release；三个安装包、三个 manifest 与 610 字节 `SHA256SUMS.txt` 共七个附件已于 2026-09-21 16:27（Asia/Shanghai）完成替换。
- Release：`https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.5`。自动构建和包内冒烟不替代 macOS 两架构的本轮人工服务器管理与歌词目视验收。

## P26 音乐库导航、内嵌搜索与艺术家分页（2026-09-25）

- 导航现为“音乐、专辑、艺术家、收藏、歌单、服务器、设置”。首页与独立搜索页及其状态已删除；连接成功、凭据恢复和重新连接均默认进入专辑。
- 新增 `MusicPanel.vue`：空查询使用公共 `search3` 的歌曲窗口按 30 首分页浏览，非空查询在同页搜索；播放、追加队列与收藏沿用既有共享行为。
- 专辑页空查询继续使用 `getAlbumList2(alphabeticalByName)` 每页 30 张，提交关键词后只请求 `search3` 专辑结果。艺术家页改为 `search3` 空查询每页 50 位，提交关键词后同页分页搜索；详情仍走 `getArtist`，来源详情链与收藏来源链未拆分。
- 搜索共享契约现为 artist/album/track 三组独立 offset/count 与三组下一偏移/`hasMore`。main/preload/renderer 均继续做运行时校验和 requestId/AbortSignal 取消；未引入私有 Navidrome API、任意 URL、凭据下放或服务器写入。
- failure-first 应用外壳用例先准确暴露旧“首页/搜索”导航；合并 rc.5 基线后的最终自动闸门结果见 `docs/TEST-REPORT.md`。
- 首轮 E2E 运行暴露三处测试仍假定旧导航/详情状态或 `newest` 诊断上下文；均按新产品语义修正测试定位，没有放宽产品断言。沙箱内 Electron 无法启动，获准使用本机桌面环境后通过。
- 分页器在服务器返回空的后继页时继续显示可用的“上一页”，避免满页启发式多开放一页后无法返回；定向回归覆盖该边界。
- 未验证：真实 Navidrome/OpenSubsonic 的空查询兼容性和大型库多页边界、Windows 11 x64、macOS Intel 人工界面、macOS arm64、新安装包及物理听音；自动发布证据见后文 rc.6 发布结果。
- 下一入口：在真实大库分别验证音乐/专辑/艺术家首末页、搜索后翻页与清空恢复；随后执行 Windows 11 x64、macOS Intel x64、macOS arm64 的导航、布局和请求诊断矩阵。

## P27 艺术家自然滚动与搜索条吸顶（2026-09-25）

- 艺术家列表不再把内容压进 480px 内部滚动区，也不再给工作区添加 `overflow: hidden`。每页最多 50 位艺术家由 `ArtistList.vue` 完整渲染，页面只保留工作区这一层纵向滚动。
- App 删除独立艺术家列表滚动状态，继续使用既有工作区栏目/详情键保存与恢复位置；艺术家分页后滚回搜索条区域。
- 音乐、专辑和艺术家搜索表单共用 `search-form-sticky`：顶部 12px、层级 20、结果下间距 32px。专辑首行内容不再紧贴搜索卡片。
- failure-first 样式断言先准确发现旧 `.workspace-artists-list`；合并 rc.5 基线后 lint、三组 typecheck、35 文件/205 项全量测试、生产构建与 Electron 冒烟全部通过。冒烟启动样本 1,290 ms，20 轮切页内存增量 55,212 KiB，媒体请求增量 0。
- Electron 几何检查验证工作区为 `overflow-y:auto`、艺术家列表为 `overflow-y:visible`、搜索条为 `position:sticky; top:12px`，专辑搜索条与首行内容间距不少于 32px。
- 未验证：当前真实账号页面的完整 50 项艺术家页、Windows 11 x64、macOS arm64 和新安装包人工复验；自动发布证据见后文 rc.6 发布结果。

## v0.1.0-rc.6 发布准备（2026-09-25）

- 用户已对当前 macOS Intel 源码构建执行人工试用，未发现新问题，并明确授权提交、推送与发布新测试包。
- 功能提交为 `eab275b feat(library): add paged browsing and embedded search`；发布准备将版本推进到 `0.1.0-rc.6`，候选说明位于 `docs/RELEASE-NOTES-v0.1.0-rc.6.md`。
- 本地 Node.js 22.19.0 下 lint、三组 typecheck、35 文件/205 项测试、生产构建和 macOS Intel Electron 冒烟通过；标签校验、远程三平台 CI、release gate 与附件校验待后续补记。

## v0.1.0-rc.6 发布结果（2026-09-25）

- 发布提交：`57f1adf chore(release): prepare v0.1.0-rc.6`；标签 `v0.1.0-rc.6` 指向该提交且已推送。
- 普通 CI run `36140065564` 成功；release run `36141089881` 的 Windows x64、macOS Intel x64、macOS arm64 release gate 与 `Create GitHub Pre-release` 全部成功。
- Release 为非草稿 Pre-release 且不是 Latest；三个安装包、三个 manifest 与 610 字节 `SHA256SUMS.txt` 共七个附件齐全。
- Release：`https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.6`。自动 runner 证据不外推为 Windows/macOS 新安装包的完整人工验收，arm64 真机仍未验证。
- 发布后发现 README 仍列出 rc.5 文件名；现已将下载入口直指 rc.6 Release，三个文件名更新为 rc.6，并将旧“首页”功能摘要改为音乐/专辑/艺术家页内搜索与分页。既有 rc.6 标签与已校验附件不改写。

## 安装包体积与 P28 locale 裁剪（2026-09-26）

- 当前生产输出 `out/` 约 2.1 MiB，现有本地产物的 `app.asar` 约 1.9～2.0 MiB；构建期 `node_modules`、源码与 source map 已按 P10 边界排除，因此继续压缩 Vue/TypeScript 业务代码不会显著改变百 MiB 级安装包。
- 本地历史产物只用于体积归因，不冒充 rc.6 发布附件实测：Windows x64 NSIS 约 108 MiB、解包目录约 370 MiB，其中主可执行文件约 235 MiB、Electron locales 约 48 MiB；macOS x64 DMG 约 129 MiB、应用约 295 MiB，其中 Electron Framework 约 289 MiB、locale 目录约 49 MiB。Electron/Chromium 运行时是主要体积来源。
- P28 已配置按平台裁剪 Electron locale：Windows 保留 `zh-CN` / `en-US`，macOS 按 Electron 上游目录名保留 `zh_CN` / `en-US`。首次使用 `zh-CN` 验证 macOS 目录包时只留下英文，检查 electron-builder 26.15.3 的实际匹配逻辑后修正为 `zh_CN`，重打结果同时且只包含 `en.lproj` 与 `zh_CN.lproj`。
- 当前 macOS Intel 未签名目录包为约 259.6 MiB，Electron Framework 约 254.2 MiB；相对本轮调查使用的历史约 295 MiB 应用样本减少约 35 MiB。该比较只用于本机解包体积归因，不冒充 DMG 下载体积或 Windows/macOS arm64 原生产物测量。
- `compression: maximum` 不是主要方案；当前 electron-builder 26.15.3 的配置说明明确表示它通常没有明显体积差异，只会增加构建时间。删除 Chromium、FFmpeg、SwiftShader、DirectX 或许可文件可能破坏音频、GPU 回退、Windows/macOS 兼容性或许可合规，不应作为常规优化。
- P28 自动证据：Node.js 22.19.0 下 lint、三组 typecheck、36 文件/214 项测试和生产构建通过；macOS Intel 源码 Electron 完整冒烟及裁剪后目录包完整冒烟通过。目录包未签名、未公证，只作本地验证。
- 2026-09-28 真机试用发现语言保存后选择框已选项仍显示旧语言，需再次点击才刷新；第一次修复只覆盖语言框，复测截图确认关闭行为和外观框仍为中文。根因是 Reka `SelectValue` 缓存选项文本；当前已统一让关闭行为、外观、语言、播放模式、码率、代理模式和歌词版本从响应式选项直接渲染，并以组件回归断言全部设置选择框无需二次交互即可更新。
- 同轮收藏按钮按用户最终复核区分：歌曲使用心形图标（空心未收藏、琥珀色实心已收藏），艺术家和专辑保持文字按钮；全部保留带实体名称的中英文 `aria-label`、`aria-pressed`、禁用态和既有服务器同步逻辑。
- 同轮将“返回专辑 / 返回艺术家 / 返回艺术家专辑 / 返回收藏 / 返回歌单”等可见文案统一为“返回”（英文 `Back`）；删除 renderer 间只承载显示差异的 `backLabel` 参数，但不改变来源状态、逐级导航、栏目高亮或滚动恢复。
- P29 按用户最终复核调整后的本地闸门：Node.js 22.19.0 下 lint、三组 typecheck、36 文件/214 项测试、生产构建和 `git diff --check` 全部通过；当前应用已用该构建重启供人工复验。
- 下一入口：分别在 Windows x64、macOS x64、macOS arm64 原生 release gate 中重打并记录安装包、解包目录、ASAR 与 locale 体积；在中文/英文系统验证设置切换、重启恢复、原生菜单/对话框、播放与安装卸载。当前 Windows 实际 locale 目录、DMG/NSIS 下载体积、macOS arm64 运行和全部人工语言检查均为“未验证”。

## v0.1.0-rc.7 发布准备（2026-09-28）

- 用户明确授权发布三平台 GitHub Pre-release；版本、README 下载入口和候选说明已推进到 `0.1.0-rc.7`，仍明确标注未签名、未公证、非 Latest 与 arm64 无实机证据。
- 本地 Node.js 22.19.0 闸门已通过：标签校验、lint、三组 typecheck、36 文件/214 项测试、生产构建、0 漏洞依赖审计与源码 Electron 完整冒烟。
- 冒烟首次发现统一返回文案后 E2E 仍定位“返回专辑/返回歌单”，第二次发现歌曲心形按钮后仍定位可见“取消收藏”；两处均改为新 UI 的精确角色/无障碍名称，最终完整冒烟通过，未放宽产品断言。
- 下一入口：提交并推送发布准备，确认普通 CI 后创建并推送 `v0.1.0-rc.7` 标签；发布工作流必须在三个原生目标全部通过后才创建七附件 Pre-release。

## v0.1.0-rc.7 发布结果（2026-09-28）

- 发布提交：`06b6633 chore(release): prepare v0.1.0-rc.7`；注释标签 `v0.1.0-rc.7` 指向该提交并已推送。
- 普通 CI run `36370263980` 成功；release run `36371164416` 的 Windows x64、macOS Intel x64、macOS arm64 release gate 与 `Create GitHub Pre-release` 全部成功。
- Release 为非草稿 Pre-release 且不是 Latest（`/releases/latest` 返回 404）；三个安装包、三个 manifest 与 610 字节 `SHA256SUMS.txt` 共七个附件齐全。
- 回读核验：`SHA256SUMS.txt` 6 行，与三个 manifest 内的 `sha256` 逐一一致；Windows x64 NSIS 104,159,547 字节、macOS Intel x64 DMG 122,848,377 字节、macOS arm64 DMG 118,591,114 字节（相对 rc.6 的 Windows 112,829,469 字节缩减与 P28 locale 裁剪一致）。
- Release：`https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.7`。自动 runner 证据不外推为 Windows/macOS 新安装包的完整人工验收，arm64 真机仍未验证。

## P31 检查更新与启动开关（2026-10-07）

- 设置页新增当前版本、手动检查按钮和启动时检查开关。开关与桌面偏好一起保存，默认启用；旧 v1 状态无此字段时补默认值，窗口、语言、音量和暂停队列保留。启动后台检查失败静默，手动检查显示失败状态。
- main 通过默认 Electron Session 的固定 Sonavi GitHub Releases 端点查询，候选版比较候选/正式版、正式版只比较正式版。IPC 仅返回受校验的状态/版本；发布页入口是 main 固定 URL。未新增自动下载、安装或运行远端文件能力。
- Node.js 22.19.0 下 lint、typecheck、37 文件/219 项测试、生产构建和 macOS Intel 源码 Electron 冒烟通过。沙箱内 Electron 启动失败，桌面会话重跑通过。构建只有既有 Zod 注释提示。
- 下一入口：在联网的后续安装包人工检查“已是最新/发现新版本/网络失败/关闭启动检查”和发布页跳转；分别在 Windows 11 x64、macOS Intel x64、macOS arm64 原生包复验。真实 GitHub 请求成功与三目标新包均未验证；未推送或发布。

## P32 设置页七个分组标题统一（2026-10-07）

- 用户指定全部使用 `fieldset/legend`。已将检查更新、连接诊断、封面缓存、应用恢复四个区域改成与桌面行为、播放策略、网络代理相同的边框标题方式，表单与按钮行为未变。
- Electron 冒烟新增七个分组的结构和几何检查：每组直接含 `legend`，标题相对边框的顶部、左侧偏移差均不超过 4px；本机 macOS Intel 完整冒烟通过。lint、typecheck、37 文件/219 项测试和生产构建通过。
- 下一入口：用户在重新启动的开发版目视复验设置页七个分组；Windows 11 x64、macOS arm64 及新安装包未验证。当前改动未推送或发布。

## P31 检查更新说明文案精简（2026-10-07）

- 此步曾将说明精简为“当前版本：v{version}。发现新版本后，可前往发布页下载安装。”；P33 加入直接下载按钮后，当前界面改为只显示“当前版本：v{version}”，英文词条同步。
- Node.js 22.19.0 下 lint、2 文件/7 项定向测试和包含三组 typecheck 的生产构建通过；开发版热更新可直接复看。未推送或发布。

## P33 对应系统安装包直接下载入口（2026-10-07）

- 有新版本且公开 Release 已上传当前系统安装包时，设置页显示“下载当前系统安装包”；点击后默认浏览器打开 main 构造的固定 GitHub 附件 URL。对应附件缺失/未上传时保留“查看发布页”。不自动安装或执行下载文件。
- main 只根据 Windows x64、macOS Intel x64、macOS arm64 固定命名与附件状态开放无参数下载 IPC；renderer 不接收远端 URL。启动提示按附件是否可下载分支展示。
- lint、typecheck、37 文件/220 项测试、生产构建和 macOS Intel 源码 Electron 冒烟通过。当前 rc.7 没有可触发的新版本，未执行真实安装包下载/哈希/升级；下一入口是在后续候选版分别进行三个原生目标的下载与安装实测。未推送或发布。

## P34 更新安装包下载进度（历史方案，已由 P36 取代，2026-10-07）

- P33 的系统浏览器下载已改为系统保存对话框加应用内流式下载。main 沿用已验证的固定仓库与平台附件选择，通过默认 Electron Session 下载到同目录临时文件，完整结束后改名；拒绝非 HTTPS GitHub 附件响应、超过 4 GiB 或内容长度不符的文件。renderer 经受限 preload 只接收字节进度，已知总大小显示百分比，否则显示已接收 MB；完成显示保存位置，取消和失败有明确状态，不执行安装包。
- macOS Intel x64、NVM Node.js 22.19.0：`npm run lint`、`npm run typecheck`、`npm run test`（38 文件/225 项）、`npm run build`、`git diff --check` 均通过；`node tests/e2e/electron-smoke.mjs` 在桌面会话完整通过，确认 sandbox preload 可加载且新订阅方法存在。构建仅有既有 Zod PURE 注释提示。
- 当前 rc.7 无更高版本可触发真实下载，实际 GitHub 文件传输、哈希与安装未验证；Windows 11 x64、macOS arm64 和三目标新安装包未验证。下一入口是在后续候选版逐个平台检查进度、完整文件和人工升级。未提交、推送或发布。

## P35 自动下载安装与重启（历史方案，已由 P36 取代，2026-10-07）

- P33/P34 的手动保存能力已被用户的新要求替换。当前检查流程选定固定 GitHub 标签后，已签名包由 `electron-updater` 自动下载，设置页订阅字节进度；完成后先保存暂停队列，再安装并重启。更新器缓存路径受 `sonavi-updater/pending` 限制，目标版本成功启动后仅清理对应载荷和 `update-info.json`。
- `electron-builder.yml` 新增 GitHub 更新配置与 macOS ZIP；发布工作流分别上传两个 macOS 清单，发布 job 验证附件大小/SHA-512 后合并 `latest-mac.yml`。三个原生 package gate 已改为要求正式签名，因此缺少受保护证书配置时后续标签发布会停在验证阶段。Windows 包还必须含 `publisherName` 供下载后签名验证。
- 本机 macOS Intel 已通过 lint、typecheck、38 文件/223 项测试、源码 Electron 冒烟、未签名 DMG+ZIP 构建、包验证与包内冒烟。ASAR 4,462,673 字节；包内自动更新器依赖可加载。依赖审计高危 0 项，中危 8 项。具体命令和文件哈希见 `docs/TEST-REPORT.md`。
- 下一入口：在正式签名/公证的后续候选上，分别于 Windows 11 x64、macOS Intel x64、macOS arm64 原生目标验证实际检查、下载进度、完整安装、自动重启、队列/凭据恢复和更新缓存清理。现有公开 rc.7 未签名且无元数据，不能自举为自动更新；本轮未提交、推送或发布。

### 2026-10-09 复核

- 运行时增加更新清单固定文件名、大小和 SHA-512 字段校验；macOS 仅在双架构 ZIP/DMG 均已上传时报告可自动安装。成功路径测试覆盖自动下载、清理标记和队列准备后调用安装；恶意 URL、缺失架构和错误校验字段会拒绝。
- macOS 更新器会另存 `sonavi-updater/update.zip` 副本；新版本启动时与 `pending` 中本次载荷一起定向清理。全量测试 38 文件/225 项通过；重新打出的 macOS x64 未签名 DMG+ZIP 包验证及包内 Electron 冒烟通过。DMG SHA-256、ASAR 等最终证据见 `docs/TEST-REPORT.md`。

## P36 恢复浏览器下载与 RC 检测（2026-10-09，当前方案）

- 用户取消了 P34/P35 的应用内下载和自动安装要求。当前版本在启动自动检查开关启用时读取公开 Releases 列表；`0.1.0-rc.7` 可发现更高 RC 或正式版，不因本机未签名而跳过。正式版不提示 RC。检查结果留在共享 Pinia 状态，打开设置页即可操作。
- 设置页显示可用新版本；仅当当前系统的 EXE/DMG 已上传时显示“下载当前系统安装包”。点击后 main 以固定仓库、校验过的标签和固定文件名构造 GitHub URL，由系统浏览器负责下载；否则提供发布页。应用不保存或执行下载文件。
- 本机 NVM Node.js 22.19.0 的 lint、typecheck、37 文件/221 项测试和生产构建通过。Electron 冒烟与最终差异检查结果见 `docs/TEST-REPORT.md` 的 P36 记录。
- 下一入口：发布下一 RC 后在三个目标的原生包中分别验证启动提示、浏览器下载、安装及升级后数据恢复。Windows 11 x64、macOS arm64 实机和真实新版本下载本轮未验证。未提交、推送或发布。

## 下一 RC README 准备（2026-10-09）

- 用户要求更新 README，为新 RC 做准备。已同步中英文功能摘要，增加更新检查、浏览器下载与设置页分组变化，并区分已发布 rc.7 包和下一 RC 待发布功能。
- 当前 `package.json` 仍为 `0.1.0-rc.7`，README 的三个下载文件名与该版本一致；发布时需一并推进版本、下载入口与对应 Release notes，避免指向尚不存在的附件。
- 本轮仅改文档，7 个本地链接、3 个安装包名称、版本一致性和 `git diff --check` 通过。未重跑产品 lint/typecheck/test/build 或实机验收；产品证据沿用上方 P36 记录。
- 下一入口：确定新 RC 版本后执行 `docs/RELEASE-CHECKLIST.md` 的完整发布准备与三目标原生闸门，再进行真实浏览器下载、安装及升级后数据恢复验证。本次未创建提交、推送或发布。

## v0.1.0-rc.8 发布准备（2026-10-09）

- 用户明确授权提交、推送与发布下一 RC；版本已推进到 `0.1.0-rc.8`，对应说明为 `docs/RELEASE-NOTES-v0.1.0-rc.8.md`，README 下载入口与文件名同步。
- 本轮交付 P31/P32/P36 的更新检查、系统浏览器下载及设置页分组。已发布 rc.7 不含更新检查，首次升级需手动下载；当前开发源码此前使用 rc.7 版本号的模拟检查证据不能外推为旧公开安装包能力。
- 发布前审计新增 3 项高危，通过兼容范围更新传递依赖修复；余 8 项中危构建工具链依赖。Electron 44.3.0 从干净依赖首次加载时发生并发安装冲突，两套 CI 均加串行安装步骤，见 D045。
- 最终本地锁文件重装、标签校验、lint、三组 typecheck、37 文件/221 项测试、生产构建和源码 Electron 冒烟通过；启动样本 2,106 ms，20 轮切页内存增量 53,720 KiB、媒体请求增量 1。
- 下一入口：提交并推送 `main`，等待普通三目标 CI 成功，再推送候选标签；release gate 全部通过后核验 Pre-release、三个安装包、三个 manifest 与 SHA-256 清单并补记发布结果。正式签名、公证与本轮三目标人工升级验收仍未验证。

## v0.1.0-rc.8 发布结果（2026-10-09）

- 发布准备提交 `51741ff305d1801d77acdb0f54939b2fda71c289` 已推送到 `main`；注释标签 `v0.1.0-rc.8` 指向该提交，远端回读一致，未改写旧标签。
- 普通 CI run `37945719441` 三目标全部成功；release run `37946663432` 的 Windows x64、macOS Intel x64、macOS arm64 release gate 与 `Create GitHub Pre-release` 全部成功。
- Release 于 2026-10-09 22:53:43（Asia/Shanghai）发布，为非草稿 Pre-release，非 Latest（`/releases/latest` 返回 404）：[v0.1.0-rc.8](https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.8)。
- 七附件齐全：三个安装包、三个 manifest 与 610 字节 `SHA256SUMS.txt`。回读校验清单 6 行、manifest 内容及 GitHub 附件 digest 全部一致；Windows EXE 104,162,073 字节、Intel DMG 122,848,181 字节、arm64 DMG 118,598,015 字节。
- Windows 与 Intel 包签名状态为 `unsigned`，arm64 为 `ad-hoc`；macOS 未公证。自动 runner 证据不外推为人工安装或升级完成。
- 下一入口：先从 Release 手动将已发布 rc.7 升到 rc.8，再在后续更高版本上分别验证三目标的启动提示、浏览器下载、人工升级及凭据/设置/暂停队列恢复。Windows/macOS arm64 本轮实机、arm64 物理听音、正式签名/公证仍未验证。

## LINUX DO 宣传准备研究（2026-10-09）

- 用户咨询宣传前需要做什么。本轮计划为核对产品与发布证据、查询社区现行规则、整理准备清单；只记录研究结果，不代为发帖、修改公开仓库或发布安装包。
- 本地 README、MIT LICENSE、rc.8 发布说明及测试报告已有源码、三目标下载、两张脱敏截图和验证边界。适合先招募已有 Navidrome/Subsonic 服务的用户试用；说明需自备服务器与音乐库，当前为 Pre-release，Linux 不在首版目标中。rc.8 三目标 CI 通过不等于人工安装、升级或听音验收。
- 规则来源：[社区准则](https://linux.do/guidelines)（页面版本 `2608252340`）、[开源推广公告](https://linux.do/t/topic/1776670)。开源推广要求完整开源、链接认可社区、携带开源推广标签并使用声明模板，模板各项需如实满足；原则上账号每周不超过一帖，禁止社群引流。研究时 README 尚未包含 LINUX DO 友链；后续用户已明确授权添加并推送，见下方记录。
- 准则的开源推广细则禁止直接复制 README 与 AI 生成、润色文案；公告模板仍有 AI 截图条目，发帖时应重新核对最新准则和编辑器模板，建议用户本人撰写正文。本记录是内部准备依据。
- 建议准备：简明首次连接指南、实际功能演示、未签名/未公证说明、当前平台验证状态、反馈字段（系统/架构、客户端与服务器版本、复现步骤、脱敏诊断），优先完成当前安装包下载与升级实测。
- 本轮公开 GitHub 页面通过浏览工具回读失败；rc.8 状态依据本地既有发布核验记录，不声称本轮重新下载或验证附件。仅修改知识文档，执行 `git diff --check`；未重跑产品测试。

## README 社区友链（2026-10-09）

- 用户明确授权在 README 添加 LINUX DO 友链并推送。计划：增加友链与社区认可说明，核对 Markdown 和差异，再提交并推送 `main`。
- README 新增“友链”章节，链接固定为 `https://linux.do/`，明确 Sonavi 认可并支持该社区；不暗示官方合作或背书。
- 本轮仅修改 README 与宣传准备知识记录；执行 `git diff --check` 和内容核对，不重跑产品测试，不扩大既有实机验证范围。

## Tauri v2 + Rust 原生音频引擎轻量重构（2026-12-27）

- 分支：`refactor/tauri-rust`（保留 `main` 分支 Electron `0.1.0-rc.8` 原样可随时回退）；未创建提交、未推送、未发布。架构决定已记入 `docs/DECISIONS.md`（D046）。
- 核心落地：
  - `src-tauri/`：完整实现 Tauri v2 Rust 后端（系统原生密钥库凭据 `credentials.rs`、OpenSubsonic 协议客户端 `opensubsonic.rs`、统一代理与策略 `network.rs`、schema v5 脱敏诊断 `diagnostics.rs`、AES-GCM 媒体句柄 `media_handles.rs`、账号隔离 128 MiB LRU 封面缓存与全局 6 并发 `sonavi-media` 自定义协议 `cover.rs`、音乐库与可取消搜索 `library.rs`、桌面偏好/窗口/暂停队列持久化 `desktop_state.rs`、版本更新检查 `update_check.rs`）。
  - `src-tauri/src/audio/`：实现有界分块流式 HTTP Reader（128 KiB 分块 + 固定 256 KiB 头缓存 + 约 3 MiB 滑动 LRU 窗口，严禁整首读入内存）、`symphonia` 解码 + 重采样 + `cpal` 音频输出、唯一 Rust 队列与状态机、30 秒缓冲看门狗、1 次自动恢复、MP3 兼容回退、`transcodeOffset` seek 以及后台 Scrobble 上报。
  - `src-tauri/src/platform/`：实现单实例、托盘/菜单栏（显示、播控、安全重启、真正退出）、**关窗真正销毁 WebView 释放内存而 Rust 持续后台播放**、Dock/托盘点击重建窗口瞬时水合、`souvlaki` 系统媒体控制与休眠监听。
  - 前端复用：`src/renderer/src/bridge/tauri-bridge.ts` 实现 `window.sonavi` + `nativePlayer`，`usePlayerStore` 与桌面/上报/缓冲 composable 在 Tauri 环境下无缝对接 Rust 后端，原有 37 组 Vitest 测试全部兼容。
- 实测对比（macOS 13.7.8 Intel x64）：`.app` 体积从 **249 MB → 8.74 MiB（-96.5%）**；前台启动 4 秒总 RSS 从 **354.3 MiB → 152.3 MiB（-57.0%）**，关窗后 WebKit 子进程销毁仅留 Rust 主进程。
- 未验证与下一入口：本机人工连接真实 Navidrome 验证 FLAC/MP3/AAC/转码听音与关窗后台播放/重开水合，再在 Windows 11 x64 与 macOS arm64 实机/CI 完成跨平台验证；确认无误后再决定是否提交或合并。

## `search3` 快速分页与分块预取优化（2026-12-27）

- 决定（D047）：按用户最终确认不做全量曲库同步，仅针对支持空查询内存快照分页的标准 `search3` 接口做轻量流式优化，不硬编码任何服务器地址、不落盘曲库索引。
- 变更摘要：
  - 共享契约（`src/shared/library-schema.ts`）：`search3` 的 `artistCount` / `albumCount` / `trackCount` 上限从 50 放宽到 500。
  - Electron 与 Tauri Rust 后端（`src/main/services/opensubsonic/client.ts`、`src/main/services/library-service.ts`、`src-tauri/src/opensubsonic.rs`、`src-tauri/src/library.rs`、`src-tauri/src/network.rs`）：`nextOffset` 改为累加实际返回数量；`search3` 单次请求总数 > 50 时使用 8 MiB 响应上限与 25 秒超时；Rust `reqwest` 连接池设 `pool_max_idle_per_host(16)`。
  - 前端音乐页（`src/renderer/src/components/MusicPanel.vue`）：空查询浏览改为 `useInfiniteQuery` 按 500 首拉块、每页 30 首本地切片瞬时翻页，临近块尾（剩余 ≤ 2 页）时按实际 `trackNextOffset` 自动静默预取，直到服务端返回空列表或触发重复页保护；关键词搜索保持显式提交 30 首分页。
- 验证：macOS 13.7.8 Intel x64、NVM Node.js v22.19.0 下 `npm run lint`、`npm run typecheck`、`npm test`（38 文件/226 项）、`npm run build`、`npm run build:renderer` 与 `cargo test`（15 项 Rust 单测 + 1 项本地 HTTP `search3` 500 首分块与 Symphonia 集成测试）全部通过；详细记录见 `docs/TEST-REPORT.md`。
- 未验证与下一入口：真实大曲库 OpenSubsonic 服务器的 500 首分块翻页与预取体验、Electron E2E 桌面冒烟、Windows 11 x64 与 macOS arm64 实机验证（均标为未验证）；本轮未创建提交、未推送、未发布。

## EchoBox 风格全站 UI 重做（2026-12-27）

- 方向确认：借鉴 **EchoBox Music** 的苹果原生克制布局、排版与组件质感，保留 Sonavi 暖石色画布与琥珀色强调（浅色 / 深色双主题），全站重做前端界面，同时同步更新 `docs/DESIGN-MAP.md`。
- 核心变更：
  - 设计系统与基础控件：`src/renderer/src/styles/tokens.css` 精调暖石/深曜石与焦糖琥珀色板并补齐层级阴影与细边框变量；`Button`、`Input`、`Select`、`Slider`、`AlertDialog` 等项目持有 shadcn-vue 源码统一升级为精致圆角、微阴影与平滑过渡。
  - 外壳与播放栏：`src/renderer/src/App.vue` 重构侧边栏为“资料库 / 系统”分组导航 + `@lucide/vue` 线性图标 + 温润琥珀选中态（`src/shared/localization.ts` 同步补齐中英文词条）；`src/renderer/src/components/PlayerBar.vue` 与 `src/renderer/src/styles/base.css` 重构为 84px 播放栏，居中排布 36px 圆形主播放按钮与宽敞进度条（严格居中 ≤ 1px），升级队列与同步歌词浮层排版。
  - 全站页面：`LibraryPanel.vue`、`MusicPanel.vue`、`ArtistsPanel.vue`、`ArtistList.vue`、`FavoritesPanel.vue`、`PlaylistsPanel.vue`、`ConnectPanel.vue`、`ServerManagementPanel.vue`、`SettingsPanel.vue` 统一升级为自适应 `1240px` 画布、无重边框画廊专辑卡片、带图标悬浮吸顶搜索条、柔和分割曲目表、现代歌单卡片与原生设置分组节奏。
- 验证：macOS 13.7.8 Intel x64、NVM Node.js v22.19.0 下 `npm run lint`、`npm run typecheck`、`npm test`（38 文件/226 项）、`npm run build`、`npm run build:renderer` 全部通过；Electron 源码 E2E 冒烟（`node tests/e2e/electron-smoke.mjs`）一次通过并目视验收了浅色/深色/歌词/设置四张真实截图（微调后复跑了全量单测与双构建）。
- 未验证与下一入口：在本机启动开发预览或 Tauri/Electron 打包版人工浏览真实音乐库封面墙，确认视觉与细节是否满意；Windows 11 x64 与 macOS arm64 实机渲染验收仍为**未验证**。本轮未创建提交、未推送、未发布。

## 移除 Electron 遗留并替换到本地 `main` 分支（2026-12-27）

- 决策：D048，彻底移除所有 Electron 宿主代码、依赖（284 个包）、配置、旧 E2E 与主进程旧单测，仓库完全切换为纯 **Tauri v2 + Rust + Vue 3** 工程；`.github/workflows/ci.yml` 切换为监听 `main` 分支的三目标 Tauri CI，同时更新 `AGENTS.md` 边界描述。
- 验证：macOS 13.7.8 Intel x64 下 `npm run lint`、`npm run typecheck`、`npm test`（20 文件/106 项）、`npm run build` 与 `cargo test`（15 项 Rust 单测 + 1 项 HTTP/Symphonia 集成测试）全部通过，`src/`、`tests/`、`package.json`、`.github/` 零 Electron 引用。
- 分支状态：按用户要求依次提交 EchoBox 风格 UI 重做与 Electron 清理，并将 `refactor/tauri-rust` 快进合并到本地 `main` 分支（**未推送到远端**）。
- 下一入口：在本地 `main` 运行 `npm run dev`（即 `tauri dev`）实机体验新 UI 与 Rust 音频引擎；确认无误并经授权后再推送 `main` 触发三目标 Tauri CI。Windows 11 x64 与 macOS arm64 实机仍为**未验证**。

## EchoBox 风格 6 项深度 UI 重构（2026-12-27）

- 变更摘要：在 `main` 分支工作区按用户确认的 6 项方案彻底重做页面骨架与音乐播放器交互：
  1. 统一吸顶玻璃工具栏（`.echobox-topbar`），移除全站旧眉题与整行大搜索框，搜索胶囊与刷新图标收整至顶栏右侧；
  2. 专辑详情升级为顶部横向大封面 Hero（含「播放全部」「随机播放」「收藏」）+ 下方通透表格式曲目表（当前播放琥珀高亮、等宽时长、点击即播与克制图标操作）；
  3. 音乐页与收藏歌曲升级为带 40px 迷你封面的现代音乐表格；
  4. 歌单页收起常驻大表单，默认展示 1:1 封面画廊，右上角「+ 新建歌单」按需展开创建面板，详情页同步升级为 Hero + 曲目表；
  5. 底部播放栏升级为 78px 纤薄磨砂栏（去掉“正在播放”大边框胶囊），队列抽屉增加 36px 迷你封面，歌词浮层升级为带封面头的大视窗沉浸排版；
  6. 艺术家页与收藏艺术家升级为多列正圆头像画廊网格；设置页同步改为 macOS 系统设置分组卡片。
- 验证：`npm run lint`、`npm run typecheck`、`npm test`（20 文件/105 项）、`npm run build`、`cargo check --offline` 全部通过。
- 未验证与下一入口：直接运行 `npm run dev` 在 Tauri 实机窗口中目视验收 6 项新界面；满意后再决定是否提交与推送 `main`。Windows 11 x64 与 macOS arm64 实机仍为**未验证**。

## README 清理与 Tauri v2 脱敏诊断重构（Schema v6，2026-12-27）

- 变更摘要：
  1. `README.md` 已重写为纯 Tauri v2 + Rust + EchoBox 架构说明，并按要求删除“感谢 LINUX DO”段落。
  2. 按 D049 重新设计面向 Tauri v2 + Rust 原生音频引擎的脱敏诊断体系（Schema v6）：
     - `src-tauri/src/diagnostics.rs`：导出 JSON 新增 `runtime` 与 `summary`（封面缓存命中/未命中、音频流/回退/自动恢复/设备重建、WebView 销毁/重建计数及 API/封面上游 P50/P95 延迟）；`responseBytes` 上限放宽至 1 GiB 解决大体积 FLAC 被截断问题；白名单化 `search3` 分页上下文与音频采样率/声道/seekable 上下文，严格维持零敏感信息红线。
     - `src-tauri/src/audio/stream.rs`、`decoder.rs`、`engine.rs`：补齐音频流 TTFB（`responseHeadersMs`）、`symphonia` 探测/解码就绪/失败、`cpal` 设备初始化失败与热插拔重建、回退转码、自动恢复及 30 秒缓冲超时埋点。
     - `src-tauri/src/opensubsonic.rs`、`cover.rs`、`lib.rs`、`platform/mod.rs`：补齐 `search3` 脱敏分页上下文、封面缓存命中/未命中/TTFB/5 MiB 超限记录，以及关窗销毁 WebView、托盘/Dock/单实例重建窗口、休眠/唤醒与代理重置生命周期埋点。
     - `src/shared/network.ts`、`network-schema.ts`、`localization.ts`、`SettingsPanel.vue`：同步前端阶段/事件/错误分类、1 GiB Zod 上限及中英文诊断文案。
- 验证：macOS 13.7.8 Intel x64、NVM Node.js v22.19.0 下 `npm run lint`、`npm run typecheck`、`npm test`（20 文件/105 项）、`npm run build`、`cargo test --lib`（17/17）与 `cargo test --test subsonic_and_audio_integration`（1/1）全部通过。
- 未验证与下一入口：用户运行 `npm run dev` 体验浏览、搜索、大体积 FLAC 播放/拖动、关窗后台播放并重开窗口后导出新的 Schema v6 诊断文件进行复查；Windows 11 x64 与 macOS arm64 实机仍为**未验证**。本轮未创建提交、未推送、未发布。

## 修复切回专辑列表页滚动乱跳（2026-12-27）

- 修复：为 `src/renderer/src/styles/base.css` 中 `.album-card-art` 补齐 `display: block; width: 100%; aspect-ratio: 1;` 与子元素 `100%` 填充，为 `.workspace` 增加 `overflow-anchor: none`；为 `src/renderer/src/components/DeferredCoverImage.vue` 占位 `<span>` 增加 `class="block"`；在 `src/renderer/src/App.vue` 中为视图切换封装 `transitionWorkspaceView`，防止过渡期 clamp `scroll` 事件覆盖目标视图保存的滚动位置。
- 验证：前端 `lint`、`typecheck`、20 文件 / 107 项单元测试及 `build` 全部通过；实机滚动体验待用户复测。

## 修复实机 Schema v6 日志暴露的封面 5 MiB 失败与音频流异步阻塞（2026-12-27）

- 修复：
  1. `src-tauri/src/cover.rs`：`getCoverArt` 新增标准 Subsonic 参数 `size=600`（`DEFAULT_COVER_SIZE`），同时将单张封面安全上限由 5 MiB 放宽至 12 MiB（`DEFAULT_MAX_ITEM_BYTES`），避免高清内嵌 PNG 超限失败并显著降低封面上游流量与排队耗时。
  2. `src-tauri/src/audio/stream.rs`：将后台流泵从同步阻塞的 `std::sync::mpsc::sync_channel(16)` 升级为异步 `tokio::sync::mpsc::channel(16)`，消除背压/暂停期间阻塞 Tokio 工作线程的风险，使切歌取消立即唤醒并保证记录 `cancelled` 诊断终态。
- 验证：`cargo test --offline --manifest-path src-tauri/Cargo.toml` 全通过（17 项单测 + 1 项端到端集成测试，覆盖 `size=600` 参数校验与音频流中途取消诊断断言）。本轮未创建提交、未推送、未发布。

## 修复 macOS App Nap 触发的休眠唤醒误报（2026-12-27）

- 背景：实机复测 Schema v6 日志验证封面 `size=600`（0 错误、WebP 15~80 KB）、异步音频流 7/7 对账及关窗后台播放/重建窗口全部通过，但暴露 `src-tauri/src/platform/power.rs` 中 `|| mono_delta > 8.0` 会在 macOS 后台 App Nap 合并定时器时误触发 `SuspendOrLock` + `ResumeOrUnlock`。
- 修复：提取 `detect_sleep_resume`，macOS 仅检测 `(wall_delta - mono_delta) > 10.0`（忽略 App Nap 同步推进与小幅 NTP 校时），Windows 保持 `(wall_delta - mono_delta) > 10.0 || mono_delta > 25.0`，并补齐单元测试。
- 验证：`cargo test --offline --manifest-path src-tauri/Cargo.toml --lib` 18/18 通过；Windows 11 x64 与 macOS arm64 仍标为未验证。本轮未创建提交、未推送、未发布。

## 修复重启生命周期与退出前窗口位置保存（2026-12-27）

- 修复：`src-tauri/src/platform/mod.rs` 将 `request_restart` 改为调用 `app.request_restart()`（走完完整 `ExitRequested` / `Exit` / `cleanup_before_exit()` 释放单实例锁后再拉起新进程），并在 `request_restart` 与 `request_quit` 离开前保存主窗口尺寸与坐标；`src-tauri/src/lib.rs` 在启动时显式 `show` + `set_focus` 主窗口。
- 验证：`cargo test --offline --manifest-path src-tauri/Cargo.toml`（19 项单测 + 1 项集成测试）全部通过；打包版 `.app` / `.exe` 真机重启仍待实机验收（`npm run dev` 模式因 CLI 随进程退出关闭 Vite 无法完整验证重启）。本轮未创建提交、未推送、未发布。

## 设置页日志展示精简、Release 精简日志模式与 GitHub CI/Release 升级（2026-12-27）

- 变更摘要：
  1. 设置页（`src/renderer/src/components/SettingsPanel.vue`）：隐藏详细日志列表与刷新按钮，仅保留「导出诊断日志」按钮。
  2. Release 精简日志（`src-tauri/src/diagnostics.rs`）：`tauri build`（`not(debug_assertions)`）自动切换为 `DiagnosticProfile::Lean`（60 条 / 64 KiB / 紧凑单行 JSON，忽略常规封面成功条目但保留完整 P50/P95 与缓存计数），开发构建继续保留 `Full` 模式。
  3. CI / Release 工作流：更新 `.github/workflows/ci.yml`、新增 `.github/workflows/release.yml` 与跨平台 Node 辅助脚本 `scripts/tauri-bundle.mjs`，覆盖三目标 Tauri 验证、产物校验、SHA-256 摘要与标签发布（与 `update_check.rs` 产物命名严格对齐）。
- 验证：前端 `lint`、`typecheck`、`test`（20 文件 / 107 项）、`build`、`scripts/tauri-bundle.mjs validate-tag` 及 Rust `cargo test`（20 项单测 + 1 项集成测试）全部通过。远端 GitHub Actions 实跑与 Windows 11 x64 / macOS arm64 实机仍标为**未验证**。本轮未创建提交、未推送、未发布。

## 移除系统钥匙串依赖，切换为本地 AES-256-GCM 加密凭据库（2026-12-27）

- 决策：D050（按用户明确授权同步更新 `AGENTS.md` 与 `README.md`）。全平台移除 `keyring`（不再调用 macOS Keychain / Windows Credential Manager），彻底消除未签名 macOS 包每次编译/重启反复弹钥匙串密码框的问题。
- 实现：`src-tauri/src/credentials.rs` 新增 `LocalEncryptedSecretBackend`，使用随机 256 位主密钥（`credentials.key`）和 `AES-256-GCM`（96 位随机 Nonce + `profile_id` AAD）将密文原子写入 `credentials.vault.v1.json`（Unix `0600` 权限），保留下次启动自动登录与多服务器切换，依然严禁明文落盘或进入 renderer / 日志。前端同步将文案更新为「本地加密」。
- 验证：前端全量验证（`lint` / `typecheck` / 20 文件 107 项单测 / `build`）与 Rust 全量测试（21 项单测 + 1 项集成测试）全部通过。提示：旧版保存在系统钥匙串的账号不自动迁移，升级后需重新登录一次以写入本地加密库。本轮未创建提交、未推送、未发布。

## 修复 GitHub CI（run `52060841707`）编译/审计报错（2026-12-27）

- 根因与修复：
  1. `tests/unit/library-browse-panels.test.ts`：补充 `enableAutoUnmount(afterEach)` 防止 `MusicPanel` 监听器泄漏到下一用例，并为 12 页分块预取用例显式设置 `15_000` ms 超时（解决 `macos-15-intel` 耗时 5127ms 超时并引发后续断言串扰的问题，未删减断言）。
  2. `package.json` & `package-lock.json`：升级 `zod@4.6.7`、`vite@7.3.8`、`happy-dom@21.0.4`，并通过 `overrides` 升级 `cross-spawn@7.1.2` 与 `ws@8.23.4`，清零全部 critical/high 漏洞。
- 本地验证：`npm audit --audit-level=high`（0 critical / 0 high）、`npm run lint`（0 warning）、`npm run typecheck`、`npm test`（20 文件 / 107 项）、`npm run build`（Vite 7.3.8）与 `cargo check --offline --release` 全部通过。
- 当前状态与下一入口：改动保留在本地 `main` 工作区，**尚未提交或推送**；待用户确认提交并推送以复验三目标 GitHub CI（`Windows x64`、`macOS Intel x64`、`macOS arm64` 仍标为**未验证**），CI 全绿后再确认目标发布版本号以准备新 Release。

## `v0.2.0-rc.1` 发布准备（2026-12-27）

- 上一轮 CI 修复已按授权提交并推送（`2602a0b` → `origin/main`），`Sonavi Tauri CI`（run `52062264628`）在 `Windows x64`、`macOS Apple Silicon arm64`、`macOS Intel x64` 三目标全部通过测试、高危依赖审计、Rust 测试、Release 打包与 SHA-256 校验。
- 按用户指定的 `v0.2.0-rc.1` 完成发布前准备：
  1. 同步版本 `0.2.0-rc.1` 至 `package.json`、`package-lock.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`；
  2. `src-tauri/src/network.rs` 将 `User-Agent` 改为 `concat!("Sonavi/", env!("CARGO_PKG_VERSION"))`；
  3. 新增 `docs/RELEASE-NOTES-v0.2.0-rc.1.md`。
- 本地验证：`node scripts/tauri-bundle.mjs validate-tag v0.2.0-rc.1`、`npm run lint`、`npm run typecheck`、`npm test`（20 文件 / 107 项）、`npm run build` 与 `cargo test --offline`（21 项单测 + 1 项集成测试）全部通过。
- 发布结果：版本提交 `bfe32ed` 与标签 `v0.2.0-rc.1` 已推送，GitHub Actions `Sonavi Tauri Release`（run `52064982180`）三目标门禁与发布任务全部成功，已自动创建 Pre-release `https://github.com/zhiyxn/Sonavi/releases/tag/v0.2.0-rc.1`（含 `win-x64.exe` 3.27 MiB、`mac-x64.dmg` 5.15 MiB、`mac-arm64.dmg` 4.94 MiB 与 `SHA256SUMS.txt`）。
- 工作流优化（未提交）：已按要求更新 `.github/workflows/ci.yml`（增加 `README.md` / `docs/**` / `screenshots/**` / `**/*.md` 的 `paths-ignore`，普通推送不触发 `tauri build`，仅 `build-*` 标签或手动 `workflow_dispatch` 触发打包）与 `.github/workflows/release.yml`（收紧为 `v[0-9]+.[0-9]+.[0-9]+*` 标签触发）。
- 下一入口：补充 App 截图并更新 `README.md`，或先提交工作流配置与本次发布记录；实机验证三平台安装包（Windows 11 x64 与 macOS arm64 仍标为**未验证**）。

## README 界面预览（2026-12-27）

- `README.md` 的「界面预览」引用 `docs/screenshots/` 下的 4 张 PNG。截图来自 macOS Intel 的 Tauri WebView，使用本机模拟 OpenSubsonic 服务、虚构曲库与静音 FLAC 流。
- 后续换图时使用独立的应用数据目录，保持 1280 × 800 窗口和 2 倍截图比例。临时服务和截图脚本未加入应用。Windows 11 x64 与 macOS arm64 的界面仍待实机验证。

## v0.2.0-rc.1 代码检查（2026-12-27）

在 `ee46ddf` 上现有测试通过，临时副本的 12 项定向检查发现异常。复现条件和旧代码位置见[检查报告](TEST-REPORT.md#v020-rc1-代码检查2026-12-27)。

## 检查项修复交接（2026-12-27）

- 01–12 与四项补充缺口已在当前工作区处理，详见[逐项复验记录](TEST-REPORT.md#检查项修复复验2026-12-27)与 [D051](DECISIONS.md#d051原生播放状态与系统锁屏监听2026-12-27)。这些修改未发布。
- macOS Intel 的 lint、类型检查、前端构建、110 项前端测试、Rust 开发与 release 检查、34 项单测及 2 项集成测试通过。音频流保留终止性读取错误类别，避免格式探测丢失断流原因。队列由 Rust 持久化，主动清空和会话失效使用不同语义。
- 后续在 Windows 11 x64、macOS 13+ x64 与 arm64 分别验证真实锁屏及睡眠事件。macOS 屏幕锁定使用分布式通知，其名称缺少公开稳定性承诺。另需在真实服务上核对转码时间偏移、听音、断网恢复及播放计数。历史安装包与 CI 记录不覆盖本轮改动。

## `684b610` 复查遗漏修复与 CI 触发收口（2026-12-27）

- 已完成：`BoundedRangeStream` 可清除 `read_failure` 与定长 `206` 子区间续读、`initial_seek_secs` 失败归零与诊断分类、非跳转续播保留 `scrobble.seeked`、`duration == 0` 保留探测时长、`Loading` 态 `toggle()` 同步、单条损坏密文可覆盖修复与删除索引失败回滚密文、封面诊断 `without_url()`、更新检查 `Content-Type` 大小写无关、11 条 `en-US` 翻译补全，以及移除 `.github/workflows/ci.yml` 的 `push.branches: [main]` 触发。
- 验证：Node v22.19.0 下 `lint` / `typecheck` / 20 文件 111 项前端单测 / `build`，以及 Rust `cargo check --release`、41 项单测与 2 项集成测试全部通过；详见 `docs/TEST-REPORT.md`。
- 状态与下一入口：改动保留在当前本地 `main` 工作区，**尚未提交或推送**；Windows 11 x64 与 macOS arm64 仍标为**未验证**。确认改动后可由用户决定提交并推送 `main`（推送 `main` 将不再触发 CI，如需三平台验证可手动触发 `workflow_dispatch` 或推送 `build-*` 标签）。

## `v0.2.0` 发布（2026-12-27）

- 按用户明确指定将版本推进至 `0.2.0`，同步更新 `package.json`、`package-lock.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock` 并新增 `docs/RELEASE-NOTES-v0.2.0.md`（保留未签名/未公证安全说明与诚实的未验证项说明）。
- 本地已通过 `validate-tag v0.2.0`、前端 `lint`/`typecheck`/111 项单测/`build`，以及 Rust `cargo check --release` 与 41 项单测 + 2 项集成测试。
- 提交并推送 `main` 与标签 `v0.2.0` 以触发 `Sonavi Tauri Release` 三平台门禁与发布；Windows 11 x64、macOS arm64 实机与正式签名/公证仍标为**未验证**。

## `v0.2.1` 发布（2026-12-27）

- 汇总 CI 提速与缓存隔离（`6f9ea9d`）、底部播放条封面恢复与句柄重签（`3044469`）、状态栏图标左键弹出控制菜单（`217d727`）及 macOS 控制中心 / Windows SMTC 本地 `file://` 封面同步（`81ddb69`），按用户明确授权推进版本至 `0.2.1` 并新增 `docs/RELEASE-NOTES-v0.2.1.md`。
- 本地已通过 `validate-tag v0.2.1`、前端 `lint`/`typecheck`/111 项单测/`build`，以及 Rust `cargo test --locked --offline`（43 项单测 + 2 项集成测试）。
- 推送 `main` 与标签 `v0.2.1` 触发 `Sonavi Tauri Release` 三平台门禁与正式发布；Windows 11 x64、macOS arm64 实机（含控制中心/SMTC 封面与托盘交互）及正式签名/公证仍标为**未验证**。

## 歌单接口响应上限与超时时间放宽（2026-12-28）

- 变更：`src-tauri/src/opensubsonic.rs` 将 `getPlaylists` / `getPlaylist` 的默认超时提升至 45 秒、响应体上限提升至 16 MiB（对齐 `getArtists`，其余常规接口维持 12 秒 / 1 MiB），并在 `src-tauri/tests/subsonic_and_audio_integration.rs` 补充 >1 MiB 歌单列表与详情集成断言；`src/renderer/src/components/PlaylistsPanel.vue` 为歌单列表/详情查询关闭自动重试（`retry: false`），并在 `tests/unit/p06-library-ui.test.ts` 补充回归测试。
- 验证：本机 Windows（Node.js v22.19.0）通过 `npm run lint`、`npm run typecheck`、`npm test`（20 文件 / 112 项）、`npm run build` 与 `git diff --check`。
- 未验证与下一入口：当前 Windows 环境未安装 Rust 工具链，`cargo check` / `cargo test` **未验证**；真实大量歌单服务及 Windows 11 x64 / macOS Intel x64 / macOS arm64 实机均**未验证**。下一步需在已装 Rust 的环境或 CI 中执行 `cargo test --manifest-path src-tauri/Cargo.toml --locked --offline`，并在真实多歌单服务器复验；本轮未创建提交。

## 音量滑块拖动圆点抖动修复（2026-12-28）

- 变更：`src/renderer/src/stores/player.ts` 为 Tauri `setVolume` 增加同步乐观更新、单飞合并（in-flight coalescing）与 250ms 迟到快照防回弹保护；`src/renderer/src/components/PlayerBar.vue` 稳定 `volumeModelValue` 引用；`src/renderer/src/components/ui/slider/Slider.vue` 移除圆点 `group-hover:scale-105` 与 `transform` 过渡，仅保留 `transition-shadow` 与 `hover:ring-4`；`tests/unit/tauri-native-player.test.ts` 与 `tests/unit/player-store.test.ts` 新增回归测试。
- 验证：本机 Windows（Node.js v22.19.0）通过 `npm run lint`、`npm run typecheck`、`npm test`（20 文件 / 114 项）、`npm run build` 与 `git diff --check`。
- 未验证与下一入口：Windows 11 x64 WebView2 实机拖动（含 100%/125%/150% DPI）及 macOS Intel x64 / macOS arm64 实机均**未验证**；本轮未创建提交。

## 播放进度条防闪回保护与拖动时间同步预览（2026-12-28）

- 变更：`src/renderer/src/stores/player.ts` 为 Tauri 原生 `seek` 增加乐观更新与 600ms 迟到旧进度保护窗口（±1.5s 内新进度照常平滑推进，切歌/清空/重试/错误态立即解除）；`src/renderer/src/components/PlayerBar.vue` 让左侧时间显示在拖动时同步预览 `seekPreview`；`tests/unit/tauri-native-player.test.ts` 与 `tests/unit/player-store.test.ts` 新增回归测试。
- 验证：本机 Windows（Node.js v22.19.0）通过 `npm run lint`、`npm run typecheck`、`npm test`（20 文件 / 115 项）、`npm run build` 与 `git diff --check`。
- 未验证与下一入口：Windows 11 x64 / macOS Intel x64 / macOS arm64 实机拖动进度条与真实音频 seek 听音均**未验证**；按用户要求创建本地提交（未推送）。

## GitHub Actions CI/Release 队列抢占与误取消优化（2026-12-28）

- 变更：`.github/workflows/ci.yml` 将 `concurrency.group` 按 `${{ github.event_name }}` 隔离并仅在 `pull_request` 自动取消旧运行，普通 `push main` 仅运行 `ubuntu-24.04` 前端检查不再抢占 `macos-15`；`.github/workflows/ci.yml` 与 `.github/workflows/release.yml` 将打包前 `cargo test` 合并到对应平台的 `bundle` / `build` job 同机执行（使用独立 `src-tauri/target-test` 并在测试后清理，保持 `release-ci` 缓存纯净），使单次打包/发布对 `macos-15` 与 `windows-2025` 的并发需求从 2 台降至 1 台。
- 验证：逐行核对 YAML 缩进与无制表符检查、`git diff --check` 通过；本轮未创建提交、未推送。
- 未验证与下一入口：需提交并推送后在远端 GitHub Actions 实测排队与三平台打包耗时/稳定性。

## `v0.2.2` 发布（2026-12-28）

- 按用户明确授权将版本推进至 `0.2.2`（汇总 `0bc042c` 歌单大响应限额与禁自动重试、`f3b1261` 音量滑块防抖动、`06551cf` 进度条防闪回与拖动时间预览、`0a3d5dd` / `90cadf1` CI/Release 并发隔离与同机先测后打），同步 5 处版本清单并新增 `docs/RELEASE-NOTES-v0.2.2.md`。
- 本地已通过 `validate-tag v0.2.2`、`npm run lint`、`npm run typecheck`、`npm test`（20 文件 / 115 项）、`npm run build` 与 `git diff --check`。
- 推送 `main` 与标签 `v0.2.2` 触发 `Sonavi Tauri Release` 三平台门禁与发布；本地未跑 `cargo test`（待 CI 门禁验证），Windows 11 x64 / macOS Intel x64 / macOS arm64 实机与正式签名/公证仍标为**未验证**。

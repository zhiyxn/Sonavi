# P10 打包、兼容性与发布前审计报告

日期：2026-10-09
状态：P36 已恢复浏览器下载并保留启动时 RC 自动检测；本机单元测试、类型检查与静态检查通过，构建及 Electron 冒烟结果见下文。最新公开候选 `v0.1.0-rc.7` 未签名，仍可检测后续 RC；真实跨版本下载、Windows 11 x64、macOS arm64 真机与各平台安装验收未完成。

## 测试环境

- 本机：macOS 13.7.8（22H730），Intel x64。
- Node.js v22.19.0（NVM），npm 10.9.3。
- 本轮复验主机：Windows 10.0.26200 x64；Node.js v22.21.1（满足 Node 22 engines），npm 10.9.4。
- Electron 44.3.0，electron-vite 5.0.0，electron-builder 26.15.3。
- 分支 `main`；`1f23427` 修复随 `51cf322` 进入 GitHub Actions run `34934352140` 并三目标全通过。
- Electron 冒烟只连接 `127.0.0.1` 临时 OpenSubsonic fixture，使用合成 WAV/PNG，不读取用户服务或凭据。

## 命令结果

| 命令/操作 | 结果 | 证据 |
| --- | --- | --- |
| `git diff --check` / `npm run lint` | 通过 | 无空白错误；0 warning |
| `npm run typecheck` | 通过 | node/preload、renderer、tests 三组；x64 构建重复通过 |
| `npm test` | 通过 | 24 个文件、109 项测试；新增断开顺序、候选标签、附件白名单和 SHA-256 清单测试 |
| 包验证器定向测试 | 通过 | 9 项：三个目标、PE 架构/Certificate Table/增量读取、PowerShell 路径隔离、Mach-O 名称归一、发行签名判定、权限拒绝、SHA-256 |
| `npm audit --audit-level=high --registry=https://registry.npmjs.org` | 通过 | 0 vulnerabilities |
| `npm run test:e2e` | 通过 | 最终源码 Electron 完整 P01～P10 回归 |
| `npm run build:win` | 通过 | 当前 Windows 主机构建 `0.1.0-rc.1` 未签名 x64 NSIS，文件名/version metadata 正确 |
| `npm run verify:package -- win-x64` | 通过 | x64、0.1.0-rc.1、ASAR、图标、unsigned 与 SHA-256 均符合预期 |
| `npm run test:e2e:package -- win-x64` | 通过 | `0.1.0-rc.1` 打包应用完整回归，启动约 745 ms、内存增量 48,480 KiB、媒体请求 +0 |
| `npm run build:mac:x64` | 通过 | 最终未签名 x64 DMG 生成；首次沙箱运行因 GitHub DNS 失败，授权联网后完成 |
| `npm run verify:package -- mac-x64` | 通过 | 架构、标识、版本、macOS 13、DMG、ASAR、图标、签名状态与 SHA-256 |
| `npm run test:e2e:package -- mac-x64` | 通过 | 最终包内完整 P01～P10 回归 |
| DMG 只读挂载与临时安装 | 通过 | hdiutil 校验所有分区 CRC，复制后的应用元数据和 ASAR 正确 |
| DMG 安装后 Electron 冒烟 | 通过 | preload/CSP/媒体协议/safeStorage/重启恢复等完整流程 |
| 截图目视 | 通过（当前 Intel Mac） | 浅色/深色、中文/英文、导航、播放器无明显截断/重叠/横向溢出 |

## 发现并修复的问题

1. 旧包 Info.plist 自动带入相机、麦克风、蓝牙和音频采集 usage description，而 Sonavi 不使用这些能力。P10 使用 `extendInfo: null` 删除五项声明，验证器会阻止回归；main 的权限请求默认拒绝保持不变。
2. 旧 `app.asar` 为约 55 MiB，包含近万条构建期依赖和四千余个 source map。main 仅有 Zod 外部运行时依赖，因此将 Zod 内联并排除 `node_modules`；最终 ASAR 为 1,959,330 字节，只包含 `out/` 与 `package.json`，DMG 从约 145.8 MB 降至 137.3 MB。
3. 第一版验证器把 `lipo` 的 `x86_64` 与产品目标名 `x64` 直接比较，产生假失败。已增加明确归一并补测试，不放宽对多架构或错误架构的拒绝。
4. P07 Electron 冒烟仅给 now-playing 条件 3 秒、submission 使用固定 2.4 秒等待，慢 CI 容易产生时序误报。统一改为最长 10 秒条件等待，仍要求真实请求出现。
5. run `34910450288` 的 arm64 主可执行文件带有 linker ad-hoc seal，但应用 bundle 没有资源封印；旧验证器误按完整已签名 bundle 校验。现在 ad-hoc 只校验代码页并明确记录 `ad-hoc`，资源继续由 ASAR/图标/Info.plist/DMG/SHA-256 独立检查；严格发行门禁仍拒绝它。
6. Windows 无签名应用没有 PE Certificate Table，旧验证器仍调用 PowerShell，且把 EXE 路径追加到 `-Command` 后，造成模块加载和参数绑定连锁错误。现在先增量解析 PE；无表直接记录 `unsigned`，有表才调用 Authenticode，并通过环境变量传入路径。
7. Intel CI 在播放器已显示 0:02 后立即检查 Node 侧请求数组，新的转码请求可能尚未到达 fixture。现在最长等待 10 秒直到实际出现 `format=mp3&timeOffset=2` 请求，再继续断言 `maxBitRate=192`；本机完整 Electron 冒烟已通过。
8. 歌单移除成功提示先于 TanStack Query 写后重读完成，测试立即计数会误报。现在仍严格要求重复歌曲从 2 条降为 1 条，但以最长 10 秒条件等待实际 UI 刷新。
9. 断开连接曾在暂停队列 flush 后先清空播放器，慢速主进程断开超过 350 ms 时可能把空队列覆盖到磁盘。现在先暂停并 flush，主进程确认断开后在同一批更新中清除 session 与播放器；新增单元测试验证保存早于断开、清队列晚于断开确认。
10. 4 秒合成音频在慢速 Intel runner 的 20 轮切页期间会自然进入下一首；测试硬编码第 1 首会把正确持久化误判为失败。现在记录断开前的实际当前歌曲，并严格验证磁盘与重启后恢复同一首。

## 最终 macOS Intel 包

- 路径：`release/0.1.0/Sonavi-0.1.0-mac-x64.dmg`（本地忽略目录）。
- 大小：137,343,264 字节。
- SHA-256：`f5afe1f70024d71cdf319b561f4a59d0fb7c8fb4ffe682b889b6f6855a648074`。
- 应用：Mach-O x64；Bundle ID `com.sonavi.desktop`；版本 0.1.0；`LSMinimumSystemVersion=13.0`。
- 资源：`app.asar` 和 `icon.png` 存在；ASAR 1,959,330 字节。
- 签名：未签名；无 Team ID；未公证、未 staple。只能作开发测试包。
- manifest：`release/0.1.0/Sonavi-0.1.0-mac-x64.manifest.json`。

修复后包内冒烟启动到连接 UI 约 1770 ms，20 轮设置/首页切换工作集增量 51,872 KiB、媒体请求 +0。此前最终 DMG 临时安装的对应数字约 1111 ms、47,148 KiB、+0。均是单次受控采样，不是跨平台性能承诺。

当前 Intel 主机还为故障诊断交叉生成了 arm64 DMG 和 Windows NSIS。arm64 DMG 为 133,110,010 字节，SHA-256 `276e140acefe6ef0f4912e23c3a1b47e8ed144c63e35a13f0a602654d3ce17cd`，目标架构/标识/版本/macOS 13/资源均通过并记录 `ad-hoc`；`SONAVI_REQUIRE_SIGNING=1` 按预期拒绝。Windows 应用 EXE 的实际 PE 为 x64 且 Certificate Table 为空。以上只是跨平台包结构证据，不替代对应目标原生启动、包内冒烟或安装验收。

## 安装后自动覆盖

- BrowserWindow：`contextIsolation=true`、`sandbox=true`、`nodeIntegration=false`、`webSecurity=true`、无 webview/insecure content/drag navigation。
- CSP：`default-src 'none'` 与 `frame-ancestors 'none'`；renderer 没有 Node/`process`/原始 IPC。
- 连接：固定 IPC、发送者和输入校验；token/salt 认证；两页专辑、详情和封面。
- 媒体：renderer 只见不透明 `sonavi-media`；真实 HTMLAudioElement 流式请求、Range/seek、取消和句柄撤销。
- 播放：队列、重复项、前后切歌、歌词、now-playing/submission、兼容转码与 `transcodeOffset` 完整时间线。
- 服务器写入：fixture 收藏与歌单 CRUD、重复歌曲按索引移除和写后重读。
- 桌面：Media Session、关闭隐藏同一 BrowserWindow、应用激活恢复、20 轮切页无新增媒体请求。
- userData：隔离路径内 safeStorage 加密往返、凭据跨进程恢复/删除、暂停队列以新媒体句柄恢复；应用/安装目录没有写用户配置。

## 分平台证据

| 验证项 | Windows 11 x64 | macOS 13+ Intel x64 | macOS 13+ arm64 |
| --- | --- | --- | --- |
| `740981f` 源码 lint/typecheck/102 tests | CI 通过 | CI 通过 | CI 通过 |
| `740981f` 源码 Electron 冒烟 | CI 通过 | P08 请求时序断言失败 | CI 通过 |
| `740981f` 安装包构建 | NSIS 成功 | 因前置冒烟失败而跳过 | arm64 DMG 成功 |
| `740981f` 包验证 | PowerShell/路径传递失败 | 跳过 | linker ad-hoc 被误按 bundle 校验而失败 |
| `ce82e9e` 源码 lint/typecheck/105 tests | CI 通过 | CI 通过 | CI 通过 |
| `ce82e9e` 源码 Electron 冒烟 | CI 通过 | 队列重启恢复超时 | CI 通过 |
| `ce82e9e` 安装包构建与包验证 | CI 通过 | 因前置冒烟失败跳过 | CI 通过 |
| `ce82e9e` 包内冒烟 | CI 通过 | 跳过 | 真实音频请求同步断言过早 |
| `51cf322` 修复后 106 项测试 | CI 通过 | CI 通过 | CI 通过 |
| `51cf322` 修复后包验证/包内冒烟 | CI 通过 | CI 通过 | CI 通过 |
| 安装器实际安装/启动 | 未验证 | 未签名 DMG 挂载和临时安装通过 | 未验证 |
| 签名/公证 | 未验证、无证书 | 未签名、未公证 | 无发行证书；交叉包为 ad-hoc，原生公证未验证 |
| 截图与字体 | 未验证 | 通过当前截图范围 | 未验证 |
| 真实服务器/物理听音/媒体键 | 未验证 | 未验证 | 未验证 |
| 最低系统版本 | Windows 11 实机未验证 | 当前 13.7.8 通过；13.0 未验证 | 13.0 未验证 |

GitHub Actions run `34934352140`（`51cf322`）已在 Windows x64、macOS Intel x64 与 macOS arm64 完成全部源码和打包应用闸门，确认 `1f23427` 对 arm64 音频请求观察和 Intel 暂停队列落盘/恢复的修复有效。该自动化证据仍不等于三个目标的完整人工发布验收。

候选标签 `v0.1.0-rc.1` 触发 release run `34937503560`：Windows x64 与 macOS Apple Silicon arm64 release gate 通过，macOS Intel x64 在源码 Electron 冒烟失败，因此 Intel 未打包，最终发布 job 被依赖门禁跳过，没有创建或上传不完整 Release。同一提交的普通 run `34937431939` 也在 Intel 源码冒烟失败，排除 Release 写权限或上传步骤为根因。GitHub 匿名 API 不返回完整 job log，后续测试会将脱敏失败栈写入 Check Summary；没有以自动重试或删除断言掩盖失败。

诊断提交 `54e15df` 保持全部原断言，只在失败时将脱敏错误栈写入 Check Summary。本机源码 Electron 冒烟通过；GitHub Actions run `34938572347` 的 Windows x64、macOS Intel x64 与 macOS arm64 全流程也全部通过，Intel 前两次失败未稳定复现。为保留标签审计历史，不移动或强推 `v0.1.0-rc.1`；下一个发布候选递增为 `v0.1.0-rc.2` 并重新执行三个 release gate。

候选标签 `v0.1.0-rc.2` 触发 release run `35036809845`：Windows x64 与 macOS Apple Silicon arm64 release gate 通过，macOS Intel x64 在源码 Electron 冒烟失败，发布 job 再次安全跳过。随后检查注释先后定位歌单写后刷新竞态、断开时空队列覆盖和测试硬编码短音频当前曲目三处问题；提交 `09b1ab0` 的普通 CI run `35039453442` 已在三个目标完成源码/打包应用 Electron 冒烟、安装包构建和包验证并全部通过。`rc.1` 与 `rc.2` 标签均保留且不改写，下一候选为 `v0.1.0-rc.3`。

版本提交 `cc33168` 的普通 CI run `35040182258` 与标签 `v0.1.0-rc.3` 的 release run `35040657787` 均在 Windows x64、macOS Intel x64 与 macOS Apple Silicon arm64 完整通过。发布 job 创建了非草稿、非 Latest 的 Pre-release，共七个附件：三个安装包、三个 manifest 与 `SHA256SUMS.txt`；校验清单为 610 字节且恰好包含六行，对应六个文件名。Release 地址为 `https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.3`。该候选的构建源是版本提交 `cc33168`，因此不包含 P11 审查修复；P11 修复提交 `557b62d` 的普通 CI run `35061052839` 在三个目标通过后，版本推进到 `0.1.0-rc.4`。提交 `acb7c8c chore(release): 准备 v0.1.0-rc.4` 的普通 CI run `35062596436` 三目标全通过，随后创建标签 `v0.1.0-rc.4`；release run `35063014155` 的 Windows x64、macOS Intel x64、macOS Apple Silicon arm64 三个 release gate 与发布 job 全部通过，发布 job 创建了非草稿、非 Latest 的 Pre-release，共七个附件：三个安装包、三个 manifest 与 610 字节、六行的 `SHA256SUMS.txt`。Release 地址为 `https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.4`。发布 job 不再写死 Release notes 文件名，改为按标签读取 `docs/RELEASE-NOTES-${GITHUB_REF_NAME}.md` 并在缺失时失败，避免新候选静默套用旧候选说明。

## 发布前安全审计

- [x] Electron 安全偏好、严格 CSP、导航/新窗口/权限默认拒绝未放宽。
- [x] preload 仅固定业务方法；main 对每个 IPC 检查受信 sender 和 Zod 输入，会话/权限在服务层再次约束。
- [x] renderer ESLint 禁止 Node、`process`、localStorage、sessionStorage 与 `v-html`；未发现任意 URL 代理或原始 IPC。
- [x] 密码/token/salt/Cookie/Authorization 不进入 renderer store、日志、认证输出或明文 userData；safeStorage 失败不落盘明文。
- [x] API/媒体禁止重定向；HTTPS 证书校验不关闭；手动代理拒绝 URL 内嵌凭据。
- [x] 音频流保留背压，不整首缓冲/缓存/Base64 IPC；Range 只接受单段并正确处理 200/206/416。
- [x] 诊断限量脱敏；歌词纯文本；renderer 不使用 `v-html`，减少 XSS 面。
- [x] 收藏/歌单写入固定端点和参数、写后重读；scrobble 按 queueEntryId 防重且不盲目重试未知结果。
- [x] 队列、封面缓存和凭据按账号范围隔离；忘记账号清除对应状态。
- [x] 暂停队列保存串行化；断开与真正退出先等待最新队列 flush，退出确认 IPC 校验 sender，5 秒后安全兜底，资源只在 `will-quit` 释放。
- [x] ASAR 不含构建期 node_modules、测试或项目源码；`npm audit` 为 0 vulnerabilities。
- [ ] Windows Authenticode、macOS Developer ID、公证/stapling 和下载隔离属性下系统安全检查未执行。

## 未验证、已知问题与结论

- 当前包未签名/未公证，不能作为正式公开发布物；不得用关闭 Gatekeeper/SmartScreen 等方式替代签名。
- Windows 候选包验证与打包应用冒烟已在当前主机通过，但 Windows 11 安装 UI、图标、桌面行为与声音仍待实机；Apple Silicon 自动包内冒烟已由 CI 通过，实际安装验收仍待对应设备。
- macOS Intel 未人工操作 Finder/Dock 图标遮罩、菜单栏每一项、物理媒体键、睡眠/锁屏和扬声器。
- 用户真实服务器的格式、转码器、代理、歌单权限、scrobble 计数和大型资料库仍需单独验证。
- 0.1.0 没有旧公开版本迁移样本；当前只证明同一 candidate 的 versioned userData 可跨进程重启恢复。
- 构建仍有 Rollup 移除 Zod 注释位置的非阻断提示；Zod 已正确内联，类型、测试和包内运行均通过。

结论：release run `35040657787` 已使 Windows x64、macOS Intel x64 与 macOS arm64 的源码、打包和包内自动闸门全部通过。`0.1.0-rc.3` 已作为明确标注未签名/未公证的 Pre-release 测试包提供下载；正式发布继续被对应实机安装、正式签名/公证、真实服务器与人工音频/桌面测试阻断。

## 诊断分类与媒体终态修正复验（2026-09-16）

- 触发证据：用户导出的诊断中 6 次 API 请求 duration 12002–12015ms 且无 `status`，被记为 `cancelled`；两对音频记录（1,007ms 与 60,132ms）同一时间戳各出现 `cancelled` 与 `broken-stream`。代码定位到 `network-diagnostics.ts` 的文本分类器把内部超时的 AbortError 归为取消，以及 `media-protocol.ts` 的 `cancel()` 与 `pull()` 各记一条终态。
- 修正后的验证：`npm run lint`（0 warning）、`npm run typecheck`（node/web/test 三组）、`npm test`（24 文件、122 项）通过；新增 7 项测试覆盖超时/取消分类、`operation` 与脱敏错误文本、媒体单终态。
- 回归证据：把四个源码文件回退到修正前、只保留测试，新增测试 9 项失败（含 `expected 'cancelled' to be 'timeout'` 与媒体双记录）；恢复修正后全部通过。
- 未验证：真实服务器/代理路径下的 12 秒超时是否消失、直连对照、macOS/Windows 实机；本机执行环境为 Node.js v24.13.0，未使用 `.nvmrc` 的 22.19.0。

## P11 独立审查复验（2026-09-16）

本节只记录 P11 本轮实际执行，不把上文历史 CI 当成本轮通过。

- 环境：Windows NT 10.0.26200 x64（25H2），Node.js 22.21.1，npm 10.9.4；`.nvmrc` 精确的 22.19.0 未安装。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node/web/test 三组通过。
- 修复前基线 `npm test`：24 个文件、109 项通过。项目没有独立 integration script；集成场景包含在 Vitest 与 Electron fixture 中。
- `npm run build`：通过；Zod PURE 注释位置产生非阻断 Rollup 提示。
- `npm run test:e2e`：通过；启动 601 ms，20 轮切页工作集增量 52,924 KiB，媒体请求 +0。
- `npm run build:win`：通过；生成未签名 `0.1.0-rc.3` Windows x64 NSIS，没有发布。
- 修复前基线 `npm run verify:package -- win-x64`：通过；安装包 112,752,829 字节，SHA-256 `5f124e471b2dcb2170f39771782a2dfcff0d9740d91a4affb5cc98577298d8bf`，应用 x64、unsigned，ASAR 1,648,046 字节。
- `npm run test:e2e:package -- win-x64`：通过；启动 760 ms，20 轮切页工作集增量 28,556 KiB，媒体请求 +0。
- `npm audit --audit-level=high`：通过，0 vulnerabilities。
- 960×640 自动检查无横向溢出；1440×900 未执行精确尺寸检查。
- 本轮真实 HTMLAudioElement 仅使用合成 PCM WAV；MP3、AAC/M4A、FLAC、Opus/Ogg 与真实 MP3 转码输出均未验证。
- 当前含未提交新 logo 的工作区未执行 macOS Intel/arm64 构建、包验证或包内冒烟。

P11 修复前审查结论：可以进入真机测试；Blocker 0，Critical 1。该 Critical 随后已在下节修复；本阶段没有配置签名/公证/自动更新或发布 Release。

## P11 问题修复验证（2026-09-16）

| 验证 | 结果 | 证据 |
| --- | --- | --- |
| `npm run lint` | 通过 | ESLint 0 warning |
| `npm run typecheck` | 通过 | node、web、test 三组通过 |
| `npm test` | 通过 | 24 个文件、115 项测试 |
| `npm run build` | 通过 | main/preload/renderer；生产 CSP 不含 localhost WebSocket |
| `npm run test:e2e` | 通过 | 源码 Electron 完整冒烟；启动 694 ms；20 轮切页内存 +51,720 KiB，媒体请求 +0 |
| `npm run build:win` | 通过 | 生成未签名 Windows x64 NSIS；未发布 |
| `npm run verify:package -- win-x64` | 通过 | 112,788,192 字节；SHA-256 `72a5be09328afe0cceff365e85414880acd19e06c32cbae1265abebe0c5b9aac`；ASAR 1,862,401 字节；unsigned |
| `npm run test:e2e:package -- win-x64` | 通过 | 启动 814 ms；20 轮切页内存 +51,308 KiB，媒体请求 +0；全链路通过 |

新增回归覆盖媒体句柄 10,000 个后续封面压力、加密转码 seek URL schema、ended scrobble、播放错误按原进度重试、专辑错误原地重试和 `getArtists` 独立响应上限。端到端覆盖 Reka/shadcn 风格 Select 的键值持久化、自动分页、兼容转码 seek、凭据恢复/删除和旧媒体句柄撤销。

修复后结论：可以进入真机测试；Blocker 0，Critical 0，Major 4。真实服务器艺术家/scrobble、自动断网恢复、真实格式矩阵、macOS 两架构及人工桌面/安装测试仍未验证，详见 `docs/KNOWN-ISSUES.md` 与 `docs/TEST-MATRIX.md`。

## P12 Windows + macOS 真机回归（进行中）

起始日期：2026-09-16

- 代码基线：`main` / `fe5b07a`，工作区起始状态干净。
- 本轮不增加新功能，不发布、不上传、不修改真实服务器数据来制造测试样本。
- 真实账号密码只允许用户在 Sonavi UI 中输入；测试记录不保存服务器地址、账号、密码、token、salt、Cookie 或 Authorization。
- Windows 当前桌面可用于真机测试；macOS Intel x64 与 Apple Silicon arm64 因没有可控制实机，初始状态为 `BLOCKED`。
- 状态只使用 `PASS`、`FAIL`、`BLOCKED`、`NOT TESTED`；fixture、单元测试和历史 CI 不替代 P12 真机结果。
- 完整用例、状态定义、阻断原因和通过率算法见 `docs/TEST-MATRIX.md`。

当前进度：P12 Windows 真机回归已开始；真实凭据自动恢复已通过，队列当前项定位发现 1 个问题并完成小范围修复，等待新包真机复验。macOS 因缺少对应实机保持 `BLOCKED`。

### P12 Windows 未签名包准备

- 使用 Node.js 22.21.1、npm 10.9.4 在 Windows NT 10.0.26200 x64 从 `fe5b07a` 执行 `npm run build:win`，通过；没有发布或上传。
- `npm run verify:package -- win-x64` 通过：目标 `win-x64`、版本 `0.1.0-rc.4`、应用标识 `com.sonavi.desktop`、最低系统 `Windows 11`、签名状态 `unsigned`、ASAR 1,865,170 字节。
- NSIS：112,789,035 字节；SHA-256 `54f2d19542a575763b98d76a68981bb9d69e5a7888ff7f8617631764a1d75b13`。
- 已从 `release/0.1.0-rc.4/win-unpacked/Sonavi.exe` 启动测试包进程；当前工具环境禁止原生 Windows UI 观察和输入，因此窗口、任务栏、托盘、登录和真实播放仍等待人工确认，状态不记为 `PASS`。

### P12 Windows 真实凭据恢复

- A-01 正确账号认证：`PASS`。Windows 未签名测试包使用既有加密凭据成功认证真实 Navidrome；由用户人工确认。
- A-06 重启后凭据恢复：`PASS`。新进程启动后无需重新输入凭据即恢复连接；账号、密码和服务器地址均未进入测试记录。
- 当前已执行 2 项、失败 0 项；阶段通过率 100%（2/2），Windows 执行覆盖率 3.5%（2/57）。该数字只反映当前已执行项，不代表 P12 已完成。

### P12-MI-001 队列当前项定位

- Windows 真机观察：当前播放项不是队列第一项时，关闭并重新打开播放队列，列表仍从第一项显示；C-14 为 `FAIL`。
- 影响：只影响长队列中的可见定位，不改变实际当前歌曲、播放状态或队列顺序。
- 小范围修复：打开队列后等待 Vue 完成 DOM 更新，再将带 `aria-current="true"` 的当前项滚动到列表中央；未增加新的业务能力。
- 新包：2026-09-17 在 Windows x64、Node.js 22.21.1 上重新执行 `npm run build:win` 与 `npm run verify:package -- win-x64`，均通过；NSIS 112,788,863 字节，SHA-256 `2ddf941740fd5129a7cea4e3aff54ee22475be7ea484fba41eff391bc92baec7`，ASAR 1,865,575 字节，签名状态 `unsigned`。没有发布或上传。
- 当前状态：`RETEST`。新包已经生成并通过结构验证，仍需由 Windows 真机重新确认，不能提前改为 `PASS`。
- 当前阶段统计：`PASS` 2、`FAIL` 1，通过率 66.7%（2/3），Windows 执行覆盖率 5.2%（3/58）。
- 自动验证：定向回归 12/12 通过；`npm run lint`、`npm run typecheck`、`npm test`（24 文件、123/123）和 `npm run build` 均通过。构建只有既有 Zod PURE 注释警告。

### P12-MI-002 队列当前项可读性

- Windows 浅色与深色真机截图：播放队列当前歌曲标题均与当前行背景对比不足；C-15 为 `FAIL`。
- 影响：难以辨认当前歌曲名，但不影响播放、队列顺序或操作。
- 小范围修复：标题改用各主题的高对比正文色，当前行用 3px 主强调色左侧标记区分；不改变播放器业务行为。
- 当前状态：`RETEST`。按用户要求不单独生成验证包，等待本批问题全部修复后统一构建并真机复验。
- 自动验证：Node.js 22.21.1 下播放器定向组件回归 12/12；补充暗色证据后，真实 CSS 规则测试 2/2、`npm run lint` 与 `npm run typecheck` 均通过。视觉结果仍需新包真机确认。
- 当前阶段统计：`PASS` 2、`FAIL` 2，通过率 50.0%（2/4），Windows 执行覆盖率 6.8%（4/59）。

### P12-MI-003 主播放控制图标可读性

- Windows 真机截图：主播放/暂停按钮的图标前景被播放器通用按钮规则覆盖，与琥珀色背景对比不足；C-16 为 `FAIL`。
- 影响：主控制图标难以辨认，但不影响实际播放和暂停操作。
- 小范围修复：给主播放控制增加独立样式标记，正常与悬停状态均使用白色图标并保留强调色背景；不改变播放器行为。
- 当前状态：`RETEST`。按用户要求等待本批问题全部修复后统一构建并真机复验。
- 自动验证：Node.js 22.21.1 下定向组件回归 13/13、`npm run lint` 与 `npm run typecheck` 均通过；视觉结果仍需新包真机确认。
- 当前阶段统计：`PASS` 2、`FAIL` 3，通过率 40.0%（2/5），Windows 执行覆盖率 8.3%（5/60）。

### P12-MI-004 播放器内点击关闭队列

- Windows 真机反馈：队列打开后点击播放器底栏的其他区域，队列仍保持展开；C-17 为 `FAIL`。
- 影响：关闭面板需要再次点击队列按钮，不影响播放或队列数据。
- 小范围修复：队列面板内部和队列按钮保持原行为，点击播放器其他区域关闭队列，同时不阻断被点击控制的原操作。
- 当前状态：`RETEST`。按用户要求等待本批问题全部修复后统一构建并真机复验。
- 自动验证：Node.js 22.21.1 下定向组件回归 14/14、`npm run lint` 与 `npm run typecheck` 均通过；真实点击体验仍需新包真机确认。
- 当前阶段统计：`PASS` 2、`FAIL` 4，通过率 33.3%（2/6），Windows 执行覆盖率 9.8%（6/61）。

### P12-MI-005 页面栏目标题重复伪序号

- Windows 真机反馈：多个页面显示重复的 03/05/06 等编号，但这些值是硬编码装饰文案，没有导航或业务含义；G-C01 为 `FAIL`。
- 影响：七个共享页面标题含有误导信息，功能不受影响；Windows 与 macOS 共用同一 renderer。
- 小范围修复：统一移除连接、音乐库、艺术家、搜索、收藏、歌单和设置页面眉题中的数字与斜线，仅保留栏目名称。
- 当前状态：`RETEST`。按用户要求等待本批问题全部修复后统一构建并真机复验。
- 自动验证：Node.js 22.21.1 下 `tests/unit/app-shell.test.ts` 4/4 通过，覆盖七个页面眉题及无斜线约束。
- 当前阶段统计：`PASS` 2、`FAIL` 5，通过率 28.6%（2/7），Windows 执行覆盖率 11.3%（7/62）。

### P12-MI-006 艺术家完整索引重复慢请求

- Windows 真实服务器反馈：公共 `getArtists` 首次完整索引响应较慢；原页面成功缓存仅 30 秒，切页或重新聚焦可能再次发送全量请求；B-03 为 `FAIL`。
- 影响：大型音乐库的艺术家页面等待时间和服务端负载。列表已经虚拟渲染，主要瓶颈不在 DOM 行数。
- 小范围优化：同一连接会话内持续复用成功索引并禁用聚焦重取；断开连接、退出账号或网络配置变化时继续清空。首次请求仍是协议规定的全量请求。
- 当前状态：`RETEST`。需在新包中确认首次加载，并在切页、等待和重新聚焦后确认没有重复等待。
- 自动验证：Node.js 22.21.1 下 `tests/unit/library-ui.test.ts` 3/3 通过，其中覆盖同一 QueryClient 卸载并重新打开艺术家页面只调用一次 `listArtists`；`npm run lint` 与 `npm run typecheck` 通过。

### P12-MI-007 按钮点击光标一致性

- Windows 真机反馈：可点击按钮没有统一显示小手；G-C02 为 `FAIL`。
- 影响：鼠标交互提示不一致，不影响实际点击或键盘操作。
- 小范围修复：所有可用原生按钮使用 `pointer`，禁用按钮使用 `not-allowed`；更具体的连接等待状态仍使用 `wait`。
- 当前状态：`RETEST`。按用户要求等待本批问题全部修复后统一构建并真机复验。
- 自动验证：真实 `base.css` 注入 JSDOM 后的计算样式测试通过；与艺术家缓存合并运行 2 文件、4/4 通过，`npm run lint` 与 `npm run typecheck` 通过。
- 当前阶段统计：`PASS` 2、`FAIL` 7，通过率 22.2%（2/9），Windows 执行覆盖率 14.3%（9/63）。

### P12-MI-008 真实服务器播放记录同步失败

- Windows 真机观察：播放真实歌曲时界面出现“播放记录暂时未同步；音乐播放不受影响。”；C-18 为 `FAIL`，也构成 RC-MA-002 的真实失败证据。
- 代码确认：播放记录功能已实现；进入 playing 后发送 `submission=false`，累计真实播放达到曲长 50% 与 240 秒中较小者或收到 ended 后发送 `submission=true`。失败提示只在 `scrobble` 请求被拒绝或发生网络错误时出现，后续成功上报会清除提示。
- 影响：当前失败的 now-playing 或 submission 可能没有进入服务器统计；音乐播放本身继续进行。
- 当前状态：`OPEN`。没有脱敏诊断前不能判断是 HTTP 状态、12 秒超时、服务端协议差异还是权限问题，也不能将其标为已修复。
- 重试边界：当前队列项的每种上报只尝试一次，不对未知结果盲目重试，避免服务器已写入但客户端未收到响应时造成重复计数。
- 当前阶段统计：`PASS` 2、`FAIL` 8，通过率 20.0%（2/10），Windows 执行覆盖率 15.6%（10/64）。

### P12-MI-009 播放栏当前歌曲封面

- Windows 真机反馈：播放器底栏只显示音乐符号，没有显示当前歌曲已有封面；C-19 为 `FAIL`。
- 影响：降低播放器中的当前歌曲视觉识别，不影响播放和封面安全边界。
- 小范围修复：有封面时复用当前歌曲已有的受限 `coverUrl`，无封面显示音乐符号、未选歌显示 Sonavi 占位符；不新增 API 或上游地址访问。
- 当前状态：`RETEST`。按用户要求等待本批问题全部修复后统一构建并真机复验。
- 自动验证：Node.js 22.21.1 下播放器定向回归 15/15、`npm run lint` 与 `npm run typecheck` 均通过；真实封面加载仍需新包真机确认。
- 当前阶段统计：`PASS` 2、`FAIL` 9，通过率 18.2%（2/11），Windows 执行覆盖率 16.9%（11/65）。

### P12 本批修复统一 Windows 包（2026-09-17）

- 范围：包含 P12-MI-001～P12-MI-007 与 P12-MI-009 的待复验修正；P12-MI-008 scrobble 失败仍为 `OPEN`，音频磁盘缓存未纳入 P12。
- 自动闸门：Node.js 22.21.1 下 `npm run lint`、`npm run typecheck`、`npm test`（25 文件、130/130）和 `npm run build` 全部通过；只有既有 Zod PURE 注释位置警告。
- Windows 构建：`npm run build:win` 通过，生成未签名 `0.1.0-rc.4` x64 NSIS；没有发布或上传。
- 包验证：`npm run verify:package -- win-x64` 通过；NSIS 112,788,943 字节，SHA-256 `6fc49135d56aabdb7c8a02f6a66c4509804e0356ab23b415fe127e38a2d270b8`；ASAR 1,866,755 字节，应用标识 `com.sonavi.desktop`，最低系统 Windows 11，签名状态 `unsigned`。
- 该包只具备自动化与结构验证证据；P12 真机状态在用户完成本轮复验前不改为 `PASS`。

### P12-MI-010 专辑列表滚动位置恢复

- Windows 真机反馈：从专辑详情返回后列表回到顶部；C-20 为 `FAIL`。
- 影响：长专辑列表中需要重新滚动并寻找刚查看的专辑；分页数据本身仍在查询缓存中。
- 小范围修复：首页“最近添加”和“全部专辑”从当前列表打开详情时保存 workspace 滚动位置，详情切换到顶部；点击返回并完成 DOM 更新后恢复原位置。外部入口直接打开详情不使用无关旧位置。
- 当前状态：`RETEST`。2026-09-17 11:08 启动的统一测试包不包含此后新增修复，需下一统一包真机复验。
- 自动验证：Node.js 22.21.1 下 `tests/unit/library-ui.test.ts` 5/5、`npm run lint` 与 `npm run typecheck` 均通过；参数化覆盖 `newest` 首页和 `alphabeticalByName` 全部专辑。
- 当前阶段统计：`PASS` 2、`FAIL` 10，通过率 16.7%（2/12），Windows 执行覆盖率 18.2%（12/66）。

### P12-MI-011 页面切换滚动位置恢复

- Windows 真机反馈：切换到其他栏目再返回专辑等页面后，原滚动位置丢失；F-10 为 `FAIL`。
- 影响：浏览长列表时切页后需要重新寻找离开前的内容，页面间的工作上下文无法保留。
- 小范围修复：应用外壳以页面为键保存共享 workspace 的滚动位置，专辑和艺术家详情使用独立键，艺术家内部虚拟列表单独保存位置；切换页面或详情后等待 Vue 完成 DOM 更新再恢复。设置页不保存且每次进入置顶；连接、断开和忘记账号时清空位置，避免跨会话继承。
- 当前状态：`RETEST`。2026-09-17 11:08 启动的统一测试包不包含 MI-010、MI-011，需下一统一包真机复验。
- 自动验证：Node.js 22.21.1 下最新滚动定向测试 11/11、全量 Vitest 26 文件/137 项、`npm run lint` 与 `npm run typecheck` 通过；覆盖专辑位置恢复、设置始终置顶和艺术家内部列表位置恢复。按用户要求本轮未重新构建或启动应用。
- 当前阶段统计：`PASS` 2、`FAIL` 11，通过率 15.4%（2/13），Windows 执行覆盖率 19.4%（13/67）。

### P12-MI-012 艺术家到专辑的导航上下文

- Windows 真机反馈：搜索并打开艺术家详情后，再打开其专辑会把左侧激活项切为“专辑”；专辑返回按钮进入全部专辑列表；F-11 为 `FAIL`。
- 影响：用户无法沿原浏览路径返回艺术家详情，且艺术家详情的滚动位置丢失。
- 小范围修复：从艺术家详情打开专辑时保留艺术家为当前导航栏目和原艺术家 ID；详情按钮显示“返回艺术家详情”，返回后恢复原艺术家详情位置。从首页、专辑、搜索专辑和收藏专辑直接进入时继续使用原有专辑路径。
- 请求行为：艺术家来源的专辑详情只请求目标专辑，不再因复用页面组件额外请求完整专辑列表。
- 当前状态：`RETEST`。当前已启动的统一测试包不包含 MI-010～MI-012，需下一统一包真机复验。
- 自动验证：Node.js 22.21.1 下定向测试 11/11、全量 Vitest 25 文件/134 项、`npm run lint`、`npm run typecheck` 与生产构建均通过；构建仅有既有 Zod PURE 注释位置警告。
- 当前阶段统计：`PASS` 2、`FAIL` 12，通过率 14.3%（2/14），Windows 执行覆盖率 20.6%（14/68）。

### P12-MI-013 专辑详情歌曲列表内部滚动

- Windows 真机反馈：专辑详情滚动歌曲时整个页面一起滚动；B-11 为 `FAIL`。
- 影响：长专辑浏览时标题、返回/收藏按钮和专辑信息离开视野，返回操作不便。
- 小范围修复：仅在专辑详情状态关闭 workspace 外层滚动；详情容器占满播放器上方空间，标题、操作区和专辑摘要固定，歌曲列表独立纵向滚动并隔离滚动边界。歌曲列表增加可访问名称和键盘焦点，列表页行为不变。
- 当前状态：`RETEST`。当前已启动的统一测试包不包含 MI-010～MI-013，需下一统一包真机复验。
- 自动验证：Node.js 22.21.1 下相关定向测试 14/14、全量 Vitest 25 文件/135 项、`npm run lint`、`npm run typecheck` 与生产构建均通过；构建仅有既有 Zod PURE 注释位置警告。
- 当前阶段统计：`PASS` 2、`FAIL` 13，通过率 13.3%（2/15），Windows 执行覆盖率 21.7%（15/69）。

### P12-MI-014 搜索显式提交

- Windows 真机反馈：搜索应改为按 Enter 或点击搜索按钮后执行，不应在输入停顿后自动请求。
- 小范围修复：移除 300ms 输入防抖，将输入关键词与已提交关键词分离；Enter 和搜索按钮共用提交函数，空白输入禁用按钮且不会搜索。既有分页、取消、加载、空、错误和重试状态保持不变。
- 自动验证：Node.js 22.21.1 下新增搜索面板定向测试 1/1、`npm run lint`、`npm run typecheck` 与全量 Vitest 26 文件/136 项通过。
- 当前状态：`RETEST`。按用户要求未重新构建或启动应用，当前运行包不包含该修复。

### P12-MI-015 艺术家列表单一滚动容器

- Windows 真机反馈：艺术家列表已有内部滚动条，但外层 workspace 仍出现第二条滚动条。
- 小范围修复：只在艺术家列表态关闭 workspace 外层滚动，让页面占满播放器上方空间；虚拟列表伸缩填充剩余高度并通过 ResizeObserver 动态计算可见行。艺术家详情仍沿用正常 workspace 滚动。
- 可访问性：内部列表支持键盘聚焦并提供“艺术家列表”名称，滚动边界限制在列表内。
- 自动验证：Node.js 22.21.1 下相关定向测试 15/15、`npm run lint`、`npm run typecheck` 与全量 Vitest 26 文件/137 项通过。
- 当前状态：`RETEST`。未重新构建或启动应用，当前运行包不包含该修复。

### P12-MI-016 首页与专辑显式分页

- 用户要求：首页和专辑使用 shadcn-vue Pagination，不再依赖滚动到底部自动续载。
- 实现：通过官方 shadcn-vue CLI 加入 Pagination 源码并保留现有 Button；按项目已有 `@lucide/vue`、中文界面和 `exactOptionalPropertyTypes` 规则适配组件。`LibraryPanel` 每页查询 30 张，查询键加入页码；应用外壳分别保存首页与专辑当前页，翻页置顶，详情返回保留页码。
- 协议边界：`getAlbumList2` 响应没有总数，只提供 `hasMore`，因此分页器仅展示已经确认的页以及下一可用页，不伪造总页数。
- 自动验证：Node.js 22.21.1 下分页定向测试 7/7、与应用外壳合并 13/13；`npm run lint`、`npm run typecheck`、全量 Vitest 26 文件/139 项均通过。Electron E2E 脚本已改为点击下一页、验证末页禁用并返回第一页，但本轮按用户要求未构建、未启动应用，也未执行 Electron 冒烟。
- 当前状态：`RETEST`。当前运行测试包不包含该改动。

### P12-MI-017 Sonner 错误提醒与二次确认

- 用户要求：错误提醒和二次确认使用 shadcn-vue Sonner，并参考 vue-sonner 官方 API。
- 实现：通过官方 shadcn-vue CLI 加入 Sonner 源码和锁定版 `vue-sonner`，在应用根节点加载官方 CSS 并挂载唯一 Toaster；组件颜色、圆角、字体和 action/cancel 按钮复用 Sonavi tokens。统一通知工具提供稳定 ID 的错误 toast、响应式错误监听及 Promise 化确认。
- 覆盖范围：连接、应用启动/账号操作、设置、收藏/歌单写入、音乐库/专辑/艺术家/搜索/收藏/歌单/歌词查询、播放错误及播放记录同步。加载失败状态卡保留重试入口，避免 toast 消失后页面失去恢复路径。
- 二次确认：删除歌单与退出并忘记账号不再使用 `window.confirm`；Sonner 持续显示确认/取消，取消、关闭或自动关闭均返回 false，确认后才进入既有服务调用，并阻止重复触发。Electron E2E 已从原生 dialog 接受改为点击 Sonner action。
- 自动验证：Node.js 22.21.1 下相关定向 6 文件/20 项、全量 Vitest 28 文件/144 项、`npm run lint` 和 `npm run typecheck` 全部通过。本轮未构建、未启动应用、未执行 Electron 冒烟。
- 当前状态：`RETEST`。当前运行测试包不包含该改动。

### P12-MI-018 页面会话缓存与当前视图刷新

- 用户要求：切换页面时不要整体刷新，提供明确刷新按钮，减少对服务器的频繁请求。
- 实现：应用外壳以 `KeepAlive` 保留首页、专辑、艺术家、搜索、收藏和歌单实例；设置页继续按进入时读取本地设置。上述数据查询改为当前连接会话内保持新鲜，禁用挂载和窗口聚焦自动重取，搜索输入/结果与歌单详情不会因栏目切换丢失。
- 刷新范围：首页/专辑只重取当前 30 张分页或当前专辑详情；艺术家、收藏和歌单只重取当前列表或详情；搜索只重取已提交结果。按钮在请求中禁用并显示“正在刷新…”，不清空其他页面缓存。
- 一致性边界：收藏和歌单写操作继续失效相关服务器事实；网络设置变化清查询并轮换页面缓存；恢复/解锁、断开和忘记账号继续走既有清理流程，因此不会跨账号或旧网络上下文复用。
- 自动验证：Node.js 22.21.1 下定向测试 4 文件/21 项、全量 Vitest 28 文件/146 项、`npm run typecheck` 通过；ESLint 首轮只发现并修正 1 处模板换行格式，修正后通过。覆盖查询缓存复用、手动刷新只增加一次当前请求，以及切页后搜索条件和结果不丢失。
- 当前状态：`RETEST`。按用户要求未构建、未重启或打开新包，当前运行测试包不包含该改动。

### P12-MI-019 shadcn-vue 基础交互组件统一

- 用户要求：通用 UI 功能优先直接使用项目持有的 shadcn-vue 组件，减少原生标签与手写基础控件并存。
- 实现：通过官方 shadcn-vue CLI 引入 Input、Checkbox、Label、Slider 与 AlertDialog，并以官方完整 Select 组件族替换原简化封装；组件按 Sonavi tokens、`@lucide/vue` 和 `exactOptionalPropertyTypes` 适配，CLI 自动放宽的依赖版本范围已恢复为精确锁定。连接、搜索、歌单、设置、歌词和播放器完成迁移；Sonner 只处理通知，删除歌单与退出并忘记账号使用 AlertDialog。
- 保留边界：左侧导航、专辑/艺术家/歌单实体入口、队列曲目和虚拟列表行属于业务组件，继续使用语义化原生按钮，不为形式统一套用通用 Button。Slider 提交到 AudioEngine 前将 seek 归一化到毫秒精度、音量归一化到百分之一，避免转码 `timeOffset` 浮点尾差。
- 自动验证：Node.js 22.21.1 下 `npm run lint`、`npm run typecheck`、`npm test`（28 文件/147 项）、`npm run build` 全部通过。Windows 源码 Electron 完整冒烟通过，覆盖连接 Checkbox、显式搜索、歌单 Checkbox、设置 Select 持久化、原始与 MP3 转码 Slider seek、诊断、生命周期、队列恢复和凭据恢复/删除；构建仅有既有 Zod PURE 注释位置警告。
- 当前状态：`RETEST`。未重新生成 Windows 安装包；macOS Intel x64 与 Apple Silicon arm64 实机均未验证。

### P12-MI-020 播放器布局与艺术家缓存页重绘

- Windows 源码预览反馈：shadcn-vue Slider 的进度/音量滑块圆点掉到轨道下方；播放控制区被左右不对称内容推离窗口中心；艺术家页从 `KeepAlive` 恢复时列表偶发空白，滚动后才重绘。
- 修复：取消 `.player-bar span` 对 Slider 根节点 `display:flex` 的覆盖；播放器改为对称的“歌曲区 / 控制区 / 工具区”三列网格；艺术家虚拟列表在 `onActivated` 后重新同步滚动位置与视口高度，列表行改用绝对 `top` 定位以避免 Chromium 恢复后的延迟合成。
- 自动验证：Node.js 22.21.1 下 `npm run lint`、`npm run typecheck`、`npm test`（28 文件/148 项）和 `npm run test:e2e` 全部通过。Electron 实渲染断言确认两个 Slider 圆点与轨道中心对齐，播放控制区与播放器几何中心偏差不超过 1px；艺术家导航、详情和专辑返回链路通过。
- 当前状态：`RETEST`。Windows 源码 Electron 已验证；真实大型艺术家索引和 macOS 两架构实机仍未验证。

### P12-MI-021 危险操作确认与通知关闭位置

- 用户要求：清空封面缓存和断开连接都必须二次确认；Sonner 通知的关闭按钮从左上移到右上。
- 实现：两项操作均复用项目持有的 shadcn-vue `AlertDialog`，取消时不调用 IPC，确认后才执行；对话框明确说明本地缓存、服务器音乐和加密凭据的边界。Toaster 使用 vue-sonner 官方 `closeButtonPosition="top-right"` 属性。
- 自动验证：Node.js 22.21.1 下 lint、typecheck、28 文件/148 项 Vitest、生产构建与 Windows 源码 Electron 完整冒烟均通过。E2E 验证关闭按钮 `data-close-button-position=top-right`，并实际确认清空缓存与断开连接流程。
- 当前状态：`RETEST`。Windows 源码 Electron 已验证；未生成新安装包，macOS 实机未验证。

### P12-MI-022 封面并发、专辑重试诊断与连续 scrobble

- 真实证据：首份诊断中 28 个 `getCoverArt` 在约 10 ms 内发起，`getAlbumList2` 呈默认多次重试；随后用户提供的界面记录确认 `operation=scrobble`、无 HTTP 状态、12014 ms、`timeout`。因此 scrobble 已进入传输层，但真实超时根因仍无法仅凭客户端日志唯一归因。
- 实现：专辑网格图片使用 `loading=lazy`、异步解码和低 fetch priority，只加载可视区域附近封面；main 的媒体协议对缓存未命中的封面上游读取设置全局 6 并发，并在完成、取消、错误或会话撤销时释放槽位。`getAlbumList2` 显式设为最多一次自动重试，手动重试重新计数。
- 诊断：导出结构升级为 schema v2；专辑列表 API 条目增加经白名单过滤的 `listType/page/size` 与 1 起始尝试序号，不记录 URL、资源 ID、凭据或响应正文。设置页同步显示这些字段。
- 播放上报：修复队列项变化时重置后立即返回的问题；如果新歌曲第一次被观察到时已经是 `playing`，现在立即发送独立 now-playing，即使上一首请求超时也不会被其状态阻断。未知结果仍不自动重试，以免服务器实际已写入时重复计数。
- 自动验证：Node.js 22.21.1 下 lint、typecheck、全量 Vitest 28 文件/153 项、生产构建和 Windows 源码 Electron 完整冒烟通过；网络诊断、OpenSubsonic 客户端、媒体协议、播放上报和专辑 UI 定向测试 5 文件/59 项通过，专辑 UI 新增重试/尝试序号后单文件 10 项通过。E2E 实际断言诊断页显示 `getAlbumList2 · listType=newest,page=1,size=30 · 第 1 次` 与 `scrobble` 条目；构建只有既有 Zod PURE 注释位置警告。
- 当前状态：`RETEST`。Windows 真实服务器需确认封面峰值、每页最多两次 `getAlbumList2`、切歌立即出现新的 scrobble 条目，并继续定位服务端 12 秒无响应；macOS Intel/arm64 未验证。

### P12-MI-023 脱敏缓冲事件与固定项目外链

- 用户要求：诊断中增加 `buffer-start` / `buffer-end` 及持续时间，不记录歌曲 ID、URL 或凭据；点击 Logo 区域通过系统浏览器打开 Sonavi GitHub。
- 实现：播放状态控制器只在有当前队列项且进入 `buffering` 时发送一次开始，退出缓冲、切歌或销毁时发送一次结束并计算单调时钟持续时间。跨 IPC 的数据只有 `{ event, durationMs }`；main 写入独立 `playback-buffer` 阶段，导出 schema 升级为 v3。
- 安全边界：Zod strict schema 限制事件枚举、开始时长必须为 0、结束时长为 0～3,600,000 ms 整数，任何 `trackId`、URL、会话或任意扩展字段都拒绝。Logo preload 方法无参数，main 使用固定 HTTPS 常量调用系统浏览器；renderer 仍不能发起任意外链或新窗口。
- 自动验证：Node.js 22.21.1 下定向 3 文件/19 项、lint、typecheck、全量 Vitest 29 文件/157 项、生产构建和 Windows 源码 Electron 完整冒烟通过；覆盖缓冲重复事件去重、切歌结束/重开、持续时间、上报失败不影响播放、身份字段拒绝，以及 Logo 按钮只调用无参数受限方法。E2E 进一步确认带 `trackId` 的 IPC 被拒绝，设置页显示 `buffer-end · 1234 ms`，Logo 控件具有明确可访问名称；构建只有既有 Zod PURE 注释位置警告。
- 当前状态：`RETEST`。Windows 真实网络缓冲和点击 Logo 后系统默认浏览器打开仍待人工复验；macOS Intel/arm64 未验证。

## P13 稳定性修复（2026-09-18）

### P13-CR-001 FLAC 原始流 seek/切歌取消上游请求

- 人工复现：Windows 11 x64 当前源码预览，`audio/flac` 原始流，多次点击进度条后进入缓冲，切歌未恢复。
- 日志证据：13:05:09 导出的 schema v3 脱敏日志含 200 条记录；12:52:53 的原始 FLAC 流为 HTTP 206 / `cancelled`，12:53:42 开始的缓冲持续 130456 ms，12:55:56 最后一条 `buffer-start` 到导出时已持续 553099 ms 且没有 `buffer-end`。
- 根因：进度 Slider 未保存拖动中的 `update:modelValue`；下游取消媒体流时上游 fetch 的 `AbortSignal` 仍为 false；“上一首”在当前进度超过 3 秒时被隐式改为重播当前曲目。
- 回归证据：Slider 测试在修复前期望 4.2 却得到 0；媒体协议期望 `aborted=true` 却得到 false；seek 后上一首期望 `one` 却仍为 `two`。
- 最小修复：Slider 拖动时保留临时值、松手 seek 一次；消费者 cancel 时主动 `abortController.abort()`；“上一首”不再根据当前时间改变语义。
- 修复后定向测试：`tests/unit/player-store.test.ts` 19/19，`tests/unit/media-protocol.test.ts` 17/17。
- 完整闸门：Node.js 22.21.1；`npm run lint` 通过；`npm run typecheck` 通过；`npm test` 为 29 文件/159 项全通过；`npm run build` 通过，只有既有 Zod PURE 注释位置警告。
- 预览：旧进程已停止，修复后的 Windows 源码预览已重新启动。
- Windows 复验：`PLAY-02` 已由用户在同一轮真实服务器测试中标记 `PASS`，问题关闭；macOS Intel x64 与 Apple Silicon arm64 实机仍未验证。

### P13-CR-002 深色连接表单输入对比度

- 人工复现：Windows 11 x64 深色主题，未连接页的服务器地址、用户名和密码为浅色文字叠在白色输入背景上。
- 根因：连接输入 CSS 背景硬编码为 `#fff`，前景和 placeholder 则跟随深色主题 token。
- 修复前回归证据：样式测试期望 `var(--sonavi-canvas)`，实际为 `#fff`。
- 最小修复：连接输入框背景使用 `var(--sonavi-canvas)`，不改组件、布局、凭据处理或其他页面。
- 修复后定向测试：`tests/unit/interaction-style.test.ts` 5/5 通过。
- 完整闸门：Node.js 22.21.1；lint、typecheck、29 文件/160 项 Vitest 和生产构建通过；构建仅有既有 Zod PURE 注释位置警告。
- Windows 复验：深色模式下服务器地址、用户名与密码输入内容清晰可读，`P13-CR-002` 关闭；macOS Intel/arm64 未验证。

### P13-CR-003 保存播放设置误清空队列

- 人工复现：Windows 11 x64 当前源码预览，队列有当前歌曲时点击“保存播放与网络设置”，即使只切换播放策略，当前歌曲和队列也会被清空，导致 `PLAY-03` 无法继续验证转码 seek。
- 根因：`NetworkSettingsUpdateResult.connectionsReset` 已正确区分代理变化，但 `SettingsPanel` 丢弃该值并无条件通知应用外壳；外壳无条件执行 `player.stop()`、清查询和轮换页面缓存。
- 修复前回归证据：模拟保存结果为 `connectionsReset=false`，测试观察到 `player.stop()` 仍被调用一次。
- 最小修复：`networkChanged` 事件携带 `connectionsReset`；只有值为 `true` 时执行既有停止与清理，普通播放设置保存保留队列和当前播放。
- 修复后定向测试：`tests/unit/app-shell.test.ts` 9/9；同时覆盖 `connectionsReset=true` 时仍调用一次停止。
- 完整闸门：Node.js 22.21.1；`npm run lint`、`npm run typecheck`、`npm test` 与 `npm run build` 全通过，Vitest 为 29 文件/161 项；构建只有既有 Zod PURE 注释位置警告。
- 预览：旧进程已停止，包含该修复的新 Windows 源码预览已启动。
- 第一轮 Windows 复验：保存后队列和当前歌曲均保留，但随后导出的 schema v3 日志显示 16:42:24.289 FLAC 流与两个封面请求在同一毫秒取消，433 ms 后开始缓冲，并出现 20762 ms、18320 ms 两段长缓冲。所有 API 与 scrobble 均为 HTTP 200。
- 补充根因：main 的设置 IPC 无视 `connectionsReset=false`，仍无条件取消搜索并撤销全部媒体请求和媒体句柄；队列 UI 因此保留了已失效的媒体 URL。修复前新增测试观察到 false 分支仍返回 true；修复后 false 分支零撤销，true 分支仍执行全部撤销。
- 补充修复闸门：相关 `network-policy`、`app-shell`、`media-protocol` 3 文件/31 项通过；Node.js 22.21.1 下 lint、typecheck、29 文件/162 项全量测试与生产构建通过，只有既有 Zod PURE 注释位置警告。包含补充修复的 Windows 源码预览已重启并由用户再次复验通过；macOS Intel/arm64 未验证。

### P13 结束时人工测试汇总

- `docs/CURRENT-MANUAL-TEST-CASES.md` 当前为 27 PASS、7 FAIL、0 BLOCKED、1 NOT TESTED。
- `PLAY-02` 通过并关闭 `P13-CR-001`；`PLAY-03` 的界面清空与底层媒体失效均经补充修复复验通过，`P13-CR-003` 关闭。
- 其余失败已登记为 `P13-MA-001`～`P13-MA-005` 与 `P13-MI-001`，未越过 Critical 优先级实施。
- P13 退出结论：Blocker 0、Critical 0；按阶段约束停止，不继续处理 Major/Minor，等待进入 P14。

## P14 剩余稳定性问题（2026-09-18）

### P13-MA-001 seek 后歌词自动滚动

- 复现：同步歌词 seek 后 `active` 行正确变化，但列表滚动位置不变。
- 根因：组件没有监听 `activeLineIndex` 并同步滚动 DOM。
- 修复：高亮索引变化且 DOM 更新后，将唯一 `aria-current=true` 的歌词行以 `block=center`、`inline=nearest` 滚入可视区。
- 回归：修复前第三行高亮而 `scrollIntoView` 调用为 0；修复后 `tests/unit/lyrics-panel.test.ts` 4/4，lint、typecheck、29 文件/163 项全量测试通过。
- 状态：Windows 11 x64 真机 `PASS`；macOS Intel/arm64 未验证。2026-09-18 在真实同步歌词中 seek 到 170.6 秒，高亮索引 0→27 且新行位于可视区。

### P13-MA-002 全页面点击外部关闭队列

- 复现：队列展开后，播放器底栏内的外部点击可以关闭，但主内容或侧栏点击无效。
- 根因：外部点击判断只绑定到播放器 footer，应用其余区域不在事件冒泡路径中。
- 修复：在 PlayerBar 生命周期内向 document 注册/移除同一点击判断；队列面板内部和队列按钮继续排除，播放器内部行为不变。
- 回归：修复前主页面模拟按钮点击后队列仍存在；修复后播放器 20/20、lint、typecheck、29 文件/164 项全量测试通过。
- 状态：Windows 11 x64 真机 `PASS`；macOS Intel/arm64 未验证。19 项真实队列展开后点击主内容标题，面板立即收起。

### P13-MA-003 栏目详情状态隔离

- 复现：艺术家详情切走再返回会回到列表；艺术家来源专辑切到“专辑”栏仍显示该详情。
- 根因：多个栏目共用一个专辑 ID，且导航离开艺术家时清空唯一艺术家 ID。
- 修复：首页、专辑、艺术家分别保存专辑选择，艺术家选择仅由栏内返回或会话结束清理；未引入路由或重构页面。
- 回归：修复前艺术家栏返回时 ID 为 null；修复后应用外壳 10/10、lint、typecheck、29 文件/165 项全量测试通过。
- 状态：Windows 11 x64 真机 `BLOCKED`；macOS Intel/arm64 未验证。艺术家全量索引等待 90 秒仍不可用，收藏无艺术家，通配搜索前 12 个艺术家均无可见专辑，无法重建原跨栏目路径；未观察到修复反例。

### P13-MA-004 删除队列项后保持面板展开

- 人工证据：Windows 真机删除队列歌曲后面板同时关闭；当前 happy-dom 自动环境中删除当前项和非当前项均未重现关闭。
- 边界修复：队列面板显式停止点击冒泡，避免 Chromium 删除目标节点后的事件继续进入 footer/document 外部点击判断。
- 回归：删除非当前项后队列为 two 项、删除当前项后安全保留替代项，两个步骤中面板均存在；播放器 21/21、lint、typecheck、29 文件/166 项全量测试通过。
- 状态：Windows 11 x64 真机 `PASS`；macOS Intel/arm64 未验证。真实队列删除非当前项和当前项后面板均保持展开，数量 19→18→17。

### P13-MA-005 断开后使用系统加密账号重新连接

- 复现：断开连接保留了 main 中的加密凭据，但连接页只有空白手工表单，必须重新输入。
- 安全修复：仅当应用已知当前账号为 encrypted 持久化时显示重新连接按钮；点击调用现有无参数 restore IPC，任何服务器凭据都不回填表单、Pinia 或 renderer。忘记账号后标记清除。
- 回归：修复前断开后的应用文本没有该入口；修复后连接组件实际调用 restore、发出 connected，密码框仍为空。相关 2 文件/11 项、lint、typecheck、29 文件/166 项全量测试通过。
- 状态：Windows 11 x64 真机 `PASS`；macOS Intel/arm64 未验证。断开后表单三项均为空，安全重连入口成功恢复真实会话。

### P13-MI-001 侧栏按钮聚焦后的设置快捷键

- 复现：点击侧栏导航后焦点留在 button，`Ctrl+,` / `Cmd+,` 被通用交互控件忽略规则过滤。
- 修复：设置快捷键只忽略文字输入、选择与可编辑区域；空格播放仍使用原有更宽的按钮/链接忽略规则。
- 回归：修复前按钮目标返回 false；修复后按钮目标匹配当前平台设置快捷键，input 仍不匹配。定向 4/4、lint、typecheck、29 文件/166 项全量测试通过。
- 状态：Windows 11 x64 真机 `PASS`；macOS Intel/arm64 未验证。侧栏“艺术家”按钮保持焦点时，`Ctrl+,` 一次打开设置。

### P14 本轮结论

- 用户要求处理的 6 个逻辑问题均已完成最小修复和逐项完整 lint/typecheck/test；Windows 集中复验中 5 项通过、1 项因真实艺术家数据入口不可用而阻塞。
- 最终合并闸门：Node.js 22.21.1；`npm run lint`、`npm run typecheck`、`npm test`（29 文件/166 项）与 `npm run build` 全部通过；构建仅有既有 Zod PURE 注释位置警告。
- 预览：集中复验使用包含全部 6 项修复的 Windows 当前源码预览；复验结束后重新启动同一预览供后续继续测试。
- 没有实现格式展示、搜索布局、分页等功能增强，没有换库或引入 vue-router。

### P14 Windows 集中复验（2026-09-18）

- 环境：Windows 11 x64、当前源码 Electron 预览、Node.js 22.21.1、真实加密账号与真实 OpenSubsonic 服务器；未记录服务器地址、账号、凭据或媒体身份字段。
- `P13-MA-001`、`P13-MA-002`、`P13-MA-004`、`P13-MA-005` 与 `P13-MI-001` 均通过；对应 `PLAY-11`、`PLAY-05`、`PLAY-08`、`SET-02`、`LIFE-03` 已改为 `PASS`。
- `P13-MA-003` 未出现修复反例，但真实数据入口阻塞：艺术家全量索引 90 秒未显示，收藏无艺术家，`*` 搜索前 12 个艺术家均无可见专辑；`LIB-02`、`LIB-07` 改为 `BLOCKED`，不以单元测试代替真机结论。
- 当前人工汇总为 32 PASS、0 FAIL、2 BLOCKED、1 NOT TESTED；macOS Intel/arm64 全部仍为未验证。

## P15 macOS 播放日志稳定性修复（2026-09-19）

- 输入证据：用户导出的 schema v3 日志共 171 条，覆盖约 5 分钟。152 条正常；8 次 `getArtists` 在约 12 秒超时，一次 `audio/mpeg` 转码流在 102235 ms 后以 `net::ERR_HTTP2_PROTOCOL_ERROR` 中断，最后一个 `buffer-start` 到导出时约 16 秒未结束。108 次封面、4 次专辑列表与 5 次 scrobble 均成功。
- 代码修复：`getArtists` 使用单次 45 秒端点超时并关闭自动重试；连续缓冲 30 秒进入可恢复错误并释放旧宿主；`native` / `transcode-offset` 流错误按 queueEntryId 最多自动恢复一次；schema v4 在正文超时时保留状态、类型、响应头耗时和已读字节数。
- 定向验证：`opensubsonic-client`、`library-ui`、`network-diagnostics`、`html-audio-engine`、`player-store` 共 5 文件/72 项通过；新增 5 项核心回归。
- 完整验证环境：macOS 13.7.8 Intel x64，Node.js 22.19.0，npm 10.9.3，Electron 44.3.0。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node、web、test 三组通过。
- `npm test`：29 文件/172 项通过；新增覆盖超过导出上限后裁剪为 100 条时仍保持 schema v4。
- `npm run build`：通过；仅有既有 Zod PURE 注释位置警告。
- `npm run test:e2e`：最终完整通过，覆盖连接、音乐库、播放/seek、歌词、scrobble、收藏/歌单、转码、诊断、桌面生命周期、队列与凭据恢复/删除；启动样本 2052 ms，20 轮切页内存增量 52544 KiB、媒体请求 +0。首次运行在首页详情持久化处暴露旧测试假设，修正脚本明确等待已保留的“专辑详情”后复跑通过，没有放宽产品要求。
- 未验证：真实服务器的单次 45 秒艺术家索引、30 秒缓冲看门狗、一次自动恢复、HTTP/2 反向代理根因；Windows 11 x64 与 macOS arm64 实机。

## P12 流程重走：当前源码 macOS Intel x64（2026-09-19）

- 基线：`main` / `67126ea`；工作树开始时干净。没有回退旧 P12 起点，因此包含 P13～P15 的全部后续修复。
- 环境：macOS 13.7.8 Intel x64、Node.js 22.19.0、npm 10.9.3、Electron 44.3.0。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node、web、test 三组通过。
- `npm test`：29 文件/172 项通过。
- `npm run build`：通过；只出现既有 Zod PURE 注释位置提示。
- `npm run test:e2e`：受限沙箱内第一次因 Electron 进程无法启动而失败；在获准使用本机桌面环境后同一命令完整通过。启动样本 1504 ms；20 轮切页内存增量 55,792 KiB，媒体请求增量 0。
- `npm run build:mac:x64`：受限沙箱内因 `github.com` DNS 不可用而失败；获准联网取得缺失 Electron 缓存后成功生成未签名 DMG，没有发布或上传。
- `npm run verify:package -- mac-x64`：通过。DMG 135,241,299 字节，SHA-256 `5a37c6579b978d03c17607f9528d2fb05018dc14914c7cbb634929b9a24b17ec`；应用架构 x64、App ID `com.sonavi.desktop`、版本 `0.1.0-rc.4`、最低 macOS 13.0、签名状态 `unsigned`、ASAR 2,117,420 字节。
- `npm run test:e2e:package -- mac-x64`：完整通过。启动样本 1189 ms；20 轮切页内存增量 52,652 KiB，媒体请求增量 0。
- 已打开 `release/0.1.0-rc.4/mac/Sonavi.app` 进入人工矩阵；尚未把启动动作计入任何真实用例结果。
- 用户确认应用自动恢复加密账号并进入真实主界面；本轮 macOS Intel `A-01`、`A-06`、`UI-01` 为 `PASS`。该证据没有记录服务器地址、账号或凭据。
- 用户确认 `UI-02`、`UI-03`、`LIB-01`、`LIB-03`、`LIB-05` 均为 `PASS`：Logo 外链、栏目标题/按钮光标、首页与专辑独立分页、艺术家列表首次显示与缓存恢复、显式提交搜索均符合预期。
- `LIB-07` 为 `FAIL`：从搜索或收藏结果打开专辑都会错误激活“专辑”，返回进入全部专辑列表。已登记为 `P12R-MA-001`；没有网络错误，也未记录搜索词或资源身份信息。
- `LIB-02`、`LIB-04` 为 `PASS`：专辑详情内部滚动与返回位置、艺术家查询缓存/手动刷新均符合预期。
- `LIB-06` 的既有 `PASS` 已撤销并改为 `FAIL`：用户明确要求搜索结果中的艺术家详情保留“搜索”来源，而当前实现无条件激活“艺术家”。已登记为 `P12R-MA-002`，没有记录搜索词或资源身份信息。
- `PLAY-01`、`PLAY-02`、`PLAY-04`、`PLAY-05`、`PLAY-06`、`UI-04` 为 `PASS`：真实物理听音、暂停/继续、原始流前后 seek、上一首/下一首与快速连续切歌、队列定位/样式/关闭交互、主按钮/当前封面和播放器布局均符合预期。
- `PLAY-07`、`PLAY-08`、`PLAY-09` 为 `PASS`：自然播放/循环/随机、重复歌曲与队列修改、逐曲 scrobble 均符合预期。
- `PLAY-03` 为 `FAIL`：保存“MP3 兼容转码”后，从缓存专辑重新创建队列仍显示“原始音频”；手动刷新专辑后再次播放正确显示“兼容转码”。已登记 `P12R-MA-003`，该对照确认播放设置变化后携带旧媒体计划的查询缓存未失效；截图没有复制进仓库或记录歌曲身份信息。
- `PLAY-11` 为 `FAIL`：同步歌词自动居中时可见滚动条反复闪动；同步高亮、seek 定位、普通歌词和无歌词状态均正常。已登记 `P12R-MI-001`；可以隐藏视觉滚动条而保留滚动能力，尚未修改代码。
- 四项修复（待真机复验）：搜索/收藏专辑保留来源并返回原页面；搜索/收藏艺术家及其专辑保持来源并逐级返回；播放策略保存后重取所有缓存媒体查询但不停止当前播放/清空队列；歌词保留滚动能力并隐藏视觉滚动条。
- failure-first：修复前 `app-shell`、`network-policy`、`interaction-style` 定向运行有 5 项按预期失败；实现后 3 文件/23 项通过。
- 用户补充验收：保存兼容转码后优先切换当前歌曲；如果服务器不支持按当前进度换流，至少下一曲必须转码。新增受限队列播放句柄刷新 IPC；不传递凭据、URL 或未校验对象，main 只接受会话 ID 与最多 1000 条受 schema 限制的队列元数据。
- 新增回归：播放器测试覆盖支持 `transcodeOffset` 时从当前进度换流，以及不支持时保持当前流、下一曲转码；应用外壳测试覆盖设置保存触发队列刷新、缓存重取且不停止播放器。新增前 2 项 failure-first 失败，实现后定向 2 文件/35 项通过。
- 完整自动验证：`npm run lint`、`npm run typecheck`、`npm test`（29 文件/177 项）、`npm run build` 与获准后的 `npm run test:e2e` 均通过。E2E 直接确认只修改播放策略后当前播放器标签切换为“兼容转码”；首次包含新断言的完整运行在后段暂停队列持久化等待处出现一次时序失败，同命令立即完整复跑通过，最终源码冒烟启动样本 1124 ms。
- 修复后 macOS x64 包：`npm run build:mac:x64` 通过；`npm run verify:package -- mac-x64` 通过，DMG 135,242,879 字节，SHA-256 `cf4f8d7ef6c98a4c16ae732b5ec961df4e4f50fa989cd99bca753efbfc762efb`，应用 x64、最低 macOS 13.0、未签名、ASAR 2,125,527 字节。
- `npm run test:e2e:package -- mac-x64` 完整通过：启动样本 1137 ms，20 轮切页内存增量 57,736 KiB、媒体请求增量 0；连接、音乐库、播放/seek、歌词、收藏/歌单、转码、诊断、生命周期、恢复与凭据边界均通过 fixture 冒烟。
- 结论：`P12R-MA-001`、`P12R-MA-002`、`P12R-MA-003`、`P12R-MI-001` 从 `OPEN` 转为 `RETEST`；`LIB-06`、`LIB-07`、`PLAY-03`、`PLAY-11` 仍保留此前 `FAIL`，直到新包真实服务器/物理听音复验通过。
- `SET-01`、`SET-02`、`SET-03`、`SET-04`、`UI-05`、`LIB-08` 为 `PASS`。本机真实应用自动操作覆盖缓存确认的取消/执行、清理后封面重新加载、封面压力下播放进度持续、断开取消/确认、空表单安全重连、设置跨进程/重连保持、专辑诊断上下文和通知右上关闭。
- `SET-05` 实时隐私检查通过：诊断非空且不包含服务器值或敏感字段名；schema v4 已有自动回归证据。本轮没有控制原生保存对话框生成真实导出文件，因此人工导出部分为 `BLOCKED`。
- 执行环境：临时以 Electron 本地调试端口连接同一个 macOS x64 包和默认 userData，端口只监听 `127.0.0.1`；脚本只输出布尔结果。完成后已正常退出调试实例、确认端口关闭，并普通重开应用。
- 自动化结论：当前源码与本机未签名 macOS x64 包通过代码、构建、包元数据和 fixture Electron 闸门。
- 仍未验证：真实服务器登录/恢复、真实音乐库、物理听音、真实格式、macOS 菜单栏/Dock/媒体键、锁屏/睡眠、P15 的 45 秒艺术家索引和网络自动恢复；Windows 11 x64 与 macOS arm64 本轮也未执行。

## P16 歌曲格式展示（2026-09-19）

- 范围：只修改播放器当前歌曲的说明标签和对应测试；不增加端点、IPC、媒体请求或播放策略分支。
- failure-first：新增播放器组件回归后，旧实现得到“原始音频”而不是“FLAC · 原始音频”，定向测试按预期 1 项失败。
- 定向回归：`player-store` 与 `interaction-style` 共 2 文件/31 项通过，覆盖带 MIME 参数的 FLAC、M4A 到 MP3、异常非音频类型降级，以及既有布局样式。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node、web、test 三组通过。
- `npm test`：29 文件/178 项通过。
- `npm run build`：通过；仅有既有 Zod PURE 注释位置提示。
- `npm run test:e2e`：受限沙箱内因 Electron 无法启动而失败；获准在本机桌面环境运行同一命令后完整通过。冒烟直接断言 WAV fixture 在兼容模式下显示“WAV → MP3 · 兼容转码”；启动样本 1288 ms，20 轮切页内存增量 50,364 KiB、媒体请求增量 0。
- 该阶段当时未验证真实服务器的 MIME、MP3/AAC/M4A/FLAC/Opus/Ogg 实机标签与听音矩阵；2026-09-20 用户已确认 `PLAY-12` 为 `PASS`。本结果不替代未单独执行的平台发布验收；本阶段没有重新生成安装包，也没有发布或上传。

## P17 设置页安全重启（2026-09-19）

- 范围：新增无参数重启 IPC、main 单次 relaunch/quit、设置页说明与 AlertDialog；不增加 shell、命令行、任意路径或其他进程控制能力。
- failure-first：新 UI 用例找不到“重启 Sonavi”，生命周期控制器也没有 `requestRestart()`，两项按预期失败。
- 定向回归：设置页取消不调用 IPC、确认只调用一次；控制器连续收到两次请求仍只调用一次 relaunch 和一次 quit。相关 4 文件/18 项通过。
- 测试稳定性：新增用例最初插入历史 `app-shell` 文件后暴露旧 wrapper/查询未卸载造成的跨用例计数串扰；将新 UI 用例隔离，并让 `app-shell` 在清空 DOM 前统一卸载 wrapper。没有修改产品查询重试策略或放宽旧断言。首次并行全量运行及修正清理顺序前的两次运行均保留为失败证据；最终独立全量通过。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node、web、test 三组通过。
- `npm test`：30 文件/180 项通过。
- `npm run build`：通过；仅有既有 Zod PURE 注释位置提示。
- `npm run test:e2e`：受限沙箱内 Electron 无法启动；获准在本机桌面环境运行同一命令后完整通过。设置页实际打开重启确认并取消，随后完整连接、音乐库、播放、转码、诊断、生命周期、队列和凭据流程通过；启动样本 1389 ms，20 轮切页内存增量 61,288 KiB、媒体请求增量 0。
- 未验证：为避免打断整条自动冒烟，E2E 未点击“确认重启”；Windows 11 x64、macOS Intel x64 与 macOS arm64 的实际旧进程退出、新进程唯一启动及队列暂停恢复均待真机。未重新生成安装包，未发布或上传。

## P18 搜索结果布局与专辑歌曲数量（2026-09-20）

- 范围：搜索表单对齐、结果区布局、显式分页，以及首页/全部专辑/艺术家详情/搜索/收藏五类专辑列表的歌曲数量；不修改协议、main、preload、凭据、媒体流或服务端数据。
- failure-first：新增专辑元数据与搜索布局测试后，旧实现的四类组件覆盖五个入口时均缺少歌曲数量；完成首轮显示后再加入分页断言，旧滚动续载实现按预期找不到 `pagination-next`。
- 定向回归：`album-list-metadata` 5/5、`search-panel` 2/2 通过；分页交互验证第二页使用 offset 25、size 25，DOM 不保留第一页歌曲。长歌手名回归同时验证歌曲数量位于独立的非收缩元素中；修复后 lint、三组 typecheck 与该定向文件 5/5 再次通过。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node、web、test 三组通过。
- `npm test`：31 文件/186 项通过。
- `npm run build`：通过；仅有既有 Zod PURE 注释位置提示。
- `npm run test:e2e`：Windows 源码 Electron 完整通过；实测搜索输入框/按钮同高同顶、歌曲区与发现区同起点并排、搜索专辑显示 3 首歌曲、单页下一页禁用及 960×640 无应用级横向溢出。启动样本 515 ms，20 轮切页内存增量 29,892 KiB、媒体请求增量 0。
- 未验证：真实大型音乐库的多页搜索、五个专辑入口人工可读性、macOS Intel x64、macOS arm64 与新安装包。本轮未发布、未上传、未创建提交。

## P19 慢响应与封面队列治理（2026-09-20）

- 证据：用户提供的 schema v4 文件达到 200 条上限。18 次 API 中 13 次为正文超时，均保留 HTTP 200、JSON、2.2～5.5 秒响应头耗时和 0 正文字节；没有 4xx/5xx、认证、证书或一般网络错误。搜索 8 次超时呈两组默认四次尝试，收藏三次超时后第四次成功。181 条封面均成功，但旧总时长包含调度等待，最长约 18 分钟，不能直接当作单请求上游耗时。
- failure-first：搜索/收藏各观察到 4 次调用；同资源封面 URL 不复用；封面诊断缺少排队/上游字段；schema 仍为 v4；正文超时提示不准确；延迟封面组件不存在。6 个文件共 8 项按预期失败。
- 实现：搜索/收藏 `retry: false`；列表封面用 240px 预加载范围和停用清理；同会话/资源复用有界加密封面 URL；schema v5 增加 `queueMs/upstreamMs`；响应头后正文超时使用专门错误与建议。没有新增 IPC、服务器写入、URL/身份字段或媒体正文记录。
- 定向回归：6 文件/62 项通过。首次全量 32 文件/192 项中仅 2 条旧测试仍查找立即出现的 `<img>`，改为验证延迟组件及其 loading/decoding/fetchpriority 后相关 2 文件/12 项通过；没有放宽产品断言。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node、web、test 三组通过。
- `npm test`：32 文件/193 项通过；其中新增用例验证 KeepAlive 页面停用会移除封面请求，重新激活后继续等待进入预加载区域。
- `npm run build`：通过；仅有既有 Zod PURE 注释位置提示。
- `npm run test:e2e`：前两次分别因拆分歌手名/歌曲数后的旧精确文本定位、诊断 UI 只显示最近 20 条而失败；修正测试定位后第三次 Windows 源码 Electron 完整通过。最终启动样本 505 ms，20 轮切页内存增量 24,540 KiB、媒体请求增量 0；直接验证封面诊断同时含数字 `queueMs/upstreamMs`。
- Windows 真实服务人工复验：用户确认 `LIB-08` / `SET-05` 为 `PASS`。schema v5 文件共 106 条、44,613 字节，SHA-256 为 `6ea1c922a434ed0758f2ac0d60974229220e14af15e60e43bdc22f3753eab400`；94 条封面全部为 200/无错误，总耗时平均 2.63 秒、P95 4.27 秒、最大 4.99 秒，94 条均含 `queueMs/upstreamMs`。导出内容未发现禁止字段、HTTP URL、认证查询标记、认证请求头、资源身份或响应正文；用户同时确认封面加载期间界面可操作且播放不中断。
- 未验证：本文件没有 `search3` / `getStarred2`，不能证明搜索/收藏失败时每次只产生一个 API 请求；macOS Intel x64、macOS arm64、新安装包及服务端/反向代理同时间段日志仍未验证。本轮未发布、未上传、未创建提交。

## P20 搜索纵向布局与独立分页（2026-09-20）

- 范围：搜索结果排列、专辑/歌曲独立页码、搜索请求与返回 schema；不新增 IPC 通道、服务器写入、凭据、媒体流或私有 Navidrome API。
- failure-first：更新搜索面板断言后，旧实现仍传单一 offset、只有一个分页器，2 项按预期失败。
- 实现：结果按艺术家、专辑、歌曲上下排列；专辑与歌曲分页器分别改变 `albumOffset` / `trackOffset`，main 将后者映射到公共 `search3.songOffset`。一次请求同时取得当前组合，艺术家固定 offset 0；返回结构分别提供 `albumHasMore` / `trackHasMore`。
- 定向回归：相关 6 文件/57 项通过；新增 LibraryService 用例验证偏移量映射和两个末页状态后，独立分页 2 文件/7 项通过。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node、web、test 三组通过。
- `npm test`：32 文件/194 项通过。
- `npm run build`：通过；仅有既有 Zod PURE 注释位置提示。
- `npm run test:e2e`：Windows 源码 Electron 完整通过；根据用户截图新增 20px 分页上间距后，几何断言确认专辑网格/歌曲列表与各自分页器均至少相隔 20px，同时确认搜索纵向顺序、两个单页下一页禁用、专辑歌曲数量及 960×640 无横向溢出。启动样本 706 ms，20 轮切页内存增量 24,172 KiB、媒体请求增量 0。
- 人工复验：2026-09-20 用户确认 `LIB-09` 为 `PASS`，覆盖真实大型音乐库的搜索纵向布局、专辑/歌曲独立分页、分页间距与末页状态，以及五类专辑入口的歌曲数量。
- 未验证：未单独执行的 macOS Intel x64、macOS arm64 与新安装包仍保持未验证；本轮未发布、未上传、未创建提交。

## P21 系统托盘安全重启（2026-09-20）

- 人工结论：用户确认 `PLAY-12`、`LIB-08`、`SET-05`、`LIFE-06`、`LIB-02` 与 `LIB-07` 均为 `PASS`；Windows 当前源码人工清单至此全部完成，汇总为 37 PASS、0 FAIL、0 BLOCKED、0 NOT TESTED。
- 范围：只在共享托盘/菜单栏模板中增加“重启 Sonavi”，并调用既有 `DesktopIntegrationController.requestRestart()`；不新增 IPC、preload API、renderer 能力或任意进程参数。
- failure-first：新断言首先得到托盘菜单少一项的预期失败；实现后 `desktop-integration` 1 文件/5 项通过，同时验证重启和退出为独立动作。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node、web、test 三组通过。
- `npm test`：32 文件/194 项通过。
- `npm run build`：通过；仅有既有 Zod PURE 注释位置提示。
- `npm run test:e2e`：Windows 源码 Electron 完整通过；启动样本 608 ms，20 轮切页内存增量 47,192 KiB，媒体请求增量 0。
- 首轮开发预览：从 `electron-vite dev` 实例点击托盘重启后窗口空白；检查时 5173 无监听，新进程仍使用已失效的开发 renderer URL。该证据定位为测试启动方式问题，不以此冒充打包路径失败。
- Windows 人工复验：改用已构建、不依赖 5173 的 `electron .` 入口后，用户确认托盘重启后主界面正常显示与操作，真实播放正常；进程检查只存在一个 Sonavi Electron 主进程。Windows 当前构建入口记为 `PASS`。
- 设置页人工复验：用户确认取消分支不会重启，确认分支可安全重启并恢复可操作主界面；`LIFE-06` 在 Windows 记为 `PASS`。
- 音乐库收口复验：用户确认 `LIB-02` / `LIB-07` 为 `PASS`，覆盖专辑详情内部滚动与返回位置，以及六个数据页各自的位置、内容和查询复用。补充路径确认两级来源上下文正确；用户指出收藏上下文中“返回艺术家详情”易被理解为跳到顶级艺术家栏目，因此改为“返回艺术家专辑”，返回目标不变。
- 文案回归：failure-first 更新 3 个断言后，旧实现有 2 项按预期失败；实现后 `app-shell` 1 文件/11 项、lint、三组 typecheck、32 文件/194 项全量测试与生产构建通过。构建仅有既有 Zod PURE 注释位置提示；重启后用户目视确认“返回收藏”→“返回艺术家专辑”及逐级返回未发现问题。
- macOS Intel 补充证据：用户确认已在 Intel 真机试用当前版本且未发现问题；由于未逐项点名执行完整矩阵，本报告只记实机烟测通过，不外推每个用例。
- macOS Intel 重启复验：用户明确确认菜单栏“重启 Sonavi”未发现问题；单实例、加密账号、暂停队列与主界面恢复通过，`LIFE-06` / F-07 记为 `PASS`。
- 安装包人工验证：用户确认 Windows EXE（NSIS 安装程序）与 macOS x64 DMG 均能正常安装、启动、真实播放并卸载，账号/设置数据保留未发现问题，对应 G-W06 / G-M06 记为 `PASS`。本轮没有取得安装包文件名、哈希或构建提交，因此不能证明它们包含最新 `main`，也不外推签名/公证、图标或完整桌面集成。
- 未验证：macOS arm64 真机仍需验证。用户没有 Apple Silicon 实机，因此 arm64 保持“未验证”；本轮未生成或发布新安装包。

## v0.1.0-rc.5 发布前验证（2026-09-20）

- 版本与发布输入：`package.json` / lockfile 为 `0.1.0-rc.5`；`SONAVI_RELEASE_TAG=v0.1.0-rc.5 node scripts/prepare-release.mjs validate-tag` 通过。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node、web、test 三组通过。
- `npm test`：32 文件/194 项通过。
- `npm run build`：通过；只有既有 Zod PURE 注释位置提示。
- 本机源码 E2E：清理并重新下载官方 Electron 44.3.0 Windows 运行时后，当前桌面会话仍在 renderer 启动阶段出现 Playwright `Target crashed`，因此本地结果记为失败，不以此前通过记录覆盖。该现象没有在用户已完成的 Windows EXE 与 macOS x64 DMG 安装、启动、播放、重启和卸载人工验证中复现。
- 发布闸门：`v0.1.0-rc.5` 标签将由 GitHub Windows x64、macOS Intel x64 与 macOS arm64 原生 runner 重新执行 lint、typecheck、测试、依赖审计、源码 E2E、安装包构建、包验证和打包应用 E2E；任一 job 失败则不会创建 Pre-release。
- Release 结果：run `35517541553` 的三个原生 release gate 与发布 job 全部通过；`v0.1.0-rc.5` 已创建为非草稿、非 Latest 的 Pre-release，共七个附件：三个安装包、三个 manifest 与 610 字节的 `SHA256SUMS.txt`。地址：`https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.5`。
- 同提交 main run `35517517625`：Windows x64 与 macOS arm64 通过，macOS Intel 打包应用冒烟失败。失败文件显示测试预期“跨平台试音”，持久化索引已正确前进到“队列下一首”；原因是 4 秒 fixture 在预期标题读取与断开确认之间自然结束，旧断言比较了两个不同时间点的状态，而非队列保存错误。
- 稳定性修复：断开恢复段先点击暂停并等待“继续播放”，再读取预期标题、确认断开并检查持久化文件。既有单元测试已独立验证断开处理本身会调用暂停、保存队列、随后撤销会话，因此该修改不删除产品断言，也不改变播放器逻辑。
- 当前结论：`v0.1.0-rc.5` 已发布为明确标注未签名/未公证的候选测试版；自动门禁不等于 macOS arm64 实机验收，arm64 继续标为未验证。

## P22 应用单实例与重复启动唤醒（2026-09-21）

- failure-first：新增单实例生命周期测试后，旧代码因不存在单实例模块而稳定失败，证明此前没有相应行为边界。
- 定向回归：4 项通过，覆盖次实例退出且不注册监听、主实例重复唤醒、初始化阶段多次事件合并和退出时移除监听器。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node、web、test 三组通过。
- `npm test`：33 文件/198 项通过。
- `npm run build`：通过；只有既有 Zod PURE 注释位置提示。
- `npm run test:e2e`：Windows 源码 Electron 完整通过。冒烟隐藏当前窗口后，以运行中应用报告的真实 Electron 可执行文件和同一隔离 userData 启动第二进程；第二进程正常退出，主实例 BrowserWindow 数量为 1，窗口 ID/webContents ID 未变化且恢复可见，证明没有创建第二个 renderer 或 AudioEngine。其余连接、播放、收藏歌单、诊断、队列/凭据跨重启恢复和 safeStorage 往返继续通过；启动样本 614 ms，20 轮切页内存增量 30,956 KiB、媒体请求增量 0。
- 冒烟编写过程中的两次失败不属于产品回归：首次在第二进程退出后过早读取可见性；加入等待后仍失败，进一步确认 Windows Playwright 主进程的 `spawnfile` 是 `cmd.exe` 外壳而非 Electron。改为通过 `app.getPath('exe')` 获取真实可执行文件后，双启动检查通过。
- 远端结果：修复提交 `7a67f01` 已推送；`v0.1.0-rc.5` 标签更新到同一提交。release run `35553393327` 与 main run `35553362610` 的 Windows x64、macOS Intel x64、macOS arm64 均通过；release gate 包含 lint、typecheck、198 项测试、依赖审计、源码 Electron 冒烟、对应原生安装包构建/校验和打包应用冒烟。
- Release 核验：rc.5 仍为非草稿、非 Latest 的 Pre-release；三个安装包、三个 manifest 与 610 字节 `SHA256SUMS.txt` 共七个附件均在 2026-09-21 10:19～10:20（Asia/Shanghai）替换完成。
- 未验证：macOS Intel x64、macOS arm64 的真实重复启动，以及 Windows/macOS 新包人工安装入口的双启动。自动 runner 与包内冒烟不替代对应真机人工结论。

## P23 服务器管理（2026-09-21）

- 范围：本机多 profile 加密凭据、受限 IPC、连接页快速连接与“服务器”管理页；不新增协议端点、私有 Navidrome API、服务端写入、原生模块或第二 AudioEngine。
- failure-first：新增多 profile 存储与 v1 迁移用例后，旧 `CredentialStore` 因只支持单文件布尔保存且没有列表方法而按预期失败。
- 安全验证：`credentials.v2.json` 最多包含 20 个 UUID profile，每个密码单独加密；列表 schema 只允许 UUID、服务器地址、用户名和默认标记。safeStorage 不可用、解密失败或写入失败时不写明文；v1 只有在 v2 原子写入成功后才移除。
- 行为验证：服务测试覆盖成功切换后更新默认 profile、拒绝删除当前 profile，以及目标缺失/连接失败时保留原会话；组件测试覆盖添加、更新、切换、删除和密码不回填。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node、web、test 三组通过。
- `npm test -- --run`：35 文件、204 项通过；新增外壳用例验证添加表单保留当前会话且可取消返回。
- `npm run build`：通过；只有既有 Zod PURE 注释位置提示。
- `npm run test:e2e` 的构建与脚本分步执行：受限沙箱内 Electron GPU/renderer 子进程无法启动；获准在本机桌面环境执行同一构建产物后完整通过。新增流程在不先断开当前会话的情况下保存同地址不同用户名的第二账号、切换回首账号并删除非当前账号；完整旧流程继续通过。最终启动样本 569 ms，20 轮切页内存增量 38,860 KiB、媒体请求增量 0。
- 缺陷回收：首次管理流程发现 AlertDialog 自动关闭先于父组件普通 click 监听，导致候选 profile 被清空而未删除。确认事件改为 capture 阶段后，4 个确认相关测试与完整 Electron 冒烟通过；未放宽二次确认要求。
- 用户确认当前 Windows 源码测试未发现问题；真实多服务器完整人工矩阵与真实账号密码更新仍需按 `SET-06` 补齐。功能已进入提交 `c7423b5` 和重打后的 rc.5 三目标包。

## P24 深色模式歌词高亮对比度（2026-09-21）

- 复现与根因：同步歌词高亮使用 `--sonavi-accent-subtle`；深色 token `#4a3622` 与歌词面板 `#272a24` 的计算对比度约 1.28:1，符合用户“显示不清晰”的反馈。
- failure-first：新增样式断言期望跨主题强调色，旧实现稳定收到 `var(--sonavi-accent-subtle)` 并失败。
- 修复：只把高亮前景改为 `--sonavi-accent`，深色对比度约 5.15:1，达到普通文字 4.5:1 门槛；字重 650、时间同步、seek 定位和自动滚动保持不变。
- 定向验证：`interaction-style` 与 `lyrics-panel` 共 2 文件/11 项通过；新增测试同时校验 CSS 变量、字重和深色 token 对比度。
- 完整验证：`npm run lint`、三组 typecheck、35 文件/205 项测试与 `npm run build` 通过；构建只有既有 Zod PURE 注释位置提示。
- 用户确认当前 Windows 深色真实歌词目视复验未发现问题。macOS Intel x64、macOS arm64 仍未单独人工验证；功能已进入 `c7423b5` 和重打后的 rc.5 三目标包。

## P25 服务器切换二次确认（2026-09-21）

- failure-first：组件用例点击“切换”后期望尚未 emit，旧实现立即发出目标 profile ID，测试按预期失败。
- 实现：按钮改为打开项目持有的 AlertDialog；取消和关闭不执行切换，点击“确认切换”才 emit 严格 UUID。确认文案说明当前播放和失败保留语义，不新增 IPC 或凭据暴露。
- 定向验证：`server-management` 与 `app-shell` 共 2 文件/13 项通过，覆盖取消、确认、删除确认以及应用外壳既有行为。
- 完整验证：lint、三组 typecheck、35 文件/205 项测试和生产构建通过；Windows Electron 冒烟实际点击确认后完成添加、切换、删除及全部既有流程。启动样本 546 ms，20 轮切页内存增量 37,040 KiB、媒体请求增量 0。
- 用户确认当前 Windows 真实服务器切换确认未发现问题。macOS Intel x64、macOS arm64 仍未单独人工验证；功能已进入 `c7423b5` 和重打后的 rc.5 三目标包。

## v0.1.0-rc.5 服务器管理重打（2026-09-21）

- `c7423b5 feat(connection): add secure server management` 已推送到 `main`，`v0.1.0-rc.5` 标签更新到该提交。
- main run `35577259996`：成功。
- release run `35577304234`：Windows x64、macOS Intel x64、macOS arm64 的 lint、typecheck、205 项测试、依赖审计、源码 Electron 冒烟、安装包构建、包验证与打包应用冒烟全部成功；发布 job 成功。
- Release 核验：非草稿、Pre-release、不是 Latest，共七个新附件；Windows NSIS 112,829,351 字节，macOS x64 DMG 135,249,375 字节，macOS arm64 DMG 130,972,601 字节，另有三个 manifest 与 610 字节 `SHA256SUMS.txt`。
- 地址：`https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.5`。自动 runner 证据不外推为 macOS 两架构本轮真实服务器管理、歌词对比度或切换确认人工通过。

## P26 音乐库导航、内嵌搜索与艺术家分页（2026-09-25）

- 环境：macOS 13.7.8 Intel x64，NVM Node.js 22.19.0，npm 10.9.3，Electron 44.3.0。Electron 冒烟只使用 `127.0.0.1` 受控 fixture 与合成媒体，不读取真实服务或凭据。
- failure-first：`npm test -- --run tests/unit/app-shell.test.ts -t "连接后默认展示专辑"` 在旧实现上按预期失败，实际导航仍为“首页/搜索”且默认首页；实现后该行为改为默认专辑并移除两项旧导航。
- 契约与组件回归覆盖：三类独立 offset/count、歌曲空查询第 1/2 页、专辑列表与页内专辑搜索切换、艺术家空查询第 1/2 页与关键词搜索、来源详情链、收藏失效、搜索取消以及应用外壳默认页。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node/preload、renderer、tests 三组通过。
- `npm test`：合并 rc.5 基线后 35 个文件、205 项全部通过；新增回归确认服务器返回空的后继页时分页器仍保留可用的上一页入口。
- `npm run build`：合并后通过；main 322.62 kB、preload 7.73 kB、renderer JavaScript 1,207.62 kB、CSS 81.31 kB。只有既有 Zod PURE 注释位置提示。
- `npm run test:e2e`：沙箱内 Electron 进程无法启动；获准使用本机桌面环境后继续。前两次完整运行分别暴露艺术家详情切换后的旧专辑页假设、搜索状态变化后的旧详情假设；第三次暴露 P08 诊断仍查找已删除首页的 `listType=newest`。三处只更新测试为默认专辑/保留详情的新语义。
- 修正后先以合并前构建直接执行 `node tests/e2e/electron-smoke.mjs` 完整通过；分页空页边界调整后的标准 `npm run test:e2e`（含重新 typecheck/build）也完整通过：启动样本 1,992 ms，P26 导航、艺术家分页与详情、专辑页内搜索、音乐页内搜索均通过，P01～P09 其余链路继续通过。rc.5 合并后的统一复验结果见 P27。
- 安全边界：未新增 IPC 通道或私有 API；renderer 仍不持有凭据/认证 URL，媒体继续使用不透明句柄。空查询和分页均由公共 `search3` 且只启用当前类别 count。
- 未验证：真实 Navidrome/OpenSubsonic 空查询、大型库末页与响应性能，Windows 11 x64，macOS Intel 人工界面，macOS arm64，新安装包和物理听音；自动发布证据见后文 rc.6 远程发布验证。

## P27 艺术家自然滚动与搜索条吸顶（2026-09-25）

- failure-first：更新样式与应用外壳断言后，旧实现仍存在 `.workspace-artists-list { overflow:hidden }` 且没有 `.search-form-sticky`，定向用例按预期失败。
- 实现：删除固定高度 `VirtualArtistList` 和独立艺术家滚动状态，新增自然文档流 `ArtistList`；音乐、专辑、艺术家表单统一吸顶 12px，并以 32px 下间距分隔结果。
- 定向回归：4 个文件、32 项通过；覆盖 50 位艺术家完整渲染、点击选择、工作区滚动恢复、三页面吸顶类和 CSS 边界。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node/preload、renderer、tests 三组通过。
- 合并后统一闸门：`npm run lint`、三组 `npm run typecheck`、35 文件/205 项 `npm test -- --run`、`npm run build` 与 `npm run test:e2e` 全部通过。Electron 冒烟启动样本 1,290 ms，20 轮快速切页内存增量 55,212 KiB，媒体请求增量 0；服务器添加/切换/删除、单实例唤醒、默认专辑、三页搜索/分页、艺术家自然滚动、搜索条吸顶和专辑结果间距均通过。单次性能样本不是承诺。
- 未验证：完整 50 项真实艺术家页、Windows 11 x64、macOS arm64、新安装包及物理听音人工复验；自动发布证据见后文 rc.6 远程发布验证。

## v0.1.0-rc.6 本地发布前验证（2026-09-25）

- 候选范围：P26 默认专辑、音乐栏目、三页内嵌搜索和艺术家服务端分页；P27 艺术家自然滚动、三页搜索条吸顶和专辑内容间距。rc.5 的单实例、多服务器、歌词对比度与切换确认同时保留。
- 本地闸门：Node.js 22.19.0 下 `npm run lint`、三组 `npm run typecheck`、35 文件/205 项 `npm test -- --run`、`npm run build` 和 `npm run test:e2e` 全部通过。
- Electron 冒烟：启动样本 1,290 ms，20 轮快速切页内存增量 55,212 KiB，媒体请求增量 0；服务器添加/切换/删除、单实例唤醒、搜索/分页、自然滚动与吸顶几何均通过。
- 用户复验：当前 macOS Intel 源码构建人工试用未发现问题，用户已授权提交、推送并发布新测试包。
- 待验证：版本/标签一致性、远程三平台普通 CI、release gate、安装包元数据/架构、打包应用冒烟与七个 Release 附件。

## v0.1.0-rc.6 远程发布验证（2026-09-25）

- 普通 CI：run `36140065564` 成功，Windows x64、macOS Intel x64、macOS arm64 的源码闸门与原生打包检查全部通过。
- 发布 CI：run `36141089881` 成功；三目标重新执行 lint、typecheck、205 项测试、依赖审计、源码 Electron 冒烟、安装包构建/验证与打包应用冒烟，发布 job 随后成功。
- Release 核验：`v0.1.0-rc.6` 为非草稿 Pre-release 且不是 Latest，包含 Windows NSIS 112,829,469 字节、macOS x64 DMG 135,251,655 字节、macOS arm64 DMG 130,976,614 字节、三个 manifest 和 610 字节 `SHA256SUMS.txt`，共七个附件。
- Release 地址：`https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.6`。自动验证不替代新安装包的人工安装、升级、卸载、真实服务、物理听音与桌面行为验收；macOS arm64 仍无实机证据。

## P28 中英文界面与 Electron locale 裁剪（2026-09-26）

- failure-first：新增语言 schema、旧桌面状态迁移、共享翻译、原生菜单/托盘和构建配置回归后，旧实现按预期因缺少 `language`、词典与菜单参数失败；未通过删除测试或放宽断言修复。
- 功能：设置页只提供简体中文与英文；保存后 renderer、通知、可访问名称、Windows/macOS 菜单、托盘/菜单栏和诊断保存对话框使用同一持久化偏好。旧 v1 状态迁移保留窗口、音量和暂停队列。
- 词条回归：测试扫描 renderer 内所有含中文的 `t()` 字面量，要求存在英文词条；另覆盖插值、动态网络/播放错误模式、启动恢复英文和 `<html lang>` 更新。
- 2026-09-28 选择框即时刷新回归：failure-first 断言将活动语言切换为英文后，旧实现仍显示中文已选项；首次只覆盖语言框后，真机截图确认关闭行为和外观仍未刷新。最终回归同时断言关闭行为、外观、语言、播放模式、码率和代理模式，无需重新点击即可显示英文或语言无关值；歌词版本也使用相同的响应式已选标签策略。
- 2026-09-28 收藏按钮回归：歌曲入口统一使用 Lucide Heart；用户复核后，艺术家详情、专辑详情及收藏页中的艺术家/专辑操作恢复为文字按钮。反向 failure-first 在旧图标实现上产生 4 项预期失败，修正后相关 3 文件/19 项通过；所有入口继续保留实体名称无障碍标签，收藏 IPC 参数及失败处理未改变。
- 2026-09-28 返回文案回归：旧专辑详情因仍显示“返回专辑”而无法触发统一为“返回”的测试路径；实现后相关 7 文件/42 项、三组 typecheck 和 lint 通过，覆盖艺术家→专辑逐级返回、收藏来源返回、详情状态隔离和列表滚动恢复。
- `npm run lint`：通过，0 warning。
- `npm run typecheck`：node/preload、renderer、tests 三组通过。
- `npm test`：36 个文件、214 项全部通过。
- `npm run build`：P29 最终调整后通过；main 357.15 kB、preload 7.73 kB、renderer JavaScript 1,253.74 kB、CSS 81.39 kB。只有既有 Zod PURE 注释位置提示。
- `npm run test:e2e`：沙箱内 Electron 启动受限；获准使用本机桌面环境后完整通过。启动样本 2,156 ms，连接、音乐库、播放、歌单、多服务器、代理诊断、生命周期、凭据和队列恢复均通过。
- `npm run pack:dir`：首次沙箱网络受限；获准联网后 macOS Intel x64 未签名目录包生成成功。实际检查同时且只保留 `en.lproj` 与 `zh_CN.lproj`；应用 265,852 KiB（约 259.6 MiB），Electron Framework 260,256 KiB（约 254.2 MiB）。
- `npm run test:e2e:package -- mac-x64`：裁剪后的未签名目录包完整冒烟通过，启动样本 1,802 ms；20 轮快速切页内存样本增量 52,500 KiB、媒体请求增量 0。单次性能样本不是承诺。
- 安全边界：没有新增运行时依赖、IPC 通道、renderer Node.js 权限、凭据流向或媒体传输方式；Chromium、FFmpeg、GPU 回退与许可文件均保留。
- 未验证：Windows x64 实际 locale 目录与 NSIS 下载体积、macOS x64 DMG 下载体积、macOS arm64 包和运行、中文/英文系统上的人工切换/重启/原生对话框/安装卸载，以及真实服务和物理听音。当前目录包未签名、未公证；P28～P30 已随 `cf25508` 进入 `main`。

## v0.1.0-rc.7 本地发布前验证（2026-09-28）

- `SONAVI_RELEASE_TAG=v0.1.0-rc.7 node scripts/prepare-release.mjs validate-tag`：标签与 `package.json` 版本匹配。
- `npm run lint`、三组 `npm run typecheck`、36 文件/214 项 `npm test`、`npm run build`：全部通过；构建只有既有 Zod PURE 注释位置提示。
- `npm audit --audit-level=high --registry=https://registry.npmjs.org`：0 vulnerabilities。
- `npm run test:e2e`：首次运行暴露 E2E 仍定位旧“返回专辑/返回歌单”文字；第二次继续暴露收藏页歌曲仍定位旧可见“取消收藏”文字。测试分别更新为统一“返回”和带歌曲名称的心形按钮无障碍标签，未删除流程或放宽业务断言；最终完整通过。
- 最终 Electron 冒烟启动样本 1,564 ms，覆盖多服务器、分页与搜索、收藏、歌单、播放与歌词、代理、生命周期、单实例、凭据、队列恢复及 safeStorage。20 轮快速切页内存样本增量 69,800 KiB、媒体请求增量 0；单次性能样本不是承诺。
- 下一证据：发布准备提交的普通三平台 CI，以及标签触发的 Windows x64、macOS Intel x64、macOS arm64 原生 release gate、安装包验证、包内冒烟和发布 job。

## v0.1.0-rc.7 远程发布验证（2026-09-28）

- 普通 CI：run `36370263980` 成功，`06b6633101db43cd45ce8feed84c77ae0834e7ad` 的 Windows x64、macOS Intel x64、macOS Apple Silicon arm64 三个目标全部通过。
- 发布 CI：run `36371164416` 成功；三个原生 release gate 分别重跑 lint、typecheck、214 项测试、依赖审计、源码 Electron 冒烟、安装包构建/验证与打包应用冒烟，`Create GitHub Pre-release` job 随后成功。
- Release 核验：`v0.1.0-rc.7` 为非草稿 Pre-release、`prerelease=true`、`draft=false`，`/releases/latest` 返回 404；附件共七个 —— Windows x64 NSIS 104,159,547 字节、macOS Intel x64 DMG 122,848,377 字节、macOS Apple Silicon arm64 DMG 118,591,114 字节、三个 manifest 与 610 字节 `SHA256SUMS.txt`。
- 校验和回读：`SHA256SUMS.txt` 为 6 行，三条安装包与三条 manifest 的校验值与对应 manifest 内 `sha256` 逐一一致；三个 manifest 的 `version` 均为 `0.1.0-rc.7`，`verificationHost` 分别为 win32 x64、darwin x64、darwin arm64。
- Release 地址：`https://github.com/zhiyxn/Sonavi/releases/tag/v0.1.0-rc.7`。自动验证不替代新安装包的人工安装、升级、卸载、真实服务、物理听音与中文/英文桌面行为验收；Windows 11 x64 与 macOS arm64 真机仍为“未验证”。

## P31 检查更新与启动开关（2026-10-07）

- 环境：macOS Intel x64（Darwin x86_64），NVM Node.js 22.19.0、npm 10.9.3；当前源码版本 `0.1.0-rc.7`。
- 行为：固定 GitHub Releases API、受限候选/正式版比较、草稿/无效标签排除、10 秒超时、1 MiB 正文上限、手动状态和固定发布页入口；偏好默认启用并支持旧状态迁移。单元与组件测试覆盖升级规则、HTTP 错误/超限、开关持久化、开关关闭时不请求及手动发现新版本。
- `npm run lint`：通过；`npm run typecheck`：通过（首次发现重复翻译键，删除重复项后在构建中复跑通过）；`npm run test`：37 文件/219 项通过；`npm run build`：通过，只有既有 Zod PURE 注释位置提示；`git diff --check`：通过。
- `node tests/e2e/electron-smoke.mjs`：受限沙箱内 Electron 无法启动；获准在 macOS 桌面会话重跑后完整通过，包含连接、音乐库、播放、桌面生命周期和凭据恢复。此冒烟不模拟新的更新结果，也不证明 GitHub 网络可达或用户目视 UI。
- 未验证：Windows 11 x64、macOS arm64 运行与新安装包；真实 GitHub API 成功应答、发现更新提示、默认浏览器发布页跳转和人工设置界面验收。未执行下载或安装更新。

## P32 设置页分组标题布局统一（2026-10-07）

- 用户截图显示原有桌面行为/播放策略/网络代理是压在边框上的 `legend`，新增检查更新是卡片内 `h2`；全设置页共七个分组，四个后加区域使用后一种布局。全 renderer 其余组件未发现同类 `fieldset/legend` 混用。
- 按用户指定的 `fieldset/legend` 方式统一七个分组；沿用同一边框、内边距、字号和字重规则。Electron 冒烟读取真实 DOM 几何，确认七个 legend 的顶部和左侧相对边框偏移差均不超过 4px；设置保存、网络策略和现有流程继续通过。
- 环境：macOS Intel x64，NVM Node.js 22.19.0。`npm run lint`、`npm run typecheck`、`npm run test`（37 文件/219 项）、`npm run build`、`git diff --check` 均通过；`node tests/e2e/electron-smoke.mjs` 在本机桌面会话通过。构建仅有既有 Zod PURE 注释位置提示。
- 未验证：用户当前开发版目视复验、Windows 11 x64、macOS arm64 和三目标新安装包；macOS 几何结果不外推其他平台。

## P31 检查更新说明文案精简（2026-10-07）

- 本次先将设置页文案改为“当前版本：v{version}。发现新版本后，可前往发布页下载安装。”；P33 新增直接下载后，当前界面只显示“当前版本：v{version}”，下载与发布页动作由检查结果按钮表达。英文词条同步。
- macOS Intel、Node.js 22.19.0：`npm run lint` 通过；`npm run test -- tests/unit/localization.test.ts tests/unit/settings-restart.test.ts` 为 2 文件/7 项通过；`npm run build` 包含三组 typecheck 并通过，只有既有 Zod PURE 注释提示。开发版使用 Vite 热更新；本轮未重复 Electron 全流程冒烟。

## P33 对应系统安装包直接下载入口（2026-10-07）

- main 从固定 GitHub Releases API 验证当前 Windows x64、macOS x64、macOS arm64 的目标安装包名称和 `uploaded` 状态；只在匹配时向 renderer 返回 `downloadAvailable`。点击按钮后 main 构造固定仓库的下载 URL 并由默认浏览器打开，不使用 API 返回的 `browser_download_url`，renderer 不传 URL、版本或路径。
- 测试覆盖三种安装包命名、缺少/未上传附件和不支持平台的发布页回退、固定 URL 构造、远端伪造 URL 忽略、设置页下载按钮与失败状态。`npm run lint`、三组 `typecheck`、37 文件/220 项 `npm run test`、`npm run build` 通过；macOS Intel 源码 `node tests/e2e/electron-smoke.mjs` 完整通过，确认新增 preload 方法存在，未触发真实安装包下载。
- 未验证：当前 `v0.1.0-rc.7` 运行时没有可用的更高版本，因此真实下载完成、文件哈希和升级安装尚未测试；Windows 11 x64、macOS arm64 与新安装包仍未验证。系统默认浏览器或操作系统可能继续要求用户确认。

## P34 更新安装包下载进度（历史方案，已由 P36 取代，2026-10-07）

- 环境：macOS Intel x64、NVM Node.js 22.19.0、npm 10.9.3、Electron 44.3.0，当前源码版本 `0.1.0-rc.7`。
- 服务测试覆盖流式字节进度、完整后保存、用户取消不请求网络、内容长度不符时清理临时文件、非 GitHub 响应及 GitHub 文本错误页拒绝；preload 进度数据仅接受严格字节对象。设置页测试覆盖未知总大小的已接收容量、已知总大小的 50% 进度条和完成路径。
- `npm run lint`、`npm run typecheck`、`npm run test`（38 文件/225 项）、`npm run build`、`git diff --check`：通过。构建只有既有 Zod PURE 注释位置提示。
- `node tests/e2e/electron-smoke.mjs`：受限沙箱无法启动 Electron；桌面会话首次运行发现 preload 引入 Zod 后无法加载，已改为无依赖的严格字节对象校验。修复后一次运行在既有收藏点击处遇到底栏遮挡超时，随后两次完整运行通过，确认 sandbox preload、新进度订阅方法及既有桌面流程。冒烟未模拟更新附件传输。
- 未验证：真实 GitHub 附件下载、哈希与安装升级（当前 rc.7 无更高版本）；Windows 11 x64、macOS arm64 和三目标新安装包的进度及保存行为。

## P35 自动下载安装、重启与清理（历史方案，已由 P36 取代，2026-10-07）

- 环境：macOS Intel x64、NVM Node.js 22.19.0、npm 10.9.3、Electron 44.3.0；代码基于未提交工作区，当前应用版本 `0.1.0-rc.7`。
- `npm run lint`、`npm run typecheck`、`npm test`：通过，38 文件/223 项。测试覆盖已签名门槛导致的未签名回退、更新状态与设置页进度、退出前队列确认、版本匹配后定向缓存清理、双架构元数据合并及 SHA-512 验证。
- `npm run build:mac:x64`：本地构建未签名 x64 DMG 与 ZIP，并生成 `latest-mac.yml` 和包内 `app-update.yml`；包内 ASAR 4,462,673 字节，小于既有 16 MiB 上限。沙箱 GitHub DNS 失败，获准联网后成功。
- `npm run verify:package -- mac-x64`：受限沙箱内 `hdiutil` 报设备未配置；本机桌面权限下通过，x64、`com.sonavi.desktop`、最低 macOS 13.0、签名 `unsigned`，DMG 123,344,388 字节，SHA-256 `06ce39c49db3709e629a5f68c13a318825c5eb6adaf78220507f7f01e9c88b74`。严格签名发布闸门不会接受该包。
- `npm run test:e2e`：受限沙箱 Electron 无法启动，本机桌面权限下完整通过；`npm run test:e2e:package -- mac-x64` 完整通过，启动样本 1,908 ms，包含受限 preload 桥、凭据和播放队列恢复。冒烟不模拟真实远端更新。
- `npm audit fix --package-lock-only` 修复可兼容的传递依赖后，审计余 8 项中危、0 项高危；未做 `--force` 降级。发布工作流现在要求三目标正式签名，尚无签名/公证凭据和新版本升级样本，真实自动更新、Windows 11 x64、macOS arm64 与升级后缓存清理均为“未验证”。没有提交、推送或发布。

### 2026-10-09 复核

- 运行时拒绝清单中非固定附件名、缺失架构、错误版本、无效大小或 SHA-512 字段；补充 Windows 正常与异常清单、macOS 双架构、自动下载后进入安装准备及缓存副本清理测试。`npm run lint`、`npm run typecheck`、`npm test`（38 文件/225 项）通过。
- `npm run build:mac:x64` 重新生成当前代码的未签名 DMG、ZIP 与 `latest-mac.yml`。`npm run verify:package -- mac-x64` 通过：DMG 123,343,431 字节，SHA-256 `01db6c8b87396f279d80ebabbec6507b56a1a042268ea2fb661b9c10b1e0ee9e`；ASAR 4,463,251 字节，x64、最低 macOS 13.0、签名 `unsigned`。`npm run test:e2e:package -- mac-x64` 完整通过，启动样本 1,878 ms。此包无法开启自动更新，真实签名升级流程仍未验证。
- `npm audit --audit-level=high --registry=https://registry.npmjs.org` 于 2026-10-09 再次通过：高危 0，中危 8。`git diff --check` 通过；没有提交、推送或发布。

## P36 浏览器下载与 RC 自动检测（当前方案，2026-10-09）

- 环境：macOS 13.7.8 Intel x64、NVM Node.js 22.19.0、npm 10.9.3、Electron 44.3.0；应用版本 `0.1.0-rc.7`，当前 `main` 工作区。
- `npm run lint`、`npm run typecheck`、`npm test`（37 文件/221 项）、`npm run build`、`git diff --check`：通过。生产构建仅有既有 Zod PURE 注释位置提示。
- `npm run test:e2e`：构建通过，受限沙箱中 Electron 启动失败；改在本机桌面会话运行 `node tests/e2e/electron-smoke.mjs`，完整通过，包含 sandbox preload 方法、设置页与既有业务/生命周期流程。
- 单元测试以仅含 macOS x64 DMG 的模拟公开 `v0.1.0-rc.8` 验证 `rc.7 → rc.8` 可检测且允许打开对应附件；另覆盖正式版筛选、附件缺失/未上传、固定 URL 构造、启动检查结果共享与设置页按钮。签名、ZIP 和更新清单均不是版本检测条件。
- 未验证：尚无更高公开 RC 供本机真实请求、浏览器下载与人工安装；Windows 11 x64、macOS arm64 实机和新的三目标安装包。没有提交、推送或发布。

## 下一 RC README 文档校验（2026-10-09）

- 范围：仅更新 README 与任务/交接/验证记录，无产品代码、依赖或版本变更。环境：macOS Intel x64，先加载 NVM 并执行 `nvm use`，Node.js 22.19.0、npm 10.9.3。
- `node --input-type=module` 临时校验脚本：通过；README 的 7 个本地文档/图片链接均存在，三个安装包名称与 `scripts/prepare-release.mjs` 及 `package.json` 的 `0.1.0-rc.7` 一致，下载标签与版本一致，并明确标出下一 RC 尚未发布的功能。
- `git diff --check`：通过。人工核对 README 与 PRD、P36 交接及更新服务实现，确认 RC/正式版筛选、默认启动检查和浏览器下载说明一致。
- 文档变更未重跑 lint/typecheck/test/build、Electron 冒烟或实机测试；既有 P36 产品验证结果保留，未扩展为新安装包证据。本次未提交、推送或发布。

## v0.1.0-rc.8 发布准备验证（2026-10-09）

- 环境：macOS 13.7.8 Intel x64、NVM Node.js 22.19.0、npm 10.9.3、Electron 44.3.0；应用版本 `0.1.0-rc.8`。
- 首轮 `npm ci` 后全量测试 35 文件/209 项通过、2 文件因 Electron 首次并发解压失败。读取锁定 Electron 的 `index.js/install.js` 后确认 lazy install 竞态；两套 CI 增加 `node node_modules/electron/install.js`，未关闭测试并行或降低断言。
- 首轮 `npm audit --audit-level=high --registry=https://registry.npmjs.org` 发现 3 高危/9 中危；`npm audit fix --package-lock-only --registry=https://registry.npmjs.org` 更新 brace-expansion、http-cache-semantics、source-map-js 和 fast-uri 等兼容传递版本，因剩余中危返回非零。随后重新 `npm ci`、串行安装 Electron 并执行高危级别审计，成功：0 高危/8 中危。未使用 `--force`。
- 最终 `npm run lint`、`npm run typecheck`、`npm test`（37 文件/221 项）、`npm run build`：通过；构建只有既有 Zod PURE 注释位置提示。
- 桌面会话 `node tests/e2e/electron-smoke.mjs`：完整通过，包含七个设置 legend 几何、服务器管理、播放、歌词、收藏/歌单、网络、单实例、队列与凭据恢复/删除。启动样本 2,106 ms；20 轮切页内存增量 53,720 KiB，媒体请求增量 1。
- `SONAVI_RELEASE_TAG=v0.1.0-rc.8 node scripts/prepare-release.mjs validate-tag`、临时 Node 文档校验（8 个本地链接、版本/锁文件一致及三目标文件名/Release notes）与 `git diff --check`：通过。
- 待远端原生 runner 重跑普通 CI 和三目标 release gate；本轮未在本机重复打包。真实下载、跨版本安装及数据恢复、Windows/macOS arm64 实机与正式签名/公证未验证。

## v0.1.0-rc.8 远端发布与附件核验（2026-10-09）

- 发布源码 `51741ff305d1801d77acdb0f54939b2fda71c289`；普通 CI [run 37945719441](https://github.com/zhiyxn/Sonavi/actions/runs/37945719441) 的 Windows x64、macOS Intel x64、macOS arm64 全部成功，均完成源码与打包应用 Electron 冒烟。
- 候选发布 [run 37946663432](https://github.com/zhiyxn/Sonavi/actions/runs/37946663432) 的三目标 release gate 与发布 job 全部成功，包括锁文件安装、串行 Electron 安装、lint、typecheck、全量测试、高危依赖审计、源码冒烟、包构建、包验证和包内冒烟。
- 本机 NVM Node.js 22.19.0 执行临时 `/private/tmp/sonavi-rc8-verify-release.mjs`：通过；回读公开 Release 与七附件，核验非草稿 Pre-release、发布说明与源码一致、准确附件名和 uploaded 状态。`/releases/latest` 返回 404，rc.8 未设为 Latest。
- 下载 610 字节/6 行 `SHA256SUMS.txt` 与三个 JSON manifest，核验大小、文件 SHA-256、GitHub 附件 digest 和 manifest 内安装包 SHA-256 一致；未重复下载百 MiB 安装包，安装包摘要通过 GitHub 上传 digest 和原生包验证清单交叉核对。各 manifest 的目标宿主/架构、版本、应用 ID、macOS 最低版本及 ASAR 上限均通过。

| 目标 | 安装包字节数 | SHA-256 | ASAR 字节数 | 签名 |
| --- | ---: | --- | ---: | --- |
| Windows x64 | 104,162,073 | `a3913bb2508aad4c4c7fa7e956ed3afacc4c8c30c16988e6f785b95837676da8` | 2,271,917 | unsigned |
| macOS Intel x64 | 122,848,181 | `d667bdaa6c0b91863c78882899744d3959b1695bc8b66ef24dec5fd26a5d7a28` | 2,270,374 | unsigned |
| macOS arm64 | 118,598,015 | `30e5676db1a4238e5e348510c498219d55421d3122c81a2b88be3781ea6e17dc` | 2,270,374 | ad-hoc |

- `git ls-remote` 回读 `main`、注释标签及标签解引用，确认均对应发布准备提交。`git diff --check` 通过。
- 未验证：对应系统人工浏览器下载/跨版本安装/升级后数据恢复、真实服务完整验收、arm64 物理听音、正式签名与 macOS 公证。以上 CI 与附件证据不替代这些人工验证。

## 轻量架构重构验证：Tauri v2 + Rust 原生音频引擎（分支 `refactor/tauri-rust`，2026-12-27）

- 分支：`refactor/tauri-rust`（保留 `main` 分支 Electron `0.1.0-rc.8` 完整可回退）；架构决策记录见 `docs/DECISIONS.md` 的 D046。
- 环境：macOS 13.7.8 Intel x64、Node.js v22.19.0（NVM）、npm 10.9.3、rustc 1.97.1、cargo 1.97.1、Tauri v2（`@tauri-apps/api@2.13.0` / `@tauri-apps/cli@2.13.1` / `tauri@2.13.1`）。

### 命令与测试结果

| 命令/操作 | 结果 | 证据 |
| --- | --- | --- |
| `npm run lint` | 通过 | 0 warning |
| `npm run typecheck` | 通过 | `tsconfig.node.json`、`tsconfig.web.json`、`tsconfig.test.json` 三组全部通过 |
| `npm test` | 通过 | 38 个测试文件全部通过（包含新增 `tests/unit/tauri-native-player.spec.ts` 原生后端状态水合与命令转发回归） |
| `npm run build:renderer` | 通过 | Vite 7 独立构建 `dist-renderer/`，产物 560 kB JS / 67 kB CSS |
| `cargo test --offline --manifest-path src-tauri/Cargo.toml --lib` | 通过 | 14 项 Rust 单元测试全部通过（凭据不落盘明文、URL 校验与 MD5 token、代理校验、脱敏诊断、AES-GCM 媒体句柄与会话撤销、音频重采样、原生队列状态机） |
| `cargo test --offline --manifest-path src-tauri/Cargo.toml --test subsonic_and_audio_integration` | 通过 | 本地桌面环境实测：真实 HTTP `ping`/`getOpenSubsonicExtensions`/`getMusicFolders`/`getAlbumList2`、封面 LRU 磁盘缓存命中（二次读取上游请求 +0）、HTTP `Range: bytes=...` 分块流式 `seek` 与 `symphonia` 完整解码 44,100 帧合成 WAV |
| `npx tauri build --bundles app -- --offline` | 通过 | 生成 `src-tauri/target/release/bundle/macos/Sonavi.app`（LTO + `opt-level="s"` + strip），Mach-O 64-bit x86_64、`com.sonavi.desktop`、`LSMinimumSystemVersion=13.0`、无多余隐私权限 |

### 本机同环境体量与内存实测对比（macOS 13.7.8 Intel x64，启动 4 秒单次采样）

| 指标 | Electron (`release/0.1.0-rc.7/mac/Sonavi.app`) | Tauri v2 + Rust (`src-tauri/target/release/bundle/macos/Sonavi.app`) | 变化 |
| --- | ---: | ---: | ---: |
| `.app` 应用包体积 | 249 MB | **8.74 MiB**（二进制 8.2 MiB） | **-96.5%（缩小 28.5 倍）** |
| 前台打开窗口总 RSS | 354.3 MiB（主进程 139.0 + GPU 75.3 + Network 31.3 + Renderer 108.6） | **152.3 MiB**（Rust 主进程 57.2 + WebKit GPU/WebContent/Networking 共 95.1） | **-57.0%（减少 ~202 MiB）** |
| 关窗后台播放机制 | 隐藏 BrowserWindow（Chromium 渲染进程必须常驻，仍占 ~350 MiB） | **销毁 WebView 窗口**，仅保留 Rust 主进程（播放/队列/Scrobble/托盘/系统媒体键） | WebKit 子进程随窗口关闭释放 |

### 未验证项（按规则明确标记）

- Windows 11 x64：实机编译、运行、Windows Credential Manager、WASAPI 音频输出、SMTC 媒体键、NSIS 安装器与内存采样（**未验证**，已新增 `.github/workflows/tauri-ci.yml` 三目标工作流）。
- macOS 13+ Apple Silicon arm64：原生编译、运行、Keychain、CoreAudio 播放与 DMG 打包（**未验证**）。
- 本机 macOS Intel 真实 Navidrome 服务器长时间播放（FLAC/MP3/AAC/M4A/Ogg、转码回退与 `transcodeOffset`）、物理扬声器听音、人工点击关闭窗口释放 WebView 后通过托盘/Dock 重建窗口水合，以及真实系统休眠/锁屏恢复（**未验证**）。

## `search3` 快速分页与分块预取优化（2026-12-27）

- 分支：`refactor/tauri-rust`；架构决策见 `docs/DECISIONS.md`（D047）。
- 环境：macOS 13.7.8 Intel x64、NVM Node.js v22.19.0（npm 10.9.3）、Rust/Cargo 工具链。

| 命令 | 结果 | 证据 |
| --- | --- | --- |
| `npm run lint` | 通过 | 0 warning |
| `npm run typecheck` | 通过 | `tsconfig.node.json`、`tsconfig.web.json`、`tsconfig.test.json` 三组全部通过 |
| `npm test` | 通过 | 38 文件 / 226 项全部通过；新增 `search3` 500 首上限、8 MiB/25 秒大页边界、实际返回数 `nextOffset` 累加、音乐页分块零请求翻页/临近块尾预取至空列表、以及重复页防死循环回归 |
| `npm run build` | 通过 | Electron main / preload / renderer 生产构建通过 |
| `npm run build:renderer` | 通过 | Tauri 独立前端 `dist-renderer/` 构建通过 |
| `cargo test --manifest-path src-tauri/Cargo.toml` | 通过 | 15 项 Rust 单元测试 + 1 项端到端集成测试通过（新增本地 HTTP `/rest/search3.view` 500 首请求、服务端 200 首裁切实际偏移累加、空列表终止及 `trackCount > 500` 拒绝验证）；注：沙箱阻止 `/var/db/xcode_select_link`，在获准使用本机桌面编译环境后通过 |

- 未验证项：真实大曲库 OpenSubsonic 服务器的在线 500 首分块浏览与翻页延迟、Electron 源码/打包应用桌面冒烟、Windows 11 x64 与 macOS 13+ arm64 实机运行与打包验证（均标为**未验证**）。本轮未创建提交、未推送、未发布。

## EchoBox 风格全站 UI 重做验证（2026-12-27）

- 范围：保留 Sonavi 暖石色与琥珀色双主题基调，借鉴 EchoBox Music 简洁原生布局与组件质感，全站重构设计 tokens、shadcn-vue 基础控件、应用外壳与分组导航侧栏、底部播放栏与歌词/队列浮层、专辑画廊/详情、音乐/艺术家列表、收藏、歌单、连接页、服务器管理与设置页。不改变协议、安全边界、IPC/Bridge 契约或业务功能。
- 环境：macOS 13.7.8 Intel x64、NVM Node.js v22.19.0（npm 10.9.3）、Electron 44.3.0。

| 命令 | 结果 | 证据 |
| --- | --- | --- |
| `npm run lint` | 通过 | 0 warning |
| `npm run typecheck` | 通过 | `tsconfig.node.json`、`tsconfig.web.json`、`tsconfig.test.json` 三组全部通过 |
| `npm test` | 通过 | 38 文件 / 226 项全部通过（含 `interaction-style` 对比度/吸顶/滚动/暗色输入回归、`localization` 中英文全量词条校验与 `app-shell`/`library-ui`/`p06-library-ui` 回归） |
| `npm run build` | 通过 | Electron main / preload / renderer 生产构建通过 |
| `npm run build:renderer` | 通过 | Tauri 独立前端 `dist-renderer/` 构建通过 |
| `node tests/e2e/electron-smoke.mjs` | 通过 | 本机桌面环境运行通过：启动 1,290 ms，播放进度与音量 Slider 轨道对齐 ≤ 1px、播放控制区水平居中 ≤ 1px、吸顶搜索条对齐与 32px 间距、7 个设置卡片 legend 边框对齐、960×640 最小窗口无横向溢出、浅色/深色主题切换与完整播控/歌词/队列/收藏/歌单/诊断/生命周期全部通过；已目视检查 4 张新截图（`p08-current-platform.png`、`p07-lyrics-current-platform.png`、`p08-diagnostics-current-platform.png`、`p09-desktop-current-platform.png`）；随后微调侧栏副标单行与曲目行细分割线并复跑全量 `lint`、`typecheck`、`test` 与双前端构建通过 |

- 未验证项：Windows 11 x64 与 macOS 13+ Apple Silicon arm64 实机渲染与截图验收、Tauri 原生桌面窗口实时目视验收、真实音乐库大封面墙人工体验（均标为**未验证**）。本轮未创建提交、未推送、未发布。

## 移除 Electron 遗留并切换为纯 Tauri v2 工程（2026-12-27）

- 范围：按 D048 移除 `src/main/`、`src/preload/`、`scripts/`、`tests/e2e/electron-smoke.mjs`、18 个仅测 Electron 主进程的旧单测、`electron.vite.config.ts`、`electron-builder.yml`、`tsconfig.node.json`、`build/entitlements.mac*.plist` 及旧 `.github/workflows/release.yml`；移除 `electron` / `electron-builder` / `electron-vite` / `playwright-core` 等 284 个包；将 `.github/workflows/ci.yml` 切换为 `main` 分支的三目标 Tauri CI。
- 环境：macOS 13.7.8 Intel x64、NVM Node.js v22.19.0（npm 10.9.3）、Rust/Cargo 工具链。

| 命令 | 结果 | 证据 |
| --- | --- | --- |
| `npm install --offline` | 通过 | 移除 284 个包，0 vulnerabilities |
| `npm run lint` | 通过 | 0 warning |
| `npm run typecheck` | 通过 | `tsconfig.web.json`、`tsconfig.test.json` 全部通过 |
| `npm test` | 通过 | 20 个前端/共享/Tauri 测试文件、106 项测试全部通过 |
| `npm run build` | 通过 | Vite 7 构建 `dist-renderer/` 通过 |
| `cargo test --offline --manifest-path src-tauri/Cargo.toml` | 通过 | 15 项 Rust 单元测试 + 1 项本地 HTTP/Symphonia 集成测试全部通过（集成测试在获准本地环回网络环境通过） |
| Electron 残留扫描 | 通过 | `src/`、`tests/`、`package.json`、`.github/` 均无 Electron 引用 |

- 未验证项：Windows 11 x64 与 macOS 13+ Apple Silicon arm64 实机运行/打包、远端 GitHub Actions `ci.yml` 在 `main` 分支触发运行（尚未推送）。

## EchoBox 风格 6 项深度 UI 重构验证（2026-12-27）

- 范围：按用户确认的 6 项深度方案彻底重构全部页面骨架与交互范式：统一吸顶玻璃工具栏（去除旧眉题与整行大搜索框）、专辑/艺术家/歌单顶部大封面 Hero + 播放全部/随机播放、音乐/专辑/收藏/歌单通透表格式曲目列表（带迷你封面、等宽时长、播放高亮与克制图标操作）、圆形头像艺术家画廊、收起歌单常驻大表单改为按需展开、78px 纤薄底栏（移除“正在播放”边框胶囊）+ 带封面队列抽屉与大视窗沉浸式歌词、macOS 分组列表式设置页。
- 环境：macOS 13.7.8 Intel x64、NVM Node.js v22.19.0（npm 10.9.3）、Rust/Cargo 工具链。

| 命令 | 结果 | 证据 |
| --- | --- | --- |
| `npm run lint` | 通过 | 0 warning |
| `npm run typecheck` | 通过 | `tsconfig.web.json`、`tsconfig.test.json` 全部通过 |
| `npm test` | 通过 | 20 个前端/共享/Tauri 测试文件、105 项全部通过（已将 7 个测试文件的旧表单/眉题断言同步更新为新 EchoBox 交互回归，含全量中英文词条校验） |
| `npm run build` | 通过 | Vite 7 构建 `dist-renderer/` 通过 |
| `cargo check --offline --manifest-path src-tauri/Cargo.toml` | 通过 | Rust 宿主编译校验通过 |

- 未验证项：本机 Tauri 实机窗口目视验收、真实音乐库大封面墙人工体验、Windows 11 x64 与 macOS Apple Silicon arm64 实机渲染验收（均标为**未验证**）。本轮未创建提交、未推送、未发布。

## README 清理与 Tauri v2 + Rust 脱敏诊断重构验证（Schema v6，2026-12-27）

- 范围：移除 `README.md` 中的“感谢 LINUX DO”段落并更新为纯 Tauri v2 + Rust 架构说明；按 D049 将脱敏诊断体系从旧 Electron Schema v5 重构为 Tauri v2 + Rust 原生架构 Schema v6（新增 `runtime` 与 `summary` P50/P95 聚合摘要、1 GiB `responseBytes` 上限、`audio-decode` / `audio-output` / `desktop-lifecycle` 三类原生阶段、`search3` 与音频采样率白名单 `requestContext`、封面缓存命中/未命中与 5 MiB 超限统计、音频流与封面 TTFB `responseHeadersMs`、前端设置页阶段标签与中英文词条同步）。
- 环境：macOS 13.7.8 Intel x64、NVM Node.js v22.19.0（npm 10.9.3）、Rust/Cargo 工具链。

| 命令 | 结果 | 证据 |
| --- | --- | --- |
| `npm run lint` | 通过 | 0 warning |
| `npm run typecheck` | 通过 | `tsconfig.web.json`、`tsconfig.test.json` 全部通过 |
| `npm test` | 通过 | 20 个测试文件、105 项全部通过（含中英文全量词条校验与 Zod Schema 校验） |
| `npm run build` | 通过 | Vite 7 构建 `dist-renderer/` 通过 |
| `cargo test --offline --manifest-path src-tauri/Cargo.toml --lib` | 通过 | 17/17 Rust 单元测试通过（新增 Schema v6 导出结构、计数器、85 MB FLAC 字节不截断及 3 类白名单 `requestContext` 校验回归；注：沙箱阻止 `/var/db/xcode_select_link`，在获准使用本机桌面编译环境后通过） |
| `cargo test --offline --manifest-path src-tauri/Cargo.toml --test subsonic_and_audio_integration` | 通过 | 端到端集成测试通过，验证真实导出 JSON 的 `schemaVersion=6`、`runtime.host="tauri-v2-rust"`、`coverCacheHits/Misses`、`audioStreams`、`apiP50Ms`、`coverUpstreamP50Ms`、`search3` 白名单上下文以及封面/音频 `responseHeadersMs` |

- 未验证项：用户本机真实 Tauri 运行后导出的新 Schema v6 诊断日志复查、Windows 11 x64 与 macOS 13+ Apple Silicon arm64 实机运行验证（均标为**未验证**）。本轮未创建提交、未推送、未发布。

## 切回专辑列表页滚动乱跳修复验证（2026-12-27）

- 根因：EchoBox UI 重构后，`.album-card-art` 缺少 `display: block; width: 100%; aspect-ratio: 1;`，且 `DeferredCoverImage` 的占位 `<span>` 缺少 `block` 类导致行内空元素高度为 0px；离开专辑页再返回时 `<KeepAlive>` `onDeactivated` 将封面重置为占位 `<span>`，整页卡片坍塌后在滚动中逐行暴涨 ~200px 引发剧烈布局抖动与滚动乱跳；同时 `App.vue` 切页过渡期的 `@scroll.passive` 未屏蔽浏览器 clamp 滚动事件，可能覆盖目标页已保存的 `scrollTop`。
- 修复：`base.css` 为 `.album-card-art` 固定 1:1 尺寸、为 `.workspace` 关闭 `overflow-anchor`；`DeferredCoverImage.vue` 占位 `<span>` 固定 `block`；`App.vue` 通过 `transitionWorkspaceView` 在切页与 `nextTick` 恢复期间锁定滚动记录。
- 验证：`npm run lint`（0 warning）、`npm run typecheck`、`npm test`（20 文件 / 107 项，新增样式规则、占位 `block` 与「艺人 → 专辑详情 → 返回 → 专辑列表」滚动位置回归）与 `npm run build` 全部通过。待实机页面复测确认。

## Schema v6 实机日志暴露的封面超限与音频流异步阻塞修复（2026-12-27）

- 触发证据：用户实机导出 Schema v6 日志（143 条、6 错误）暴露两处根因：① `getCoverArt` 未传标准 `size` 参数导致服务端返回 3~6 MiB 原始 PNG，6 张封面触发 5 MiB 上限 502 失败并推高队列延迟至 3,305 ms；② `BoundedRangeStream` 在 `tokio::spawn` 中使用同步阻塞 `std::sync::mpsc::sync_channel`，背压满时阻塞 Tokio 工作线程且在切歌销毁 `rx` 时跳过 `cancelled` 终态诊断。
- 修复：`src-tauri/src/cover.rs` 增加标准 `size=600` 参数并将单张封面安全上限提升至 `12 MiB`；`src-tauri/src/audio/stream.rs` 切换为 `tokio::sync::mpsc::channel(16)` + `biased` `tokio::select!`，异步侧不阻塞工作线程、取消唤醒零延迟并确保任何切歌取消路径都记录单一 `cancelled` 终态。
- 验证：`cargo test --offline --manifest-path src-tauri/Cargo.toml` 通过（17 项 Rust 单元测试 + 1 项集成测试，新增断言验证 `getCoverArt` 携带 `size=600` 且背压中的音频流被取消时准确记录带 `responseHeadersMs` 的 `cancelled` 诊断）。待实机复测确认封面 0 失败与队列延迟显著下降。

## 实机复测 Schema v6 验证与 macOS App Nap 误报修复（2026-12-27）

- 实机复测结果（macOS 13.7.8 Intel x64）：用户清空封面缓存并完成点播、seek、连切、歌词、scrobble、关窗释放 WebView 后台播放与 Dock 重建窗口全流程，导出 Schema v6 日志共 138 条、**0 错误**；封面全部缩放为 `image/webp`（普遍 15~80 KB，峰值排队 `queueMs` 从 3,305 ms 降至 1,100 ms），重建窗口后直接命中本地封面缓存（`coverCacheHits: 12`）；7 次音频流 7/7 账目对齐（6 次 `cancelled` + 1 首当前播放），无缓冲卡顿。
- 发现与修复：实机日志暴露 `power.rs` 的 `|| mono_delta > 8.0` 在 macOS 后台 App Nap 合并定时器时会误报 `system-suspend`/`system-resume` 并触发无谓重拉。已改为基于 `detect_sleep_resume` 按平台区分判定：macOS 仅在 `(wall_delta - mono_delta) > 10.0` 时判定真休眠，Windows 将 `mono_delta` 阈值提高至 `25.0s`。
- 验证：`cargo test --offline --manifest-path src-tauri/Cargo.toml --lib` 通过（18/18，新增 macOS App Nap 定时器合并防误报单测）。

## 重启生命周期与窗口位置持久化修复验证（2026-12-27）

- 修复：
  1. `src-tauri/src/platform/mod.rs`：`PlatformController::request_restart` 从直接硬退出跳过事件循环的 `app.restart()` 改为 Tauri v2 的 `app.request_restart()`，确保 IPC 正常返回并走完 `ExitRequested` → `Exit` → `cleanup_before_exit()`（释放 `tauri-plugin-single-instance` 单实例锁）→ 重启新进程；
  2. `request_restart` 与 `request_quit` 均通过 `save_main_window_bounds_from_app` 在退出前保存主窗口尺寸/位置；
  3. `src-tauri/src/lib.rs`：启动/重启完成窗口恢复后调用 `win.show()` 与 `win.set_focus()`，缓解 macOS LaunchServices `/usr/bin/open -n -g` 重启后窗口落在后台的问题。
- 验证：`cargo test --offline --manifest-path src-tauri/Cargo.toml` 通过（19 项 Rust 单元测试 + 1 项端到端集成测试）。
- 说明：`npm run dev`（`tauri dev`）下重启会因原进程退出而联动终止 Vite 开发服务器，真正完整重启需在打包后的 `.app` / `.exe` 中实机验收（目前仍标为**未验证**）。

## 设置页隐藏详细日志列表、Release 精简日志与 GitHub CI/Release 工作流升级（2026-12-27）

- 变更范围：
  1. 设置页（`SettingsPanel.vue`、`base.css`、`localization.ts`）：移除连接诊断卡片内的详细日志列表与「刷新」按钮，不再在进入设置页时拉取诊断列表，仅保留脱敏说明与「导出诊断日志」按钮。
  2. Rust 诊断引擎（`src-tauri/src/diagnostics.rs`）：引入 `DiagnosticProfile::{Full, Lean}`；开发构建（`debug_assertions`）保留 `Full`（200 条 / 256 KiB / 格式化 JSON），Release `tauri build` 默认使用 `Lean`（60 条 / 64 KiB / 单行紧凑 JSON，常规成功封面不占条目但仍通过独立窗口统计 `coverUpstreamP50Ms`/`P95Ms` 与缓存命中率，所有错误/API/音频/宿主生命周期全保留，`runtime.profile` 标明 `"lean"`）。
  3. GitHub 工作流与跨平台脚本（`.github/workflows/ci.yml`、`.github/workflows/release.yml`、`scripts/tauri-bundle.mjs`）：升级三平台（`Windows x64`、`macOS Intel x64`、`macOS Apple Silicon arm64`）CI 流程（`concurrency`、`timeout-minutes`、`npm audit`、静默 Cargo 进度、构建产物大小与 SHA-256 摘要），新增标签驱动的纯 Tauri v2 `release.yml` 与版本一致性校验/产物归档/SHA256SUMS 生成脚本。
- 验证结果（macOS 13.7.8 Intel x64 / NVM Node v22.19.0）：
  - `npm run lint`：通过（0 warning，含 `scripts/tauri-bundle.mjs`）；
  - `npm run typecheck`：通过；
  - `npm test`：通过（20 文件 / 107 项，新增设置页隐藏详细日志列表与导出按钮回归）；
  - `npm run build`：通过；
  - `node scripts/tauri-bundle.mjs validate-tag v0.1.0-rc.8`：通过；
  - `cargo test --offline --manifest-path src-tauri/Cargo.toml`：通过（20 项 Rust 单测 + 1 项端到端集成测试，新增 `Lean` 模式精简日志与紧凑导出回归）。
- 未验证项：远端 GitHub Actions 在 `main` / `v*` 标签的实际执行结果、Windows 11 x64 与 macOS arm64 实机运行（均标为**未验证**）。本轮未创建提交、未推送、未发布。

## 移除系统钥匙串依赖，切换为 Rust 本地 AES-256-GCM 加密凭据库验证（2026-12-27）

- 变更范围：按用户明确选择与 D050 移除 `keyring` 依赖及 `OsKeyringSecretBackend`，在 `src-tauri/src/credentials.rs` 实现 `LocalEncryptedSecretBackend`（`appDataDir` 下随机 256 位主密钥 `credentials.key` + `AES-256-GCM` 每条随机 96 位 Nonce + `profile_id` AAD 认证密文库 `credentials.vault.v1.json`，`0600` 权限原子写入，不写明文）；保留下次打开自动登录与多服务器切换；同步更新 `ConnectPanel.vue`、`ServerManagementPanel.vue`、`localization.ts`、`AGENTS.md` 与 `README.md`。
- 验证结果（macOS 13.7.8 Intel x64 / NVM Node v22.19.0）：
  - `npm run lint`（0 warning）、`npm run typecheck`、`npm test`（20 文件 / 107 项）、`npm run build`：通过；
  - `cargo test --offline --manifest-path src-tauri/Cargo.toml`：通过（21 项 Rust 单测含本地加密库跨重启自动恢复/无明文/删除清理回归 + 1 项端到端集成测试）。
- 未验证项：Windows 11 x64 与 macOS arm64 实机验证、本机重启后实机自动登录（均标为**未验证**）。本轮未创建提交、未推送、未发布。

## 修复 GitHub CI（run `52060841707`）前端测试超时串扰与高危依赖审计失败（2026-12-27）

- 触发原因：`main` 提交 `e9fcb68` 触发三目标 CI（run `52060841707`）出现两处失败：
  1. `macOS Intel x64`：`tests/unit/library-browse-panels.test.ts` 中 500 首分块翻页用例在慢速 Intel runner 耗时 `5127ms` 超出 Vitest 默认 `5000ms` 超时，且文件未注册 `enableAutoUnmount(afterEach)`，导致残留的 `MusicPanel` 监听器继续触发 `searchLibrary({ trackOffset: 410, trackCount: 500 })` 并污染紧随其后的「专辑页保留字母列表…」用例断言；
  2. `Windows x64` 与 `macOS Apple Silicon arm64`：`npm audit --audit-level=high` 报告 2 critical（`vite`、`cross-spawn`）与 3 high（`zod`、`happy-dom`、`ws`）安全漏洞。
- 修复方案：
  1. `tests/unit/library-browse-panels.test.ts`：引入 `enableAutoUnmount(afterEach)` 确保每个用例结束后卸载挂载组件、停止监听，并为 12 页 500 首分块预取用例显式设置 `15_000` ms 超时（保留全部断言）；
  2. `package.json` / `package-lock.json`：将 `zod` 升级至 `4.6.7`、`vite` 升级至 `7.3.8`、`happy-dom` 升级至 `21.0.4`，并在 `overrides` 中固定 `cross-spawn@7.1.2` 与 `ws@8.23.4`。
- 本地验证结果（macOS 13.7.8 Intel x64 / NVM Node v22.19.0）：

| 命令 | 结果 | 证据 |
| --- | --- | --- |
| `npm audit --audit-level=high --registry=https://registry.npmjs.org` | 通过 | 退出码 0（0 critical、0 high；仅余 16 项开发期 moderate 建议） |
| `npm run lint` | 通过 | 0 warning |
| `npm run typecheck` | 通过 | `tsconfig.web.json`、`tsconfig.test.json` 全部通过 |
| `npm test` | 通过 | 20 个测试文件、107 项全部通过（含 `happy-dom@21.0.4` 与 `library-browse-panels.test.ts` 6/6） |
| `npm run build` | 通过 | Vite 7.3.8 构建 `dist-renderer/` 通过 |
| `cargo check --offline --release --manifest-path src-tauri/Cargo.toml` | 通过 | Release（含 `Lean` 精简日志配置）编译无报错 |
| `git diff --check` | 通过 | 无空白错误 |

- 远端 CI 复验结果：提交 `2602a0b` 触发 GitHub Actions `Sonavi Tauri CI`（run `52062264628`），`Windows x64`、`macOS Apple Silicon arm64`、`macOS Intel x64` 三个目标全部通过 `Lint`、`Typecheck`、`Frontend unit tests`、`Dependency audit`、`Rust unit and integration tests`、`Build Tauri release bundle` 与 `Verify bundle size and SHA-256`（仅剩 macOS Intel 缓存保存收尾）。
- 未验证项：Windows 11 x64 与 macOS Apple Silicon arm64 实机安装、桌面托盘/媒体键与物理听音验收（标为**未验证**）。

## `v0.2.0-rc.1` 发布准备验证（2026-12-27）

- 变更范围：
  1. 统一将版本号更新至 `0.2.0-rc.1`（`package.json`、`package-lock.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`）；
  2. `src-tauri/src/network.rs` 的 HTTP `User-Agent` 改为编译期自动读取 `CARGO_PKG_VERSION`（`concat!("Sonavi/", env!("CARGO_PKG_VERSION"))`），避免后续发版遗漏更新；
  3. 编写候选发布说明 `docs/RELEASE-NOTES-v0.2.0-rc.1.md`。
- 本地验证结果（macOS 13.7.8 Intel x64 / NVM Node v22.19.0）：

| 命令 | 结果 | 证据 |
| --- | --- | --- |
| `node scripts/tauri-bundle.mjs validate-tag v0.2.0-rc.1` | 通过 | `package.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml` 三处版本一致 |
| `npm run lint` | 通过 | 0 warning |
| `npm run typecheck` | 通过 | `tsconfig.web.json`、`tsconfig.test.json` 全部通过 |
| `npm test` | 通过 | 20 个测试文件、107 项全部通过 |
| `npm run build` | 通过 | Vite 7.3.8 产出 `dist-renderer/` |
| `cargo test --offline --manifest-path src-tauri/Cargo.toml` | 通过 | 21 项 Rust 单元测试 + 1 项端到端集成测试全部通过 |

- 发布结果：版本提交 `bfe32ed` 与标签 `v0.2.0-rc.1` 触发 `Sonavi Tauri Release`（run `52064982180`），`Windows x64`、`macOS Intel x64`、`macOS Apple Silicon arm64` 三个 release gate 及 `Publish GitHub Release` 全部通过；已创建非草稿 Pre-release `https://github.com/zhiyxn/Sonavi/releases/tag/v0.2.0-rc.1`，共 4 个附件：
  - `Sonavi-0.2.0-rc.1-win-x64.exe`（3.27 MiB，SHA-256 `8fffcf20e85646ad0f19eacd28c5bf5cd85ac4e64edfdca9c484e676f2a9b680`）
  - `Sonavi-0.2.0-rc.1-mac-x64.dmg`（5.15 MiB，SHA-256 `8b0cf9a36f51f72deb55589497b6765debf50791cf8cf3ee63b85e111a1e47bd`）
  - `Sonavi-0.2.0-rc.1-mac-arm64.dmg`（4.94 MiB，SHA-256 `5bfc3a9e95fd687018d9cd70336d9e036933399291526473feef7e12a6cc6072`）
  - `SHA256SUMS.txt`（290 B）
- 未验证项：Windows 11 x64 与 macOS Apple Silicon arm64 实机安装、桌面托盘/媒体键、重启恢复与物理听音验收（均标为**未验证**）。

## README 界面截图（2026-12-27）

- 环境为 macOS 15.8.5 Intel x64、NVM Node.js v22.19.0、Sonavi v0.2.0-rc.1。`npm run lint`、`npm run typecheck`、`npm test`（20 文件、107 项）和 `npm run build` 均通过。
- 在临时副本中隔离应用数据并接入 WebView 截图工具，使用 `cargo build --offline --locked` 构建。连接回环地址的模拟服务，实测封面加载、静音 FLAC 播放、进度跳转、队列和同步歌词高亮。逐张目视检查浅色与深色截图，未出现账号、服务地址或错误提示。
- 使用 `cmark-gfm` 渲染 README，在本地 Chrome 预览，检查 4 个相对图片链接、替代文本及 PNG 尺寸（2560 × 1600）。本轮未验证真实服务器、物理听音、Windows 11 x64 或 macOS arm64。

## v0.2.0-rc.1 代码检查（2026-12-27）

检查基线为 `main` 的 `ee46ddf`，环境为 macOS 15.8.5 Intel x64、NVM Node.js 22.19.0、Cargo 1.97.1。以下为修复前复现记录和当时的行号。处理结果见[检查项修复复验](#检查项修复复验2026-12-27)。

### 现有检查

- `npm run lint`、`npm run typecheck`、`npm test`（20 文件、107 项）、`npm run build` 均通过。前端构建提示 Zod 注释无法解析、主 JS 包 584.39 kB。
- `cargo test --manifest-path src-tauri/Cargo.toml --locked --offline` 的 21 项单测通过。沙箱禁止模拟服务绑定回环端口，获准在沙箱外以相同命令追加 `--test subsonic_and_audio_integration` 重跑，1 项集成测试通过。原仓库追加 `--lib` 复跑 21 项通过。Cargo 提示依赖 `block 0.1.6` 存在未来版本兼容性警告。
- 另在临时源码副本运行 10 项 Rust 定向检查和 2 项 Vitest 检查，使用临时数据目录、合成会话、事件注入与模拟歌单。以下各项均观察到预期断言失败。临时用例未加入仓库，行号对应检查基线。
- 未连接真实 Navidrome，未使用真实凭据，未改动真实歌单。原生安装包、物理听音、锁屏和唤醒、Windows 11 x64 与 macOS arm64 实机均未验证。

### 建议先修复的数据与认证问题

| 编号 | 复现与影响 | 代码位置与建议 |
| --- | --- | --- |
| 01 | 让本地音频请求连接失败，无害的查询标记出现在解码器错误消息中。实际流地址含用户名和认证参数，错误可经快照进入 Pinia 和弹窗。未观察到真实凭据外传。 | `src-tauri/src/audio/stream.rs:158,280`、`decoder.rs:157`、`engine.rs:1074`、`src/renderer/src/App.vue:107`。在网络边界剥离 URL，播放器仅传固定错误分类及安全文案。诊断导出的脱敏不覆盖这条路径。 |
| 02 | 模拟歌单 A、B、C。删除 A 成功后延迟详情刷新，再点击旧页面上的 B。第二次仍提交索引 1，服务端移除 C，只剩 B。 | `src/renderer/src/components/PlaylistsPanel.vue:102–125,180–192,485`。写入和刷新期间一直禁用按索引移除，刷新失败后须先重新获取详情。 |
| 03 | 用未知版本的临时凭据库执行保存，旧文件被新库覆盖。可使其他账号的已存凭据丢失。 | `src-tauri/src/credentials.rs:85–98,113–127,162,323`。仅在确实缺少文件时初始化，未知版本、解析失败及读取异常应保留原文件并返回失败。 |
| 04 | 使临时凭据库版本不可识别后删除已保存账号，密文删除失败，接口仍返回成功。 | `src-tauri/src/credentials.rs:207–214,423–437`。传播删除错误，保留重试所需的索引，避免错误确认已忘记账号。 |

### 播放与队列

| 编号 | 复现与影响 | 代码位置与建议 |
| --- | --- | --- |
| 05 | 向流读取器注入传输错误，得到 `UnexpectedEof`。解码循环将此错误视作正常结束，可能跳歌并上报完成。未做真实断网测试。 | `src-tauri/src/audio/stream.rs:484–486`、`decoder.rs:562–581`。区分传输失败和正常流结束，让前者进入受控恢复。 |
| 06 | 恢复含两首歌、随机播放、列表循环的原生快照，前端 `canGoNext` 为假。 | `src/renderer/src/stores/player.ts:73–86,158–175`、`components/PlayerBar.vue:296`。原生快照缺少随机顺序，建议由 Rust 直接提供能否切歌。 |
| 07 | 反复对两首歌执行随机播放且不循环，首曲有时落在随机顺序末尾，另一首不会自动播放。 | `src-tauri/src/audio/engine.rs:241–258,281–306,645–656`。将首曲固定在随机顺序首位，仅打乱其余条目。 |
| 08 | 清空非空队列后执行退出时的刷新，再重新读取同账号的状态文件，旧队列仍可恢复。 | `src-tauri/src/audio/engine.rs:221–226,509–530,1313–1316`。区分用户主动清空和会话失效，前者同步清除对应的持久化队列。 |
| 09 | 清空后注入旧播放任务的 Playing 事件，状态从 Idle 变回 Playing，队列仍为空。 | `src-tauri/src/audio/engine.rs:509–530,972,1273–1282`。停止任务时使旧代号失效，异步重试及自动切歌也要复核任务身份。 |
| 10 | 恢复暂停队列后先跳到 90 秒再播放，加载快照回到 0 秒。 | `src-tauri/src/audio/engine.rs:543–562,802–829`。无活动解码器时保留暂停位置，按原始或转码模式传入起播偏移。 |
| 11 | 注入可回退的解码错误，启动转码加载后快照仍报告原始流和原生跳转。转码解码器会忽略原生跳转。 | `src-tauri/src/audio/engine.rs:855–865,1104–1125`、`decoder.rs:526–527`。将实际流模式和服务器支持的跳转方式同步至当前项。 |
| 12 | 模拟 180 秒歌曲只听 1 秒，跳到 179 秒后结束，仍生成完成上报。 | `src-tauri/src/audio/engine.rs:1185–1216`。PRD 要求累计播放时长，KNOWN-ISSUES 的 RC-MA-002 又允许结束时补报。建议保留完整播放时的补报，并排除跳转和断流造成的提前结束。 |

### 代码审查发现的其他缺口

- `src-tauri/src/platform/power.rs:25–50` 仅轮询时钟差，在检测到休眠后连续发出暂停和恢复事件。没有监听单独锁屏，锁屏但系统继续运行时无法触发预期的自动暂停。
- `src-tauri/src/audio/engine.rs:205` 持久化时固定丢弃封面 ID，`src-tauri/src/library.rs:596–624` 恢复时也没有备用封面来源。重启后恢复的队列会缺少封面。
- `src-tauri/src/update_check.rs:122–153` 的 10 秒超时只包住发送请求，正文完整读入后才检查 1 MiB 上限。应对整个请求设置截止时间并分块限长。
- `docs/ARCHITECTURE.md`、`docs/PRD.md` 仍有 Electron、preload 和 HTMLAudioElement 描述。当前发布版采用 Tauri v2 和 Rust，回归验证应覆盖原生引擎，不能只依赖 HTMLAudioEngine 的测试。

## 检查项修复复验（2026-12-27）

本次为 `ee46ddf` 之后的工作区改动。01–12 对应上方复现记录，13–16 按原顺序对应四项缺口。测试使用临时目录、虚构账号及本机回环服务，没有改动真实服务器或用户数据。

| 编号 | 修复结果 | 回归证据 |
| --- | --- | --- |
| 01 | 音频请求错误剥离 URL，播放器接收固定分类和提示。 | 模拟连接失败，确认解码事件不含查询标记。 |
| 02 | 删除到详情刷新完成期间锁定按索引移除。刷新失败隐藏旧详情，重试后使用新索引。 | A、B、C 连续移除用例覆盖延迟成功和首次刷新失败，最终均只剩 C。 |
| 03 | 凭据库和索引仅在文件不存在时初始化。非空库缺密钥时拒绝写入。 | 临时文件模拟损坏 JSON、未知版本、缺密钥，校验旧内容未覆盖。 |
| 04 | 删除密文失败时保留索引和登录状态，界面收到失败后可重试。 | 临时凭据库删除失败返回 false，恢复原文件后可重新读取。 |
| 05 | 传输失败和读取超时保留错误类别。即使格式识别库吞掉底层错误，也不会按正常结束或格式不支持处理。 | 注入读取错误，模拟 HTTP 正文截断和首次识别格式时断流。最后一项首次复验失败，保留原始错误类别后通过。 |
| 06 | Rust 计算下一首是否可用并传给页面。 | 模拟原生随机列表循环快照，验证下一首按钮依赖的状态。 |
| 07 | 随机播放固定选中的首曲，再打乱其余歌曲。 | 逐个指定四首歌曲为首曲，不循环时完整访问且无重复。 |
| 08 | 主动清空和移除最后一首同步清理当前账号的磁盘副本。失效会话只清理内存。 | 重读磁盘验证会话失效、清空、退出刷新。模拟原子替换失败，保留最后一首并重试成功。 |
| 09 | 停止时更新任务代号，解码回调、延迟切歌与恢复前核对任务身份，页面忽略迟到的旧快照。 | 清空后注入旧 Playing 事件、延迟加载、自动重试及旧前端快照。 |
| 10 | 暂停时的目标位置传入原始流定位或转码偏移。 | 两种模式都在加载快照中保留 90 秒。测试在开启音频设备前取消，实际声音起点未验证。 |
| 11 | 原始解码失败后同步更新转码策略、句柄和跳转能力。 | 注入解码失败，验证切换到 MP3、清除回退句柄、禁用服务器未声明的转码跳转。 |
| 12 | 按累计听取时间上报。显式跳转、瞬时大幅进度变化不再触发结束补报。 | 验证 1 秒跳至 179 秒、连续播放达到阈值、稀疏进度自然结束及去重。 |
| 13 | macOS、Windows 接入原生锁屏与睡眠通知。解除全部暂停原因后轮换连接与媒体句柄，保持暂停。 | 锁屏、睡眠重叠顺序和时钟兜底单测通过。真实系统事件未验证。 |
| 14 | Rust 从同会话封面句柄提取资源 ID，恢复时创建新句柄。 | 临时目录恢复、撤销旧句柄和唤醒后轮换句柄通过。 |
| 15 | 检查更新时发送请求与读取正文共享 10 秒时限。分块读取并限制到 1 MiB。 | 回环服务模拟无长度的超大分块正文和停滞正文，测试使用缩短的截止时间。 |
| 16 | 核对 PRD、架构、已知问题与 README，按 Tauri v2、Rust 原生引擎和实际发布记录更新。 | 人工核对当前实现，保留历史决策和旧版测试记录。 |

### 命令与范围

环境为 macOS 15.8.5 Intel x64、NVM Node.js 22.19.0、Cargo 1.97.1。以下命令均通过。

- `npm run lint`、`npm run typecheck`、`npm test`（20 个文件、110 项）、`npm run build`（renderer）。
- `cargo check --manifest-path src-tauri/Cargo.toml --locked --offline` 及追加 `--release` 的检查。
- `cargo test --manifest-path src-tauri/Cargo.toml --locked --offline`（34 项单元测试、2 项集成测试）。沙箱限制监听端口，回环模拟测试经批准在沙箱外执行。
- `git diff --check`。另在临时工程对 Windows 监听模块和 windows-sys 声明做离线类型检查，未在 Windows 上编译、链接或运行应用。

构建仍有 Zod 注释、前端主包 585.07 kB 及 Rust 依赖 block 0.1.6 的未来兼容性提示。此次未生成或发布安装包。

**未验证**包括三个目标的锁屏、解锁、睡眠与唤醒实机交付，Windows 11 x64 和 macOS arm64 整体构建及运行，真实 Navidrome 连接、原始流与转码定位听音、实际断网恢复及服务器计数。实机应分别覆盖单独锁屏、锁屏后休眠、关闭主窗口后锁屏，确认只刷新一次、保留位置、解锁后不自动播放。

## `684b610` 复查遗漏修复与 CI 触发收口（2026-12-27）

- 变更摘要：
  1. `src-tauri/src/audio/stream.rs` / `decoder.rs`：`read_failure` 由 `OnceLock` 改为可重置 `Mutex<Option<io::ErrorKind>>`，在 `open_at` 非取消失败时同样记录、成功读块或忽略运行期 seek 失败后清除，避免污染后续 `UnexpectedEof`/`ResetRequired`；同时修复服务端返回定长 `206` 子区间时 `fill_chunk` 提前结束的问题。
  2. `src-tauri/src/audio/decoder.rs` / `engine.rs`：`initial_seek_secs` 失败先检查取消与 `read_failure` 并写入诊断，真为 `reason == "seek"` 时将 `current_time`/`timeline_offset` 归零，避免点击「重试播放」死循环；`load_entry` 不再把锁屏恢复、断流自动恢复或切换策略误标为 `scrobble.seeked`；无时长元数据曲目（`track.duration == 0`）保留已探测 `duration`；`Loading` 状态下 `toggle()` 翻转 `paused` 并同步状态。
  3. `src-tauri/src/credentials.rs`：单条密文损坏时允许用新密码覆盖修复（库级损坏或缺密钥仍拒绝写入）；`delete()` 在 `write_index` 失败时回滚已删除密文。
  4. `src-tauri/src/cover.rs` / `update_check.rs`：封面网络错误入诊断前调用 `err.without_url()`；更新检查 `Content-Type` 改为大小写无关判断。
  5. `src/shared/localization.ts` / `.github/workflows/ci.yml`：补齐 11 条后端新增错误/状态文案的 `en-US` 翻译；移除 `ci.yml` 的 `push.branches: [main]`，推送 `main` 不再自动触发 GitHub Actions（保留 `build-*` 标签、`pull_request` 到 `main` 与手动 `workflow_dispatch`）。
- 本地验证（macOS Intel x64、NVM Node.js v22.19.0）：
  - `npm run lint`（0 warning）、`npm run typecheck`、`npm test`（20 文件、111 项）、`npm run build` 均通过。
  - `cargo check --manifest-path src-tauri/Cargo.toml --locked --offline --release` 通过。
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked --offline`（41 项 Rust 单元测试 + 2 项集成测试，含 7 项新增回归）全部通过。
- **未验证**：Windows 11 x64（含 MSVC 编译与 `windows.rs` 锁屏/休眠）、macOS arm64、真实 Navidrome 服务与实机听音。

## `v0.2.0` 发布准备验证（2026-12-27）

- 变更范围：同步版本号至 `0.2.0`（`package.json`、`package-lock.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`），并新增 `docs/RELEASE-NOTES-v0.2.0.md`。
- 本地验证（macOS Intel x64 / NVM Node.js v22.19.0）：
  - `node scripts/tauri-bundle.mjs validate-tag v0.2.0`：通过，三处版本一致。
  - `npm run lint`（0 warning）、`npm run typecheck`、`npm test`（20 文件 / 111 项）、`npm run build`：全部通过。
  - `cargo check --manifest-path src-tauri/Cargo.toml --locked --offline --release` 与 `cargo test --manifest-path src-tauri/Cargo.toml --locked --offline`（41 项单元测试 + 2 项集成测试）：全部通过。
- **未验证**：三平台 GitHub Actions Release 打包结果（待推标签触发）、Windows 11 x64 与 macOS arm64 实机安装/听音/锁屏休眠，以及正式代码签名与公证。

## `v0.2.1` 发布准备验证（2026-12-27）

- 变更范围：包含 CI `release-ci` 打包与缓存隔离优化（`6f9ea9d`）、底部播放条封面恢复/句柄重签/降级修复（`3044469`）、托盘图标左键弹出菜单（`217d727`）、OS 媒体控制封面同步（`81ddb69`），并同步版本号至 `0.2.1`（`package.json`、`package-lock.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`）及新增 `docs/RELEASE-NOTES-v0.2.1.md`。
- 本地验证（macOS Intel x64 / NVM Node.js v22.19.0）：
  - `node scripts/tauri-bundle.mjs validate-tag v0.2.1`：通过，三处版本一致。
  - `npm run lint`（0 warning）、`npm run typecheck`、`npm test`（20 文件 / 111 项）、`npm run build`：全部通过。
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked --offline`（43 项单元测试 + 2 项端到端集成测试）：全部通过。
- **未验证**：三平台 GitHub Actions Release 打包结果（待推标签触发）、Windows 11 x64 与 macOS arm64 实机托盘菜单/OS 控制中心封面（含 WebP 兼容）/安装/听音，以及正式代码签名与公证。

## 歌单接口响应上限与超时时间放宽（2026-12-28）

- 变更范围：
  1. `src-tauri/src/opensubsonic.rs`：新增 `PLAYLISTS_RESPONSE_TIMEOUT_MS`（45,000 ms）与端点默认限额映射，将 `getPlaylists` 和 `getPlaylist` 的默认超时从 12 秒放宽至 45 秒、响应体上限从 1 MiB 放宽至 `LARGE_LIBRARY_RESPONSE_BYTES`（16 MiB），其余常规接口维持 12 秒 / 1 MiB；补充单测校验限额映射。
  2. `src-tauri/tests/subsonic_and_audio_integration.rs`：在本地回环集成测试中补充超过 1 MiB 的 `getPlaylists`（4,500 条歌单）与 `getPlaylist`（5,500 首曲目）响应解析验证。
  3. `src/renderer/src/components/PlaylistsPanel.vue` 与 `tests/unit/p06-library-ui.test.ts`：为 `playlistsQuery` 与 `playlistQuery` 显式设置 `retry: false`，避免 45 秒大请求超时后被 TanStack Query 默认连续自动重试 3 次，保留手动刷新/原地重试入口并新增回归测试。
- 本地验证（Windows x64 / Node.js v22.19.0）：
  - `npm run lint`（0 warning）、`npm run typecheck`、`npm test`（20 文件 / 112 项，含新增歌单失败不自动重试回归）、`npm run build`：全部通过。
  - `git diff --check`：通过。
- **未验证**：
  - Rust 编译与测试（`cargo check` / `cargo test`）：当前 Windows 环境未安装 `cargo` / `rustc`，Rust 单测与超过 1 MiB 歌单集成测试**未执行**。
  - 真实大量歌单服务器响应表现，以及 Windows 11 x64、macOS Intel x64、macOS arm64 打包运行验证。

## 音量滑块拖动圆点抖动修复（2026-12-28）

- 变更范围：
  1. `src/renderer/src/stores/player.ts`：`setVolume` 改为同步乐观更新 `volume`，对发往 Tauri 原生引擎的 `setVolume` IPC 做单飞合并（in-flight coalescing），并在请求飞行期间及完成后 250ms 保护窗口内忽略迟到或旧快照中的 `volume` 字段，避免播放进度推送与异步 IPC 返回交错把滑块圆点往回拉。
  2. `src/renderer/src/components/PlayerBar.vue`：使用 `computed` 的 `volumeModelValue` 替代内联 `[player.volume]`，避免播放进度刷新时反复重建数组引用。
  3. `src/renderer/src/components/ui/slider/Slider.vue`：移除 `SliderThumb` 的 `group-hover:scale-105` 与 `transition-[transform,box-shadow]` 中的 `transform` 过渡（改为 `transition-shadow`），避免与 `reka-ui` 内联 `translateX(-50%)` 定位及 Windows DPI 缩放下的亚像素取整叠加导致视觉抖动。
  4. `tests/unit/tauri-native-player.test.ts` 与 `tests/unit/player-store.test.ts`：补充高频拖动单飞合并、旧/迟到快照防回弹、无冲突缩放类和 `volumeModelValue` 引用稳定性回归测试。
- 本地验证（Windows x64 / Node.js v22.19.0）：
  - `npm run lint`（0 warning）、`npm run typecheck`、`npm test`（20 文件 / 114 项全部通过）、`npm run build`：全部通过。
  - `git diff --check`：通过。
- **未验证**：
  - Windows 11 x64（Tauri WebView2 不同 DPI 缩放下实机拖动体验）、macOS Intel x64、macOS arm64 打包运行实机验证均**未执行**。

## 播放进度条防闪回保护与拖动时间同步预览（2026-12-28）

- 变更范围：
  1. `src/renderer/src/stores/player.ts`：为 Tauri 原生 `seek` 增加同步乐观进度更新与 600ms 迟到快照保护窗口（同一曲目与同一代号下忽略偏离目标超过 1.5s 的迟到旧进度，允许接近目标的新进度平滑推进，切歌/清空/重试/错误态立即解除保护）。
  2. `src/renderer/src/components/PlayerBar.vue`：进度条拖动时左侧 `.player-time` 与滑块同步展示 `seekPreview ?? player.currentTime`。
  3. `tests/unit/tauri-native-player.test.ts` 与 `tests/unit/player-store.test.ts`：补充原生 `seek` 迟到旧进度防闪回、接近目标平滑推进、切歌自动解护及拖动左侧时间预览断言。
- 本地验证（Windows x64 / Node.js v22.19.0）：
  - `npm run lint`（0 warning）、`npm run typecheck`、`npm test`（20 文件 / 115 项全部通过）、`npm run build`：全部通过。
  - `git diff --check`：通过。
- **未验证**：
  - Windows 11 x64、macOS Intel x64、macOS arm64 打包实机拖动进度条与真实音频 seek 听音验收均**未执行**。

## GitHub Actions CI/Release 队列抢占与误取消优化（2026-12-28）

- 背景：GitHub 托管 `macos-15`（arm64）公共池容量紧张导致排队超时（`The job was not acquired by Runner of type hosted even after multiple attempts`），同时 `ci.yml` 中 `push main` 与 `workflow_dispatch` 共用 `concurrency` group 并开启 `cancel-in-progress: true`，引发连续提交或手动打包被互相取消。
- 变更范围：
  1. `.github/workflows/ci.yml`：`concurrency.group` 纳入 `${{ github.event_name }}` 且仅对 `pull_request` 开启 `cancel-in-progress`；普通 `push` 到 `main` 不再触发 `rust-test` 去抢占 `macos-15`（仍运行 `ubuntu-24.04` 前端全量门禁）；完整打包触发时将 `cargo test` 合并到对应平台 `bundle` job 同机执行（通过 `--target-dir src-tauri/target-test` 隔离 debug 产物并执行后清理，保持 `release-ci` 缓存纯净）。
  2. `.github/workflows/release.yml`：将 `rust-test` 合并至 `build` job（Windows x64 与 macOS arm64 同机先测后打，`publish` 依赖 `[frontend, build]`），将单次发布的 `macos-15` 与 `windows-2025` 并发申请数从 2 台降至 1 台。
- 本地验证：逐行核对 YAML 缩进与无制表符检查、`git diff --check` 通过（未在本机安装外部 YAML linter）。
- **未验证**：远端 GitHub Actions 实际运行与三平台打包队列表现需推送或触发工作流后复验。

## `v0.2.2` 发布准备验证（2026-12-28）

- 变更范围：包含歌单接口 45 秒超时 / 16 MiB 响应上限与关闭自动重试（`0bc042c`）、音量滑块拖动防抖动（`f3b1261`）、播放进度条防迟到 seek 闪回与拖动时间预览（`06551cf`）、CI/Release 并发隔离与同机先测后打优化（`0a3d5dd`、`90cadf1`），同步版本号至 `0.2.2`（`package.json`、`package-lock.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`）并新增 `docs/RELEASE-NOTES-v0.2.2.md`。
- 本地验证（Windows x64 / Node.js v22.19.0）：
  - `node scripts/tauri-bundle.mjs validate-tag v0.2.2`：通过，三处版本一致。
  - `npm run lint`（0 warning）、`npm run typecheck`、`npm test`（20 文件 / 115 项）、`npm run build`、`git diff --check`：全部通过。
- **未验证**：本地 Windows 环境未安装 Rust 工具链，`cargo test` 未在本地执行（交由 GitHub Actions `Sonavi Tauri Release` 三平台门禁执行）；三平台安装包实机安装、真实多歌单服务器、不同 DPI 滑块拖动、听音以及正式代码签名与公证均标为**未验证**。

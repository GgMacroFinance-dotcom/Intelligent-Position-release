# 桌面版（OpenIP 个人版）：下载即用的桌面软件

> 2026-12-26 写，桌面版第 0 步（C0）的规格，backlog G 组。写规格时代码一行没写，做到哪一步见 [backlog](backlog.md) 的 G 组；C6 见 6.1。
> 现状按 release 仓库 `main` 5e6d73a、TCMS 仓库 `main` 747a4d8 的代码核对。Windows、macOS 上的行为没有实测，是读代码和配置得出的，第 9 节列了要先试的。
> 每条决定标了来源：**已定** 是维护者定的；**建议** 是方案或这份规格提的，维护者还没逐条确认，合并前可以改。

## 1. 做什么

面向个人用户：在 Windows、macOS、Linux 上下载一个安装包，装好、填一个模型 key、导入一份另外下载的 I.P. 包，就能和数字员工干活。安装包本身是空的，不带任何岗位、员工和团队上下文。用户看到的是一个程序，不装 Docker、PostgreSQL、Node.js、git，不碰命令行。

现有的 ToB 版（云主机、Docker、多节点、`ip local`，用 PostgreSQL）照旧，两条线共用同一份内核、协议和 App 代码。

第一版不做：账号和计费、我们代付的模型额度、手机连桌面版、桌面版当节点加入总控、外部引擎（Codex、Claude Code）、Slack 渠道、静默更新、对话历史的导入。

## 2. 决定

### 2.1 已定（维护者 2026-12-26、27）

| 事 | 决定 |
| --- | --- |
| 存储 | 桌面版用 SQLite，ToB 继续用 PostgreSQL |
| 导入范围 | 岗位配置、路由规则、岗位记忆、团队上下文；先不带对话历史 |
| 模型 | 用户填自己的 key |
| Windows 的 shell | 第一版不隔离，每条命令先问人 |
| 代码放哪 | 本仓库，与 ToB 共用；TCMS 留在自己的仓库 |
| 安装包里有什么 | 不放任何 I.P. 信息。用户下载 I.P. 包后，从 App 的导入入口导入（12-27） |
| 团队上下文 | 一开始是空的，初始内容和 I.P. 包一起导入；导出只带当前内容，不带 git 历史（12-27） |
| 和 I.P. 的关系 | 桌面版是通用工具，不和特定 I.P. 绑定；某个 I.P. 专用的取数工具不写进内核（12-27） |
| 外部工具 | I.P. 包只声明需要什么工具，导入后提示缺哪些，由用户自己接上。第一版在 App 里做一个“工具”页给用户接（12-27） |
| macOS 的 App Sandbox | 去掉，见 4.4（12-27） |
| 名字和许可 | OpenIP 个人版，免费开源，Apache-2.0 |

“不放任何 I.P. 信息”按这个意思写：岗位、员工、提示词、路由规则、记忆、团队上下文都不带，也没有内置模板。

“不和特定 I.P. 绑定”落到规格里是三条：安装包不带 `macro-mcp` 这类某个岗位专用的程序；内核和 App 的代码里不按岗位名写特殊处理；岗位要的外部工具一律走 7.3 的通用办法。

存储这一条改了两处以前的决定：[postgres-migration-plan.md](postgres-migration-plan.md) 第 9 节“不留 SQLite”，和 TCMS `docs/architecture.md` 第 0 节“只用 PostgreSQL，不再支持 SQLite”。两处对 ToB 仍然有效。TCMS 那份在 C2 的 PR 里改。

### 2.2 建议（没逐条确认）

| 编号 | 建议 | 来自 |
| --- | --- | --- |
| S-1 | App 和内核是两个进程：App 拉起随包带的内核子进程，不用 FFI 合进一个进程 | 方案 |
| S-2 | TCMS 作为库编进内核，桌面版不另起 `tcms serve` | 方案 |
| S-3 | 只听 `127.0.0.1` 随机端口，每次启动换令牌 | 方案 |
| S-4 | 上下文包是 `.ipctx`（zip），不带密钥 | 方案 |
| S-5 | 已定，移到 2.1（方案原来建议用 git bundle 带历史，理由见 5.3） | — |
| S-6 | 已定，移到 2.1（第一版做“工具”页）；7.3 里页面的细节仍是建议 | — |
| S-7 | 已定，移到 2.1（macOS 去掉 App Sandbox） | — |
| S-8 | 没有沙箱可用的 Linux 和 Windows 一样，每条 shell 命令先问人 | 新加 |
| S-9 | 导入的定时任务默认停着，由人逐个打开 | 新加 |
| S-10 | 还是一个 App：桌面安装包都带内核，第一次打开选“在这台电脑上用”或“连接已有主机”。“OpenIP 个人版”用作下载页和本机模式的名字，应用 id、安装器的 `AppId` 不改，老用户能原地升级 | 新加 |

## 3. 现状和差距

| 部分 | 现状 | 桌面版要补的 |
| --- | --- | --- |
| 内核 `ip` | 单进程，空闲内存约 12 MB，启动 3–4 ms（不带配置启动时测的，不含连库和装岗位）；`/ws`、`/mcp`、网页控制台都在一个可执行文件里 | `ip desktop` 子命令 |
| `ip-store` | 只支持 PostgreSQL，`Store` 是具体类型，没有抽象层；实现约 2,700 行（`lib.rs`、`writer.rs`）。用了 `JSONB`、`TSVECTOR` 加 GIN、advisory lock。`rusqlite` 还在，只用来导入旧库 | SQLite 后端（C1） |
| TCMS | 独立进程。`tcms-store` 用 sqlx 的 PostgreSQL 驱动，并依赖行级安全、`LISTEN/NOTIFY`、advisory lock、`UNNEST` 批量写、数组列 | 不只是换驱动，这几样都要有 SQLite 上的替代（C2） |
| 本机运行 `ip local` | 看护 PostgreSQL、tcms、ip 三个进程；Windows 只能在 WSL2 里用；还没发过版 | 目录、初始化的做法可以借用，看护不用 |
| 控制面板 | Flutter App，最新发布 0.8.2；托盘、开机自启、只开一个、通知都有；只会连远端主机 | “本机”模式（C4）、引导页（C5） |
| Windows | 按 `std::os::unix`、`nix` 等关键字查到 19 个文件，见 6.1 | 原生支持（C6） |
| 上下文导出导入 | 没有。要手工拷 `ip.yaml`、上下文仓库，控制台在线改的在数据库里 | `.ipctx`（C7） |
| 发版 | macOS 已经签名加公证；Windows 安装包没签名；Linux 只有 x64 的 `tar.gz`，没有 AppImage、`.deb` 和 arm64 版 App | 带上内核，补 Linux 的包（C8） |

## 4. 结构

```text
┌──────────────── 安装包（一个图标）─────────────────────┐
│  Flutter App：界面、托盘、通知、引导页、系统钥匙串         │
│     │ 拉起、看护、退出时关掉（标准输入输出）                │
│     │ ws://127.0.0.1:<随机端口>/ws，每次启动的随机令牌     │
│     ▼                                                  │
│  ip desktop（内核，一个进程）                             │
│   ├─ 员工运行时、路由、任务、审批                          │
│   ├─ 团队上下文：tcms 各 crate 作为库                     │
│   ├─ SQLite：ip.db、tcms.db                             │
│   └─ 上下文仓库（本地 git）                               │
└────────────────────────────────────────────────────────┘
     │ HTTPS
     ▼  用户自己的模型端点
```

分两个进程的理由：App 已经会说 `/ws`，协议几乎不用改；内核崩了界面还在，App 可以重启它；ToB 和桌面版走同一套协议。

### 4.1 App 和内核怎么接

命令：`ip desktop --home <数据目录>`。内核程序叫 `ip`（Windows 上 `ip.exe`），Windows、Linux 上和 App 的可执行文件放同一个目录，macOS 上在 `.app/Contents/Helpers/`。App 找不到它时没有“本机”模式，只能连已有主机。

1. App 起子进程，模型 key 经环境变量交给它，不写命令行参数、不落盘。用户在引导页选的模型也这样交，是环境变量 `OPENIP_MODEL` 里的一段 JSON，字段名和 `ip.yaml` 的端点一样：

   ```json
   {"endpoint":"glm","base_url":"https://open.bigmodel.cn/api/paas/v4","api":"chat_completions","model":"glm-5.4","api_key_env":"GLM_API_KEY"}
   ```

   key 在 `api_key_env` 说的那个变量里；不用 key 的端点（如本机 Ollama）没有这个字段。内核拿它当默认模型 `<endpoint>/<model>`。写了 `api_key_env` 而那个变量是空的，报 `model_key_missing`（第 4 条）。建议 C3：用户换了提供商、岗位写的端点已经不在时，也用默认模型，和 5.4 第 5 条一样，不要起不来。
2. 内核绑定 `127.0.0.1:0`，生成 32 字节随机令牌，就绪后往标准输出写**一行** JSON，之后标准输出不再写别的：

   ```json
   {"ready":1,"port":51234,"token":"<64 位十六进制>","version":"0.9.0","protocol":1}
   ```

   日志只写标准错误和 `logs/`，令牌不进日志。
3. App 核对 `version` 和 `protocol`（4.2），再带令牌连 `/ws`。桌面模式必须有令牌：现在 `ip serve` 只听本机时可以不要令牌，`ip desktop` 不沿用这一条，因为同一台电脑上别的程序也连得到这个端口。
4. 起不来时，标准输出写一行 `{"error":"<代码>","message":"<给人看的话>"}` 并以非零退出。代码至少有：`home_locked`（数据目录被占用）、`db_open_failed`（数据库打不开）、`db_newer`（数据库版本比程序新）、`config_invalid`（配置不对）、`model_key_missing`（缺模型 key）。App 照原样显示 `message`；这样起不来的不自动重启。60 秒没就绪也算失败。
5. **退出**：App 关掉内核的标准输入，内核读到 EOF 就正常停（等正在做的一轮，最多 60 秒，和 `ip local` 一致）。App 崩溃时管道也会断，内核同样会退，不留孤儿进程。用标准输入而不用信号，是因为 Windows 没有 SIGTERM，现在的 `shutdown_signal` 在 Windows 上只认 Ctrl-C。
6. **看护**：内核意外退出时 App 自动重启一次；1 分钟内再退出就停下，显示原因、“重启”和“打开日志”。
7. **只开一份**：内核在数据目录拿一把文件锁，拿不到就报“数据目录被占用”。
8. 关窗口藏到托盘，内核继续跑；托盘“退出”才关内核。开机自启沿用 App 现有的。电脑睡眠、关机期间错过的定时任务不补跑，和现在的规则一致。

### 4.2 版本

App 和内核在同一个安装包里，版本必须一致。从 0.9.0 起两边共用一个版本号（之前 App 是 0.8.2，内核是 0.8.0），用 `apps/flutter/tool/package/version.sh <新版本>` 一起改，测试和打包脚本都会核对。App 比 `protocol`，也比 `version`，不一致时拒绝连接，提示重新安装。ToB 的内核跟着用这个版本号。

### 4.3 数据目录

| 系统 | 位置 |
| --- | --- |
| Windows | `%LOCALAPPDATA%\OpenIP` |
| macOS | `~/Library/Application Support/OpenIP` |
| Linux | `$XDG_DATA_HOME/openip`，没设时 `~/.local/share/openip` |

目录里是 `ip.yaml`、`ip.db`、`tcms.db`、`context/`（上下文仓库）、`data/`（员工工作目录）、`logs/`、`backups/`。Unix 上目录权限 0700；Windows 上靠用户目录自带的 ACL。

目录由 App 定，经 `--home` 告诉内核。Windows 上不用方案里写的 `%APPDATA%`：它在域账号下会漫游，数据库和工作目录不该跟着漫游（C4 按建议先用 `%LOCALAPPDATA%`，C8 发版前还能改）。

升级：内核启动时自己做迁移，迁移前把两个 SQLite 文件拷到 `backups/<版本>/`（用 SQLite 的备份接口，不直接拷正在写的文件），留最近 3 份。数据库版本比程序新时拒绝启动。

### 4.4 macOS 去掉 App Sandbox（已定）

现在发布的 App 打开了 `com.apple.security.app-sandbox`（`apps/flutter/macos/Runner/Release.entitlements`）。App 拉起的命令行程序[总是继承它的沙箱](https://developer.apple.com/forums/thread/123873)，带来三个问题：

1. 内核只能写 App 自己的容器目录。这可以绕开：把数据放进容器就行。
2. 没有监听端口的权利。这也可以绕开：加上 `com.apple.security.network.server`。
3. **员工的 shell 命令没法再单独隔离。** 内核用 `sandbox-exec` 把每条命令关在员工自己的工作目录里，而已经在沙箱里的进程[不能再给子进程套另一个沙箱](https://developer.apple.com/forums/thread/747880)。这一条绕不开，是主要理由。

| 方案 | 做法 | 好处 | 代价 |
| --- | --- | --- | --- |
| A. 去掉 App Sandbox（**选定**） | App 和内核都不进 App Sandbox，保留 Hardened Runtime、Developer ID 签名和公证；员工命令由内核的 Seatbelt 隔离 | 三个系统结构一样；每条命令都关在员工自己的工作目录里 | App 自己少一层系统限制；老用户存在容器里的设置要迁移；不能上 Mac App Store |
| B. 保留沙箱，数据放容器 | 内核作为子进程继承沙箱，数据在 `~/Library/Containers/<应用 id>/` 下 | 改动最小；员工命令读不到用户的其他文件 | 命令之间没有隔离，能读写容器里的数据库和别的员工的目录，所以 Mac 上也要像 Windows 那样每条都问；用户要拿报告得经过文件选择框 |
| C. App 留在沙箱里，内核作为独立后台程序 | 用 `SMAppService` 注册一个 LaunchAgent，由系统启动内核，不再是 App 的子进程，不继承沙箱 | App 仍有沙箱，员工命令的隔离也在 | 4.1 的启动、传令牌、随 App 退出都用不上，Mac 要单独做一套（系统启动、XPC 或 App Group 传令牌和模型 key）；用户能在“登录项”里关掉它；内核本身照样不受沙箱限制，安全上比 A 多出来的只有界面这一层 |

维护者 2026-12-27 选 A。风险最大的是员工跑的命令，A 对它的隔离比 B 强，又不用像 C 那样给 Mac 单独维护一套。以后要上 Mac App Store 时再看 B。

C4 第一个 PR 去掉了 App Sandbox，并在 GitHub 的 Mac 上测了（工作流 `flutter-macos`，2026-12-27）：

- **隔离有效。** 从 App 进程里拉起内核自己的沙箱测试（`ip-tools` 的 `seatbelt_confines_shell`，用真的 Seatbelt 规则）：读不到别的员工的文件，写不出工作目录，不能联网，不能用 `open` 拉起别的程序。对照：给 App 加回 App Sandbox，同样从 App 里调 `sandbox-exec` 就失败，和上面第 3 条说的一致。测的是调试版 App 进程，真的内核（C3）还没接上。
- **老用户的设置。** 主机列表、令牌、界面语言和皮肤都在登录钥匙串里，不在容器里；在容器里的只有窗口位置，第一次打开时搬过来（`SandboxMigration.swift`），旧容器不删。用 Developer ID 签名并公证的测试包从已发布的 0.8.2 原地升级（`app-release` 工作流的 `macos-upgrade`，主机是假的）：新版带着旧令牌自己连上了原来的主机，窗口的位置和大小没变。只在 GitHub 的 Mac 上跑过，真人的 Mac 上系统会不会为读旧容器弹授权框没看过，C9 验收时看。

## 5. `.ipctx`：导出和导入

一个 zip 文件装一个组织能带走的设定。ToB 主机导出，桌面版导入；桌面版也能导出。它就是第 2 节说的“I.P. 包”：岗位和初始团队上下文在同一个文件里，一次导入。

安装包里不带任何 `.ipctx`。我们自己做的 I.P. 包单独发布、单独下载（放哪见第 12 节）。

### 5.1 包里有什么

| 路径 | 内容 | 来自 |
| --- | --- | --- |
| `manifest.json` | `format: 1`、导出时间、来源 id（随机生成、固定不变）、内核版本、上下文仓库的提交号、每个文件的 SHA-256 和大小 | 导出时生成 |
| `org.json` | 岗位、员工、`org_prompt`、时区、定时任务、每个岗位的模型（端点名、模型名、预算） | `ip.yaml` 合并数据库里的 `org.console` |
| `router.json` | 生效的路由规则 | 数据库的 `router.spec`，没有时取 `ip.yaml` 的 |
| `memory/<岗位 id>.json` | 决策者笔记和岗位记忆摘要的当前文本、更新时间 | 设置表的 `context.notes.<岗位>`、`memory.summary.<岗位>` |
| `context/` | 上下文仓库当前提交的 Markdown 和附件 | TCMS 的 git 仓库 |

岗位记忆只带这两层文本。按对话存的摘要、还没合并的更正、摘要里记的来源对话 id 都不带，因为它们指向没有导出的对话。

**永远不带**：密钥、令牌、设备配对、推送订阅、环境变量名对应的值、员工工作目录、对话、任务、报告。

`org.json` 按**白名单**写字段，没列出的一律不带，以后给配置加字段时不会顺手漏出去。`mcp_servers`、`engines`、`channels`、`data_sources`、`sandbox`、`action_approvals`、`hub`、`node` 整段不带，只在 `manifest.json` 里列出“来源用了哪些”，给导入时提示用。

岗位要用外部工具时，`org.json` 里写 `tool_needs`，每项是：

```json
{"id": "macro", "roles": ["macro-researcher"], "purpose": "取宏观数据", "tools": ["get_fred_series"], "homepage": "https://example.com/docs"}
```

`id` 和 `tools` 是岗位提示词里用到的名字（员工看到的是 `mcp__<id>__<工具>`），`homepage` 只能是 https 链接。不能写命令、参数、服务地址和密钥；多出来的字段忽略并列进导入结果。导出时从 `mcp_servers` 生成 `id`、`roles` 和 `tools`（没写工具白名单的，取服务器当时列出的），`purpose` 和 `homepage` 由导出的人填。

### 5.2 导出

`ip export --out <文件>.ipctx`；控制台和 App 的“设置”里加按钮。

导出前扫一遍所有文本里像密钥的内容（用 TCMS `tcms-core` 的 `redact` 规则）。查到就停下，列出在哪个岗位或条目，由人改掉或明确选择“抹掉再导出”，不提供“原样导出”。

包里会有公司内部的提示词、记忆和团队资料。导出按钮旁边写明这一点，并列出包含的岗位和条目数。

### 5.3 团队上下文为什么不带 git 历史

已定（维护者 2026-12-27）。方案原来建议用 git bundle 保留历史，改成只带当前内容的理由：

- 历史里有已经删掉、归档的内容，密钥扫描也只看得到当前版本，带历史等于把删过的东西一起发出去；
- 读写 bundle、合并分支现在都要靠系统的 `git` 命令（TCMS 的 `tcms-git` 平时用 gix，同步和合并调 `git`），个人电脑上不能假设有。

代价是导入后看不到来源的修改历史，只能看到“从某来源的某提交导入”。条目自己有稳定的 id 和版本号，所以重复导入可以按条目比较，不需要 git 合并。

### 5.4 导入

包可能来自别人，**一律当不可信的输入**：

1. 只解析、不写盘：检查 `format`、校验和、大小（单文件 10 MB、解开合计 200 MB、最多 2 万个文件），拒绝绝对路径、`..`、符号链接和重名文件。`format` 比程序新时提示升级。
2. 预览：几个岗位、几位员工、多少条团队上下文、用到哪些模型、哪些东西会跳过，能展开看每个岗位的提示词。
3. 人确认后写入。整个导入要么都成，要么都不成；写之前先备份一份。
4. 导入**不能**带进任何会执行程序或放宽权限的设置：MCP 服务器命令、引擎、沙箱模式、审批规则都不读。包里有这些字段也忽略，并在结果里列出。
5. 模型按端点名和模型名对应到本机配好的端点；对不上的用用户默认的模型，并在结果里列出。换上的模型没有价格时，岗位的每日预算没法算（现在的配置校验会拒绝），要请用户填价格或去掉这个岗位的预算。
6. 定时任务导入后默认停着（S-9），免得一导入就自己开始花钱。
7. 结果页列出导入了什么、跳过了什么和原因。跳过不算失败。

**再导一次**同一来源的包：

- 岗位、员工按 id 对。本机没改过的直接更新；改过的逐个问“用包里的”还是“留本机的”，默认留本机的。
- 团队上下文按条目 id 对。本机没改过的直接更新；两边都改过的做成一条提议，进审核页；包里没有了的条目不删，列出来。
- 要能判断“本机改没改过”，导入时记下每项导入时的哈希。

## 6. 员工的命令和 Windows

### 6.1 Windows 原生支持

关键字查到的 19 个文件，按要不要改分：

| 类别 | 文件 | 做法 |
| --- | --- | --- |
| 桌面版要用，得有 Windows 实现（7 个） | `ip-tools` 的 `shell.rs`、`fs.rs`、`safe_fs.rs`；`ip-engines` 的 `process.rs`、`subscription.rs`；`ip-server` 的 `host_status.rs`、`attachment_text.rs` | 写 Windows 分支 |
| 只有服务器用（5 个） | `ip-cli` 的 `local/` 四个、`node.rs` | Windows 上不编译这些子命令 |
| 已经分了平台（2 个） | `ip-server` 的 `lib.rs`、`reports.rs` | 核对非 Unix 分支的行为 |
| 只在测试里（5 个） | `ip-tools/src/tests.rs`，`ip-server` 的 `engine_tests.rs`、`check.rs`、`channels/report_delivery.rs`，`ip-runtime` 的 `attachment_files.rs` | 测试按平台开关 |

关键字查不全：`ip-tools` 的 `sandbox.rs`、`jail.rs` 用了 `process_group` 和写死的 `/bin/sh`，也要改。真正的清单以 C6 第一次在 Windows 上编译为准。

两处最要小心，都在敏感路径里：

- **文件工具的边界**（`safe_fs.rs`）。它靠 `openat` 从工作目录的文件描述符逐级往下开，防止符号链接把员工带出工作目录。这是文件工具唯一的防线，Win32 没有对应的接口。Windows 分支改用 NT 的 `NtCreateFile`，从工作目录的句柄一次打开一个名字，拒绝重解析点（符号链接、junction，指向里面的也不跟），还要挡住盘符、UNC 路径、`CON` 这类设备名和 `文件:流` 写法。不能退回到“先检查路径再打开”。做法已在 GitHub 的 `windows-latest` 上用攻击测试验证（`safe_fs/windows_tests.rs`，包括目录在打开之后被原地改成 junction），没在 Windows 10/11 的真电脑上跑过。
- **结束整棵进程树**。Unix 用进程组，Windows 用 Job Object，内核退出时一起结束。子进程先挂起着起，放进 job 再让它跑，不会有漏在外面的。

shell 工具在 Windows 上用系统自带的 Windows PowerShell 5.1（`powershell.exe -NoProfile -NonInteractive`），不要求装 PowerShell 7。工具说明按平台写，让模型知道该写哪种命令。输出和 `>` 写出的文件都改成 UTF-8（5.1 默认是系统代码页和 UTF-16）；环境变量清空，只带一份系统变量的名单。

**shell 在 Windows 上默认不执行，也不告诉模型有它**，要调用方用 `Toolbox::allow_unisolated_shell` 显式打开。C3 做好 6.2 的硬规则以后才打开，在那之前只有测试和 `ip eval --unisolated-shell` 能开，配置文件里写不了。

各岗位提示词里写死的 `grep`、`head`、`python3` 在 Windows 上不一定有。2026-12-27 用真模型在 `windows-latest` 上跑了运维、文档、数据三个岗位的冒烟评测，7/8，员工会自己改写成 PowerShell，没过的一题在 Linux 上也不过（[记录](evals/2026-12-27-windows-roles/README.md)）。说明里写死 `python3` 的四个岗位没跑，做 I.P. 包时定怎么办（[#265](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/265)）。

### 6.2 什么时候先问人

| 系统 | 隔离 | shell 命令 |
| --- | --- | --- |
| Windows | 第一版没有 | **每条都先问人（已定）** |
| macOS | Seatbelt | 高危的先问人（建议） |
| Linux，有可用的 bubblewrap | bubblewrap | 高危的先问人（建议） |
| Linux，没有 | 没有 | 每条都先问人（建议，S-8） |

- 用现有的审批卡片（`action_approvals`，m2-spec D-67）。但现在的规则按岗位写在 `ip.yaml` 里，新建或导入的岗位没有规则就不问。所以“没有隔离就每条都问”要做成**内核里的硬规则**：由沙箱状态决定，对所有岗位生效，配置和导入都关不掉。
- 卡片显示完整命令和工作目录。现在参数超过 1,500 字会截断，截断的命令不能直接批准，要能展开看全文。
- 第一版不做“以后都允许”。
- 现在 15 分钟没人选就按拒绝处理。夜里跑的定时任务因此用不了 shell，打开这类任务时提醒。
- 没有隔离时，批准的命令以用户自己的身份运行，能读写用户的全部文件，也能联网。引导页和卡片都要写明这一点。
- “高危”的默认规则按通配匹配，换个写法就能绕过，它只是提醒，真正的边界是沙箱。默认清单在 C3 定。

## 7. 第一次打开

目标是三步、不到一分钟：

1. **选模型，填 key。** 智谱 GLM（默认）、OpenAI、OpenRouter、本机 Ollama，或自填兼容 OpenAI 的地址。点“试一下”发一次最小请求；报错分清 key 不对、余额不足、连不上。没用真实服务试过的端点（OpenRouter、Ollama）标“未验证”，直到 C9。
2. **导入 I.P. 包。** 选文件或把文件拖进窗口，走 5.4 的预览和确认。旁边给一个“去哪下载 I.P. 包”的链接。可以跳过。
3. **进对话页。** 导入的包里有协调员时，显示一条欢迎消息，是写好的固定文字，不调模型。

key 存在系统的安全存储里（App 已有 `flutter_secure_storage`：Windows 凭据管理器、macOS 钥匙串、Linux Secret Service）。有些 Linux 桌面没有 Secret Service，这时不能悄悄改存明文，提示用户装一个，或者每次启动时重新填。打开 App 时读不出来也不能停在空白窗口：进“连接主机”页，写明原因和装什么，可以重试。改 key 要重启内核，由 App 自动做。

**C5 做到哪（2026-12-27）。** 三步都有了，在 Linux 版 App 里对着假内核和假的模型服务走通。没验的：

- 真内核要等 C3，`OPENIP_MODEL` 现在只有假内核认。
- 没用真 key 试过任何一家模型服务；报错怎么分是照各家文档写的。
- 导入只到选文件，只看后缀、大小和文件头。5.4 的检查、预览、确认和写入等 C7，在那之前 App 会说明“这一版还不能导入”。
- 欢迎消息只在界面上显示，不存进对话记录。

### 7.1 还没导入时

内核照常启动，组织是空的：没有岗位、员工、路由规则，团队上下文是一个没有条目的新仓库。空的岗位和员工列表能通过现在的配置格式检查（用 `ip check` 试过），没试过空组织下的完整启动，C3 要加这个测试。

- 首页显示“还没有数字员工”，主按钮是“导入 I.P. 包”，下面是下载链接，次要入口是“自己新建岗位”（App 已有新建功能）。
- 对话输入框停用并说明原因，不让用户发了消息才看到“还没有任何岗位”的报错。
- 团队上下文页显示空状态，同样指向导入。App 现在没有这一页，加这页时一起做。
- 没有岗位时不调模型，不产生费用。
- App 没连主机时的演示模式带着示例员工和任务（`local_task_progress.dart`）。本机模式不进演示模式；示例内容 C5 已换成不偏向某个岗位的。

### 7.2 导入入口

三处，走同一个流程：引导页第 2 步、空状态的主按钮、“设置 → 导入”。以后可以加双击 `.ipctx` 文件打开，也要先预览、再由人确认。

### 7.3 接外部工具

维护者 2026-12-27 定了两件事：包里只声明、导入后提示缺哪些、用户自己接上；第一版就做“工具”页。下面页面怎么做、有哪些规则是建议，C10 动手前可以改。

有的岗位要用外部工具，比如取某类数据。桌面版对所有 I.P. 用同一套办法，不为某个岗位内置工具：

1. **包里声明。** I.P. 包用 `tool_needs`（5.1）写明哪个岗位需要什么工具、做什么用、说明在哪看。
2. **导入时提示。** 预览和结果页列出“这些岗位还缺工具”。缺工具不挡导入，岗位能用，但员工页标“缺工具：…”，点进去就是接入页。
3. **用户自己接。** “设置 → 工具”里加一个 MCP 服务器，两种填法：
   - 远程：https 地址，加可选的访问令牌；
   - 本机程序：命令、参数、环境变量。
4. **试连。** 存之前先连一次，列出它提供的工具，和包里声明的对一遍，缺的标出来。
5. **选给谁用。** 默认只给声明了需要它的岗位，只交出声明过的工具，用户可以改。

规则：

- 命令和地址只能由用户自己填，不从包里带、不预填。接入页照原样显示包里的说明和链接，并标明“来自 I.P. 包”，不标成我们推荐的。
- 本机程序以用户自己的身份运行，不在沙箱里。存之前写明这一点，由人确认一次。它要的运行环境（Node.js、Python 等）由用户自己装，找不到时报清楚缺什么。
- 令牌和密钥类的环境变量存系统安全存储，启动内核时经环境变量交给它，不写进 `ip.yaml`，也不会被导出。
- 接入信息只属于这台电脑，导出 `.ipctx` 时只剩声明。
- 工具断开或没接时，员工照现有规则会被告知服务器没连上，不能编数据。

**第一版做到哪。** 内核已经支持这两种 MCP 服务器和按岗位、按工具的白名单，但现在只能改 `ip.yaml`，个人用户不会，所以要有这一页。第一版做到增、删、改、试连为止，改完由 App 重启内核生效；不做工具市场、OAuth 登录和自动安装。

例子：宏观研究员的包声明需要 `macro`，会用 Node.js 的用户可以在这一页接上自己装的 [`macro-mcp`](../../macro-mcp/README.md)，FRED 用自己的 key。对桌面版来说它和别的 MCP 服务器没有区别。

## 8. 存储和团队上下文

### 8.1 `ip-store` 的 SQLite 后端（C1）

已实现（2026-12-27，只在 Linux 上测过），代码在 `rust/crates/ip-store/src/sqlite/`。

- `Store` 的公开方法和类型不变，调用方只在打开时选后端。两种后端各有自己的迁移文件和 SQL，不做一套“通用 SQL”。
- 用已经在依赖里的 `rusqlite`（自带 SQLite，MIT）。一个写线程，同时到达的写合并成一个事务；读走连接池，WAL 模式。2026-11-22 之前的 SQLite 版就是这个做法，可以从现有的导入代码和迁移方案反推。
- 语义要和 PostgreSQL 一致：`events.seq` 按提交顺序递增，渠道和 `/ws` 续传都靠它；一个请求失败不影响同一批的其他请求。
- 中文搜索用 FTS5，切词沿用 `segment.rs` 的双字切分。
- 同一套存储测试对两种后端各跑一遍。
- 基准：`ip bench store --check` 加 SQLite 一项，5 万条消息搜索 p95 不超过 10 ms。以前的 SQLite 版是 5.4 ms，目标现实。
- PostgreSQL 的行为和基准不能变差。

实现时定的：

- 打开用 `Store::open_sqlite(<文件>)`。表结构版本记在 `user_version`；比程序新时返回 `StoreError::SchemaTooNew`，文件里有别的表（如 2026-11 以前的旧 `ip.db`）时也拒绝，两种情况都不改文件。4.1 的错误代码和 4.3 的迁移前备份由 C3 接上。
- `synchronous=FULL`：提交返回时已经落盘，断电不丢，和 PostgreSQL 的默认一样。
- 写事务用 `BEGIN IMMEDIATE`，另一个进程同时写同一个文件时排队，每 1 毫秒试一次，最多等 5 秒；不用 SQLite 自带的 `busy_timeout`，它最后每 100 毫秒才试一次，对方连着写时会一直等不到。磁盘满等错误会让整批写入一起失败并报错，之后的写入照常。
- FTS5 用 `ascii` 分词器，正好还原 `segment.rs` 切好的词，不去变音符号，和 PostgreSQL 搜到的一样；相关度用 bm25，PostgreSQL 用 `ts_rank`，排序会有细微差别。
- 删掉的附件、记忆不再读得到，但文件不会变小，旧内容在空闲页被重用前仍留在磁盘上。
- 实测（4 核云主机，`ip bench store`）：5 万条消息搜索 p95 2.5 ms，写入约 1.2 万条/秒，文件 107 MB（含 2 万个任务等其他基准数据）。

### 8.2 TCMS（C2，在 TCMS 仓库）

已实现（2026-12-27，[TCMS #86](https://github.com/GgMacroFinance-dotcom/Team-context-management-system/pull/86)，只在 Linux 上测过），细节以 TCMS 的 `docs/architecture.md` 5.1 和 `docs/spec.md` 6.6 为准。C3 接的时候：

- 引用 `crates/tcms-embed`，用 `rusqlite` 0.41，和内核同一个版本，以后要两边一起升。
- 内核的 `rust-version` 提到 1.89，`rmcp` 从 3.9.0 升到 3.11 以上。
- 审核页还没有进程内的入口，要在 C3 里加。
- 员工只给 `Tcms::agent`；`Tcms::reviewer` 只在人点了批准以后用，这一条由内核守。

先改 TCMS 的 `docs/architecture.md` 和 `docs/spec.md`，再写代码。PostgreSQL 特有的几样要有替代：

| 现在 | SQLite 上 |
| --- | --- |
| 行级安全，数据库再拦一道越权读 | 没有对应的东西。只剩代码里的范围过滤，要加测试：每个读接口用低权限身份读不到范围外的条目 |
| `LISTEN/NOTIFY`，条目变了换索引 | 进程内通知 |
| advisory lock、`FOR UPDATE` | 单写连接加 `BEGIN IMMEDIATE` |
| `UNNEST` 批量写、数组列、`jsonb` | 事务里逐行写、JSON 文本 |

另外开放一组进程内可调用的接口：取上下文包、搜索、读条目、提议、审核。身份由内核按岗位直接给，不发令牌；agent 仍然不能批准自己的提议。

内核用 git 依赖引用 TCMS，锁定到具体提交。两边合在一个可执行文件里要注意：

- **SQLite 只能链接一份。** `rusqlite` 0.41 要 `libsqlite3-sys` 0.39，`sqlx-sqlite` 0.9.1 接受 0.30.1 到 0.41 以下，今天能共用 0.39；但 `rusqlite` 升到 0.44 就会冲突。C2 可以让 TCMS 也用 `rusqlite`，动手时定。
- 内核的 release 构建是 `panic = "abort"`，TCMS 里的 panic 会带走整个内核，C2 要查一遍。
- TCMS 要 Rust 1.89，内核写的是 1.85，要一起提。
- TCMS 是 MIT，和 Apache-2.0 兼容，安装包里带上它的许可声明。打包时 `kernel_licenses.py` 把编进内核的每个依赖的许可（含 TCMS）收成 `LICENSES-kernel.txt`。

### 8.3 审核页

员工提的团队上下文修改要人批准。现在审核页由 `tcms serve` 提供，桌面版没有这个进程。建议内核把 TCMS 的审核页挂在自己的端口上，App 里点“审核”用系统浏览器打开，带一次性登录码；以后再做成 App 的原生页面。C3 动手前定。

## 9. 分步

| 步 | 做什么 | 依赖 | 完成条件 |
| --- | --- | --- | --- |
| C0 | 这份规格和 backlog 条目 | — | 规格合并 |
| C1 | `ip-store` 加 SQLite 后端 | C0 | 两种后端都过全部存储测试；SQLite 搜索 p95 ≤ 10 ms |
| C2 | TCMS 加 SQLite 后端和进程内接口 | C0 | TCMS 的测试对 SQLite 跑通，含越权读的测试；`tcms bench` 加 SQLite 一项 |
| C3 | `ip desktop`：一个进程、数据目录、4.1 的启动和退出约定、6.2 的硬规则 | C1、C2 | 空目录到 `/healthz` 正常 1 秒内；父进程被强杀后内核自己退出；`ip bench startup` 加桌面模式 |
| C4 | App 的“本机”模式 | C3（可先用假内核） | 三个系统上各启动一次、对话一次、退出后没有残留进程 |
| C5 | 引导页、没导入时的空状态 | C4（导入一步要 C7） | 没用过的人三步内开始对话；跳过导入时每个页面都指得到导入入口 |
| C6 | Windows 原生支持 | C0 | `windows-latest` 上 `cargo test` 通过；文件边界的攻击测试通过；员工能跑一条 PowerShell 命令、写一份报告 |
| C7 | `.ipctx` 导出、导入；做出第一批单独发布的 I.P. 包 | C1、C2 | 从 ToB 主机导出，空的桌面版导入后能答对 `evals/team-context.yaml` 这类题；恶意包的测试（路径穿越、超大、带 MCP 命令）都被挡住 |
| C10 | “工具”页和 `tool_needs`（7.3） | C4、C7 | 导入一个声明了工具的测试包，提示缺什么；接上测试用的远程和本机 MCP 服务器后员工能调用；包里夹带的命令不会被执行 |
| C8 | 打包、签名、发布 | C4、C6 | 三个系统的 CI 里装好、启动、过健康检查、关掉、卸载 |
| C9 | 真机验收 | C5、C7、C8、C10 | Windows、macOS、Linux 各一台真电脑，从下载、导入一个 I.P. 包到用真实模型跑完其中一个岗位的冒烟题，记录进 `docs/ip/` |

C1、C2、C6 可以同时开始。C10 是后加的编号，排在 C9 前面。C9 之前一律不写“已上线”“已验证”。

**先试、再铺开的**，每项都可能改设计，放在所属步骤的第一个 PR：

1. macOS 去掉 App Sandbox 后，员工命令的隔离真的起作用，老用户的设置迁得过来（C4）。
2. Windows 上按句柄逐级打开文件的做法成立（C6）。2026-12-27 在 GitHub 的 `windows-latest` 上验证成立，见 6.1。
3. 内核和 TCMS 能链接成一个可执行文件，体积多少（C2 末）。2026-12-27 在 Linux x86_64 上试过，能：`ip` 从 29.5 MB 变成 37.3 MB，gzip 以后从 12.5 MB 变成 15.6 MB。

## 10. 打包和更新

| 系统 | 包 | 签名 | 还缺 |
| --- | --- | --- | --- |
| Windows 10/11 x64 | 现有的 Inno Setup 安装器，装在用户目录、不要管理员权限 | 没签名，SmartScreen 会提示 | 代码签名，见下 |
| macOS 13 以上，Apple 芯片和 Intel | `.dmg`，内核合成两种架构 | Developer ID 加公证，已有 | 带内核的包还没用苹果证书签过、没公证过 |
| Linux x64、arm64 | AppImage、`.deb` | 可选 GPG | — |

打包脚本和安装测试在 `apps/flutter/tool/package/`，由工作流 `desktop-package` 跑：打包，再在三个系统上装好、打开、查内核、卸载。PR 里只出测试包（Actions 的产物，留 14 天，没有正式签名）。

发布时打 `app-v*` 标签：`flutter` 调用 `desktop-package`，测过的 Windows、Linux 包挂到同名的 Release 草稿；`app-release` 把两种架构的内核放进 App，签名、公证后也挂上去，再在两种芯片的 Mac 上装一遍。草稿由维护者公开。第一次用这套发布前：

- C9 真机验收做完，维护者同意发布；
- README 下载表里 Linux 一行从 `linux-x64.tar.gz` 改成 AppImage 和 `.deb`（x64、arm64），以后不再出 `tar.gz`。

**Windows 签名（2026-12-27 查的）。** 原来写“买证书，否则会被 SmartScreen 拦住”，不准确：[微软说](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation)签了名的新程序照样先提示，信誉靠下载量慢慢积累，EV 证书也不再例外。签名的好处是显示发布者名字，而且信誉能跟着证书带到下一版；没签名的每一版都从头积累。能选的（[微软的比较](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options)）：

| 办法 | 花费 | 限制 |
| --- | --- | --- |
| [SignPath 基金会](https://signpath.org/terms)（维护者 2026-12-27 选定先申请） | 免费 | 只给开源项目，要申请；发布者显示成 SignPath Foundation；每次发布要人点批准；项目主页要有签名说明 |
| OV 证书 | 一年 150–300 美元 | 要核验身份 |
| Azure Artifact Signing | 一个月约 10 美元 | 个人只限美国、加拿大，公司另加欧盟、英国 |
| 上 Microsoft Store | 免费 | MSIX 由商店签名，不会有 SmartScreen 提示；要改打包方式，没试过 |

申请条件、差哪些、什么时候交，见 [windows-signing.md](windows-signing.md)。

Linux 上：

- `.deb` 装在 `/opt/intelligent-position`，依赖从可执行文件算出来，另外推荐装 `bubblewrap`（没有它每条 shell 命令都要先问人，6.2）和一个 Secret Service。
- AppImage 用系统的 GTK 3、libsecret 和托盘库，不打进包里，因为托盘库依赖的 `libayatana-indicator` 是 GPL-3.0。缺的时候弹窗说缺哪个、怎么装。

- 内核和 App 放在同一个安装目录或 `.app` 包里，不从网上另外下载。
- 升级和卸载前先让内核退出，否则 Windows 上文件被占用：App 开着时安装器照旧提示先关掉；App 关了、内核还在收尾时，安装器等它，最多 70 秒，不强行结束。卸载默认保留数据目录，Windows、Linux 上会说在哪；macOS 是把 App 拖进废纸篓，没有地方提示。
- 安装包目标 100 MB 以内。2026-12-27 的测试包：Windows 20 MB，macOS 52 MB（两种架构），Linux 的 `.deb` 18 MB、AppImage 24 MB。内核里还没有 TCMS，加上以后每种架构约多 3 MB。
- 第一版只在“设置 → 关于”里查 GitHub Releases，有新版时给链接。还没做。

## 11. 安全要点

- 端口只听 `127.0.0.1`，必须带令牌，沿用 `/ws` 的 `Origin` 检查。`/healthz` 不要令牌，只返回状态和版本。
- 模型 key 只在系统安全存储和内核进程的环境里。员工的 shell 子进程清空环境变量，拿不到；但在没有隔离的系统上，用户批准的命令以同一个用户运行，理论上能读到内核进程的内存和安全存储，这也是每条都要问的原因。
- 导入的提示词可能带恶意指令。挡它的是 5.4 的限制、沙箱和审批，不是对提示词的检查。
- 不收集使用数据。除了用户配的模型、MCP 服务器和查新版，桌面版不主动连外网。
- 用户接的本机 MCP 程序权限等同用户本人，和 ToB 一样；命令只能由用户自己填（7.3）。
- 动到敏感路径的步骤：C10（MCP）、C3（鉴权、令牌）、C4、C5（App 连主机、存 key、把 key 交给内核）、C6（工具和沙箱）、C7（导入），C1、C2 按“拿不准就算”处理，都要工程师读过再合并。

## 12. 还没定的

| 事 | 建议 | 什么时候要定 |
| --- | --- | --- |
| “工具”页的细节 | 按 7.3 | C10 前 |
| 其余建议 | 见 2.2 | 审这份规格时 |
| 我们自己做的 I.P. 包在哪下载 | 放本仓库的 GitHub Releases，和安装包分开发；具体做哪些岗位不在这份规格里定 | C7 前 |
| Windows 数据目录用 `%APPDATA%` 还是 `%LOCALAPPDATA%` | C4 先按 `%LOCALAPPDATA%` 做了 | C8 前 |
| 审核页怎么放 | 内核挂现有的网页 | C3 前 |
| macOS、Linux 的“高危”默认清单 | C3 里提一份 | C3 |

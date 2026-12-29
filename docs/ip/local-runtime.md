# 本机运行环境：装了内核和团队上下文系统的电脑就是运行环境

> 2026-12-09 维护者定：“只要是安装了内核和整套上下文管理系统的计算设备，都能作为运行环境。”用户下载安装我们的内核，就能把自己的电脑当服务器用，员工在这台电脑上后台干活，不需要云主机。
> 这份文档是这件事的规格和使用说明。代码在 `rust/crates/ip-cli/src/local/`，安装脚本和打包脚本在 `rust/deploy/local/`，发布工作流是 `.github/workflows/runtime-release.yml`。

## 1. 是什么

一台电脑上跑完整的一套，三个进程，都只给这台电脑自己用：

```text
             浏览器、App（本机）
                    │ http://127.0.0.1:7878
┌───────────────────▼──────────────────────────────────────┐
│ ip local run（看护进程，装成登录后自动起的后台服务）       │
│                                                          │
│  ip serve ──MCP──▶ tcms serve ──┐                         │
│  （内核：员工、控制台）  （团队上下文，审核页 :7341）      │
│      │                          │                         │
│      └──────────▶ PostgreSQL ◀──┘  只监听 127.0.0.1       │
│                  （schema ip / tcms，两个角色互不授权）    │
└──────────────────────────────────────────────────────────┘
        数据都在 ~/.ip：数据库、上下文仓库（git）、员工工作目录、配置、密钥
```

和 Docker 部署（[deploy-docker.md](deploy-docker.md)）是同一套东西，区别是不要 Docker、不要 root：PostgreSQL 用安装脚本下载的一份（或机器上已有的），进程由 `ip local run` 看护，系统的服务管理（Linux 的 systemd 用户服务、macOS 的 launchd）负责开机自启和崩溃重启。

模型还是走云端的 API（默认智谱 GLM），只有“干活的地方”在这台电脑上：员工的工作目录、写的报告、shell 命令、外部引擎（Codex、Claude Code）都在本机。

## 2. 支持哪些系统

| 系统 | 状态 |
| --- | --- |
| Linux x86_64、aarch64（glibc） | 在开发容器（Ubuntu 24.04，x86_64）里从安装脚本到三个进程起来、团队上下文取到包、正常停止都真跑过（PostgreSQL 16，假的模型 key） |
| macOS Apple 芯片、Intel | 内核原来在 macOS 上编译不过（`ip-tools` 里一处文件权限的类型），已修；在 Linux 上交叉检查（`cargo clippy --target aarch64-apple-darwin`）通过。**没在真 Mac 上跑过**；发布工作流的 Apple 芯片任务会在 GitHub 的 Mac 上真装一遍 |
| Windows | 不支持原生运行（内核用了 Unix 的文件和进程接口）。在 WSL2 的 Ubuntu 里按 Linux 装 |

## 3. 目录

`~/.ip`（`--home` 或环境变量 `IP_HOME` 可换）：

| 路径 | 内容 |
| --- | --- |
| `app/` | 安装包：`bin/ip`、`bin/tcms`、`share/`（示例配置、示例数据、`macro-mcp`）。升级时整个换掉 |
| `pgsql/` | 安装脚本下载的 PostgreSQL（机器上已有 14 以上的就不下载） |
| `local.json` | 端口、PostgreSQL 和 tcms 在哪，不含密钥 |
| `secrets.env` | 数据库密码、每个岗位的 TCMS 令牌、审核令牌、模型的 key。权限 0600 |
| `ip.yaml` | 组织配置，从示例配置生成，之后归用户改（控制台在线改的部分照旧存在数据库里） |
| `pg/data/` | PostgreSQL 数据目录 |
| `run/` | PostgreSQL 的 Unix 套接字 |
| `context/` | 团队上下文仓库（git，分支 `main`），可以配自己的远端备份（TCMS 的 `TCMS_REMOTE`） |
| `data/` | 员工工作目录等（`ip.yaml` 的 `data_dir`） |
| `logs/` | macOS 后台服务的日志；Linux 的日志在 journald |

整个目录权限 0700。

## 4. 安装和初始化

### 4.1 一条命令

```sh
curl -fsSL https://raw.githubusercontent.com/GgMacroFinance-dotcom/Intelligent-Position-release/main/rust/deploy/local/install.sh | sh
```

要先有 `git`（macOS 上 `xcode-select --install`）。默认选版还需要 `python3`，只用标准库。首次发布内核包之前，请先按 [Rust README](../../rust/README.md) 从源码运行。

1. 分页读取 GitHub 发布列表，只看 `v主版本.次版本.补丁号` 正式版，跳过 App、桌面版、草稿和预发布。选当前系统和 CPU 同时有 `ip-runtime-<平台>.tar.gz` 和同名 `.sha256` 的最高版本，下载并校验后解到 `~/.ip/app`。
2. 机器上有 PostgreSQL 14 以上（`pg_config` 找得到）就用它；没有就从 [theseus-rs/postgresql-binaries](https://github.com/theseus-rs/postgresql-binaries)（PostgreSQL 许可）下载一份，同样校验 `.sha256`，解到 `~/.ip/pgsql`。
3. `ip local init`（见下一节）。
4. `ip local service install`，装成登录后自动起的后台服务。
5. 提示把模型的 key 填进 `~/.ip/secrets.env`。填好后几秒内自动起来，不用重启。

没有匹配的正式包、发布列表查询失败或校验失败时，脚本会在替换程序前停止。若 GitHub API 限流，可稍后重试，或用 `IP_VERSION` 指定已发布的内核标签。`IP_DOWNLOAD_BASE` 可指向含有包和校验文件的镜像目录，优先于 `IP_VERSION`。这两种方式都跳过内核选版，不需要 Python。

再运行一次就是升级，换掉 `app/`，数据和配置不动，重启后台服务。其他环境变量见脚本开头。

### 4.2 `ip local init` 做什么

每台电脑做一次。按顺序：

1. 找齐要用的东西，缺了在动手之前就报：PostgreSQL（14 以上，要有 `initdb`、`postgres`、`psql`、`pg_isready`）、`tcms`（发布包里和 `ip` 放在一起）、`git`、示例配置。
2. `initdb`：超级用户 `postgres`，随机 64 位十六进制密码（经 0600 的临时文件交给 initdb，用完删掉），`scram-sha-256`，UTF-8。端口从 54329 起找一个空的。
3. 临时起 PostgreSQL，建库 `ip`、角色 `ip_app`（schema `ip`）和 `tcms_app`（schema `tcms`），两边互不授权，收回 `public` 的建表权限，和 Docker 部署的 `deploy/postgres-init/01-roles.sh` 一样。SQL 从标准输入交给 `psql`，密码不出现在命令行参数里。
4. `git init -b main` 团队上下文仓库，给示例配置里的每个岗位发一个 TCMS 令牌（`tcms token add --role <岗位 id>`），再发一个审核令牌。
5. 写 `secrets.env`（0600）、`ip.yaml`、`local.json`，停掉 PostgreSQL。`local.json` 最后写，它在就说明初始化做完了；中途失败时删掉目录重来。

`ip.yaml` 由示例配置 `ip.example.yaml` 按行改出来，注释都留着（`config_gen.rs`）：

- `data_dir`、示例数据、`macro-mcp` 的路径换成绝对路径；
- 这台电脑没有 bubblewrap 时，macOS 上 `sandbox.mode` 改成 `seatbelt`（系统自带的 `sandbox-exec`），别的系统改成 `none`，见第 6 节；
- `mcp_servers` 里每个岗位加一项本机 tcms（服务器名 `tcms-<岗位>`，长的截短加序号，MCP 服务器名最长 24 个字符），`team_context` 给每个岗位接上。

每一处改动都要求在示例里恰好出现一次，示例改了格式时 `ip local init` 和单元测试都会报错，不会悄悄生成不对的配置。生成后用和 `ip serve` 一样的校验检查一遍。

### 4.3 模型的 key

示例配置里同时写了 OpenAI 和智谱两个端点，默认所有岗位用智谱。原来 `ip serve` 要求每个写了 `api_key_env` 的端点都有 key，只用智谱的人也得填 OpenAI 的。现在启动配置里没有岗位用到的端点（看岗位的默认和升级模型、员工单独换的模型、记忆模型、语义路由模型；用外部引擎的岗位不算）缺 key 时只记一条警告，照样登记不带 key；之后在控制台把岗位换到它上面，调用会被服务商以 401 拒绝，错误写进那一轮。用到的端点缺 key 仍然启动失败。这和 `ip check` 原来的判断一致（`Config::endpoints_in_use`、`Config::required_env`）。

## 5. 后台运行

`ip local run` 是看护进程，后台服务跑的就是它：

1. 起 PostgreSQL（`-h 127.0.0.1 -k ~/.ip/run`），`pg_isready` 说好了再往下。
2. `tcms reindex`（人在上下文仓库里直接改过时同步一次），再起 `tcms serve --listen 127.0.0.1:7341`，等 `/healthz`。
3. 查 `ip serve` 启动必须的环境变量（`Config::required_env` 加 `IP_DATABASE_URL`）。缺 key 时不起 `ip serve`、也不退出，每 10 秒看一次 `secrets.env`，填上就起；免得服务管理器一直崩溃重启。`ip local status` 会写还差哪个。
4. 起 `ip serve --config ~/.ip/ip.yaml`，工作目录是 `~/.ip`。

子进程的环境是本进程的环境加 `secrets.env`，两边都有的以本进程为准（临时 `export` 的值能盖过文件）。

看护进程启动时先解析 `secrets.env`。如果文件格式有误，先报错退出，不启动数据库。只缺模型 key 时照常启动 PostgreSQL 和 TCMS。在等待 key 期间，每轮用同一次读取的结果做检查和启动。此时如果文件暂时写坏，已运行的两个服务保持在线，修正后看护进程会继续尝试启动 I.P.。

**崩溃**：任何一个进程意外退出，看护进程按 ip → tcms → PostgreSQL 的顺序停掉其余的，以非零退出码退出，由服务管理器过 5 秒重启整套。**停止**：收到 SIGTERM、SIGINT 时按同样顺序正常停下（ip 最多等 60 秒做完正在进行的一轮，PostgreSQL 用 fast shutdown），退出码 0。

服务文件：

| 系统 | 文件 | 要点 |
| --- | --- | --- |
| Linux | `~/.config/systemd/user/intelligent-position.service` | `Restart=on-failure`、`RestartSec=5`、`KillMode=mixed`（SIGTERM 只发给看护进程，由它按顺序停）、`TimeoutStopSec=150`。不登录也要跑（比如重启以后）时执行一次 `sudo loginctl enable-linger <用户>` |
| macOS | `~/Library/LaunchAgents/tech.openip.runtime.plist` | `RunAtLoad`、`KeepAlive.SuccessfulExit=false`、`ExitTimeOut=150`，日志写 `~/.ip/logs/runtime.log` |

服务管理器给的环境变量很少，安装服务时把当前的 `PATH` 写进服务文件，员工调的 `node`、`git`、`codex` 才找得到。装了新工具后重新运行一次 `ip local service install`。

### 5.1 命令

| 命令 | 做什么 |
| --- | --- |
| `ip local init` | 第 4.2 节 |
| `ip local run` | 在前台运行，Ctrl-C 停 |
| `ip local status` | 三个进程在不在、还差哪个 key、服务装没装 |
| `ip local service install` / `uninstall` / `restart` | 装（并马上启动）、卸（数据留着）、重启（改了 `secrets.env` 或 `ip.yaml` 之后） |
| `ip local exec ip -- <参数>` | 带上数据库地址和密钥跑一条 ip 命令，如 `ip local exec ip -- check --config ~/.ip/ip.yaml`、`ip local exec ip -- device pair --config ~/.ip/ip.yaml --name 手机` |
| `ip local exec tcms -- <参数>` | 同上，跑 tcms，如 `ip local exec tcms -- proposals`、`ip local exec tcms -- import ~/资料 --into org` |

## 6. 安全

本机运行环境装在用户自己的电脑上，默认只给这台电脑自己用：

- **只监听本机**：PostgreSQL、tcms、ip serve 都只监听 `127.0.0.1`。`ip local init --addr` 不接受非本机地址。控制台不要令牌（和 `ip serve` 监听本机时一样，靠 `Host` 和 `Origin` 检查挡住别的网页）。
- **想让手机连**：先在 `ip.yaml` 里配 `auth_token_env`、把令牌写进 `secrets.env`，再把 `local.json` 的 `ip_addr` 改成局域网地址，手机用 `ip local exec ip -- device pair` 配对。这样控制台就暴露在局域网里了，只在信任的网络里这么做。经公网访问要另加 HTTPS 反向代理，这一版不管。
- **密钥**：数据库密码都是随机生成的 64 位十六进制，只存在 `secrets.env`（0600）和 PostgreSQL 里；`secrets.env` 不进 git、不发给别人。TCMS 只存令牌的哈希。
- **数据库角色**：`ip_app`、`tcms_app` 各管自己的 schema，互不授权；超级用户密码只在 `secrets.env` 里，看护进程不用它。
- **员工的 shell 命令**：Linux 上装了 bubblewrap 时照旧在沙箱里跑（[deploy-docker.md](deploy-docker.md)“资源上限”）。macOS 没有 bubblewrap，`sandbox.mode` 是 `seatbelt`：员工的 shell 命令在系统自带的 `sandbox-exec` 里跑，只能写工作目录和 `/tmp`，读不到 `/Users`、外接卷和数据目录里的文件内容，默认断网（[m2-spec](m2-spec.md) D-73）。**它比 bubblewrap 弱：进程和别的系统目录照样看得到，也不限资源。** 都没有的系统上是 `none`：不隔离，以你的身份直接运行，`ip local init` 会提示。
- **MCP 服务器**（`macro-mcp`、tcms 以外的）照旧以子进程运行、权限等同本服务，和云主机上一样。外部引擎在 Linux 上包一层 bubblewrap，在 macOS 上靠它们自己的 Seatbelt 沙箱（D-73）。
- **下载**：安装包和 PostgreSQL 都用发布方给的 `.sha256` 校验；校验和和安装包来自同一个地方，只能防传坏，防不了发布地址本身被换掉。程序还没有签名（macOS 用 curl 下载不会带隔离标记，能直接运行）。

## 7. 打包和发布

`rust/deploy/local/package.sh <平台> <ip> <tcms> <输出目录>` 打出 `ip-runtime-<平台>.tar.gz` 和 `.sha256`，包里是 `bin/ip`、`bin/tcms`、`share/ip.example.yaml`、`share/examples/macro-data/`、`share/macro-mcp/`（没有运行时依赖，要 Node.js 18.17 以上才能用宏观取数）、`LICENSE`、`NOTICE-tcms`（TCMS 是 MIT）、`install.sh`。

`runtime-release` 工作流：打 `v*` 标签（或手动触发）时在四个平台上编译 `ip` 和 `tcms`（TCMS 从它的公开仓库取，默认 `main`），打包，然后在同一台机器上用包里的 `install.sh` 真装一遍（用机器上的 PostgreSQL、假的模型 key）、起三个进程、看两个健康检查和 `ip check` 里团队上下文一项、再停掉。Intel Mac 是交叉编译的，跑不了这一步。打标签时把包挂到 GitHub Release，安装脚本从所选内核版本的 `releases/download/<tag>/` 取包。

这改了发布前清单 R-13（“先只发源码，预编译二进制和镜像以后再加”）：本机运行环境要下载即用，必须发预编译程序。

## 8. 测过什么

- 单元测试：示例配置生成的 `ip.yaml` 通过和 `ip serve` 一样的校验、路径和团队上下文都对；示例改了格式时报错；MCP 服务器名不超长、不重名；systemd、launchd 服务文件的转义；`secrets.env` 的解析；只有用到的端点要 key。
- 开发容器里（Ubuntu 24.04 x86_64，PostgreSQL 16.15，非 root 用户），用本机打的安装包跑 `install.sh`（`IP_DOWNLOAD_BASE=file://...`、`IP_PG_BIN`、`IP_NO_SERVICE=1`）：初始化成功；`ip local run` 在没填 key 时起了 PostgreSQL 和 tcms、等 key；填上（假的）key 后十几秒内 ip serve 起来，`/healthz` 正常；`ip check` 里 13 个 MCP 服务器都连上，12 个岗位都从本机 tcms 取到了上下文包；SIGTERM 后三个进程按顺序停掉、没有残留；手动杀掉 tcms 后看护进程停掉其余进程、以非零退出码退出；再运行一次 `install.sh` 走升级分支。
- 2026-12-29，Windows 本机 WSL2 Ubuntu 26.04 x86_64 的 systemd 用户服务实测通过，详见下文。
- 还没测的有真 Mac 登录后的 launchd、首次发布后从 GitHub 下载内核包、真实模型对话。WSL2 的服务测试未覆盖整机重启或未登录时自动启动。

### 8.1 systemd 用户服务复验（#206）

使用非 root 用户，systemd 259，基线 `6a1c842` 加本次修复。用锁定依赖构建 ip 0.8.0 和 TCMS 0.1.0（`a9ca755`），使用开发构建和独立临时目录。测试前确认没有同名用户服务和占用中的目标端口。

1. 用 `package.sh` 打包，在 `install.sh` 中用 `IP_DOWNLOAD_BASE=file://...` 取本机包，指定 `IP_PG_VERSION=19.0.0`，由脚本从 theseus-rs 下载并校验 PostgreSQL。用 `IP_NO_SERVICE=1` 分开验证初始化和装服务。数据库角色、团队上下文仓库和 12 个岗位令牌初始化成功，数据目录权限为 0700，密钥文件为 0600。
2. 执行 `ip local service install`，确认用户服务为 enabled 和 active。未设置模型 key 时，PostgreSQL 和 TCMS 只监听回环地址，控制台未启动，等待超过一个轮询周期后看护进程没有重启。
3. 在等待期间追加格式错误的行，`ip local status` 报配置问题，两个服务保持运行。修复文件并写入占位 key 后，看护进程 PID 不变，7341 和 7878 的 `/healthz` 都返回 200。没有请求模型。
4. 用 `ip local service restart` 重启，健康检查恢复。再单独终止该实例的 TCMS 子进程，systemd 自动重启整套服务一次，健康检查再次通过。
5. 执行 `ip local service uninstall`，用户服务消失，三个端口全部释放，配置保留，`pg_controldata` 显示 `shut down`。

另用两个独立的新数据库目录检查启动时格式错误。原版报错后进程已退出，但遗留 `postmaster.pid`，`pg_controldata` 显示 `in production`。修复后在启动 PostgreSQL 前报错，未留下 PID 文件，数据库保持 `shut down`。

## 9. 以后

- 控制台里的“设置”引导：第一次打开时填模型的 key，不用手改 `secrets.env`。
- Windows 原生支持。
- 多台运行环境之间协作。接同一个控制台见 [multi-node.md](multi-node.md)：本机运行环境可以作为节点加入一个总控，只往外连，控制台照旧只监听 `127.0.0.1`。一台上的员工给另一台派活（跨节点派活）以后再做。
- 程序签名和公证（macOS 用 app-release 工作流里已有的 Developer ID）。

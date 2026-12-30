# 参与开发

## 流程

1. 开工前看一眼[未完成事项](../docs/ip/backlog.md)、带 `backlog` 标签的 issue 和开放的 PR，避免两个人（或两个 Claude）做同一件事。
2. 从 `main` 拉分支，名字用 `<你的名字>/<做什么>`，例如 `alice/store-event-log`。不要直接推 `main`。
3. 改动尽量小，一个 PR 只做一件事；PR 描述写清楚改了什么、怎么验证的、哪些还没验。
4. 合并规则（2026-11-11 定）：
   - **动到敏感路径的 PR，必须有一位工程师读过代码再合并。** 在 PR 描述里写明动了哪一类。
   - 其他 PR 本地检查通过后可以直接合并。

敏感路径是出了错会越权、泄密或者在主机上乱执行的那部分。`crates/`、`deploy/` 相对 `rust/`，`apps/`、`.github/` 相对仓库根目录。

| 类别 | 路径 |
| --- | --- |
| 工具和沙箱 | `crates/ip-tools/`、`crates/ip-runtime/src/shell_guard.rs`（桌面版哪些 shell 命令先问人）、`crates/ip-runtime/src/action_approval.rs`（高危操作审批）、`crates/ip-server/src/attachments.rs`、`crates/ip-server/src/attachment_text.rs`、`crates/ip-runtime/src/attachment_files.rs`（附件读写、转文字与删除） |
| 令牌与鉴权 | `crates/ip-server/src/ws.rs`、`crates/ip-server/src/devices.rs`（设备配对、设备令牌与权限）、`crates/ip-server/src/events.rs`（断线补发）、`crates/ip-server/src/origin.rs`、`crates/ip-server/src/mcp.rs`、`crates/ip-runtime/src/gateway.rs`、`crates/ip-server/src/hub/`（节点表、加入码、节点令牌、转发）、`crates/ip-server/src/node_link.rs`（节点连总控、带节点令牌）、`crates/ip-server/src/node_wire.rs`，以及 `crates/ip-server/src/app.rs`、`config.rs` 里读密钥和校验令牌的部分；Flutter App 配对、存令牌、带令牌连主机的 `apps/flutter/lib/src/pairing.dart`、`storage.dart`、`host.dart`、`protocol/client.dart`，以及桌面版拉起本机内核、接它的令牌、交模型 key 的 `desktop/kernel.dart`、`desktop/model_setup.dart`（带 key 试连模型）和 `ui/model_form.dart`（填 key） |
| MCP | `crates/ip-mcp/` |
| 本机运行环境 | `crates/ip-cli/src/local/`（生成数据库密码和令牌、写密钥文件、起 PostgreSQL 和 tcms）、`deploy/local/`（打包、下载校验和安装测试）、`.github/workflows/runtime-release.yml`、`.github/workflows/runtime-macos.yml` |
| 桌面版内核 | `crates/ip-server/src/desktop/`（令牌、隔离、哪些配置不能写、审核页的登录码、迁移前备份、试连和接上用户自己的 MCP 服务器）、`crates/ip-cli/src/desktop.rs`；Flutter App 存工具的令牌、交给内核的 `apps/flutter/lib/src/local_tools.dart`、`tool_client.dart`、`host_http.dart`，和确认运行本机程序的 `ui/tools_page.dart` |
| I.P. 包（不可信的输入） | `crates/ip-pack/`（解包和检查）、`crates/ip-server/src/pack/`（导出时脱敏、导入、写到一半退回）、Flutter App 带令牌调这些接口的 `apps/flutter/lib/src/pack_client.dart` |
| 外部渠道 | `crates/ip-connectors/`、`crates/ip-server/src/channels.rs` 和 `crates/ip-server/src/channels/`（含报告投递） |
| 外部引擎 | `crates/ip-engines/`、`crates/ip-runtime/src/engine.rs` |
| 推送 | `crates/ip-server/src/notify.rs`（接收范围、通知预览）、`crates/ip-server/src/webpush.rs`（推送密钥、只往已知推送服务发）；推送中转 `crates/ip-relay/`（持有 APNs、FCM 凭据）；Flutter App 存推送私钥、解密的 `apps/flutter/android/app/src/main/kotlin/dev/intelligent_position/ip_app/`（`IpPush.kt`、`WebPushCrypto.kt`）、`apps/flutter/ios/Shared/`（`WebPushCrypto.swift`、`PushKeychain.swift`、`PushNotice.swift`）、`apps/flutter/ios/NotificationService/`、`apps/flutter/ios/Runner/IpPush.swift` 和两个 `.entitlements`（钥匙串共享分组、推送权利），以及 `apps/flutter/lib/src/push/` |

拿不准算不算，就按敏感路径处理。文件拆分或改名后，按它承担的职责判断，同时更新上表。

[存量复核 #140](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/140) 按对应提交记录。复核者写清检查的边界、验证结果和未覆盖的环境。作者自测和 CI 可以作为参考，不能替代独立复核。

CI 已恢复（2026-11-13）。改到 `rust/**` 或 `.github/workflows/rust.yml` 的 PR 会自动跑 `rust` 工作流，合并前要看到它通过，PR 描述里写明 CI 结果。提交信息不要加 `[skip ci]`，否则这次推送不跑 CI。只改文档的 PR 不触发 `rust` 工作流。每个 PR 另外跑 `dco` 工作流：每个提交都要用 `git commit -s` 带上 `Signed-off-by` 一行（见根目录 [CONTRIBUTING.md](../CONTRIBUTING.md)）。提 PR 前最好先在本地跑一遍下面的检查。

## 本地检查（和 CI 一致）

```sh
cd rust
export IP_TEST_DATABASE_URL=postgres://postgres:ip@127.0.0.1:5432/postgres   # 存储测试要一个 PostgreSQL，见 README“快速开始”
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
IP_TEST_BACKEND=sqlite cargo test -p ip-runtime -p ip-server   # 动了存储时：桌面版的 SQLite 后端也跑一遍
cargo build --release && ./target/release/ip bench startup --check
```

改了依赖（`Cargo.lock`、任何 `Cargo.toml`）或 `deny.toml` 的 PR，CI 另外跑 `licenses` 工作流检查依赖的许可证。本地跑同一项检查：

```sh
cargo install cargo-deny --locked    # 只需装一次
cargo deny --locked --all-features check licenses
```

## 约定

- **性能是功能的一部分。** 新增的热路径要在 `ip bench` 里有对应基准和目标值；PR 让某项基准变差时，在描述里写明原因。
- **不阻塞异步运行时。** 数据库走异步驱动（`tokio-postgres`）；桌面版的 SQLite 是同步的，写在专用线程、读在阻塞线程池里做；搜索、图像处理这类 CPU 活放到专用线程；tokio 任务里不做同步 IO。
- **存储有两种后端。** `ip-store` 的 PostgreSQL（ToB）和 SQLite（桌面版）各写各的 SQL 和迁移文件（`migrations/`、`migrations/sqlite/`）。改表、加读写方法时两边一起改，用例加进 `tests.rs` 的 `both_backends!`，对两边各跑一遍。
- **数据只追加。** 不整文件重写状态；需要改动就追加事件或更新单行。
- **`unsafe` 默认禁止。** 确实需要时，在该模块单独放开并写明理由，由两人共同审查。
- **依赖和代码来源。** 只引入与 Apache-2.0 兼容的依赖（MIT、Apache-2.0、BSD 等）。允许的许可证清单在 `deny.toml`，由 CI 的 `licenses` 工作流检查；新依赖用了清单以外的许可证时，先确认它和 Apache-2.0 兼容，再加进清单，并在 PR 描述里写明。可以复用 openai/codex（Apache-2.0）的代码，复制时保留其版权声明并在文件头注明来源。nightly-lab 是非商用许可，只能参考设计，不得复制其代码。
- 注释和文档用中文，标识符用英文。

## 许可

提交到本目录的代码以 Apache-2.0 发布。

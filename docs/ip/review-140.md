# 敏感路径存量复核记录（[#140](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/140)）

2026-12-30，主分支基线 [ea36399](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/tree/ea363992156b4293b01334c795d4f683c3d58fe3)。范围是 #140 原列的 25 项。后续变更还要对照[当前敏感路径清单](../../rust/CONTRIBUTING.md#流程)。

## 复核状态

按当前主分支对照了 25 项的历史 PR、规格和可用测试结果。下表列出的 33 个 PR 在本次查询时没有 GitHub 正式 Review 记录。这不能判断线下是否读过代码。24 项有当前实现，F-11 的 Tauri 已删除。**25 项均未在本次记为工程师独立复核通过。**

工程师独立读过代码后，请在 [#140](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/140) 按编号写明所读提交、边界、验证结果、尚未覆盖的场景和关联修复，再更新对应勾选。F-11 可单独记录删除确认。需要保密的问题按 [SECURITY.md](../../SECURITY.md) 处理。发布时在已知限制里列出尚未独立复核的项目。

## 本次发现与处理

- [#305](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/305) 对齐根贡献指南和 PR 模板，补充已拆分的设备、事件、附件、审批、投递、通知等复核入口。
- [#306](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/306) 修复 E-10。合成的续接样例中，省略缓存写入量时，旧逻辑把新增的 100 个输入、15 个输出记成了累计的 1300 和 315。验证覆盖缺项、显式为零、重复快照和失败轮。
- [#307](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/307) 修复可选的真实服务测试误报。基线未配置服务时，1 项 Playwright MCP 与 3 项外部 TCMS 测试提前返回，Cargo 仍列为通过。它们不计作本次真实环境验收。
- [#309](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/309) 修正 Windows 文件工具测试的采样计时。基线和首次组合测试都遇到了 3 秒内样本不足。保留全部计数门槛和文件断言，慢机最多采样 15 秒。修改后单独跑 `ip-tools` 三轮，每轮 20 项通过。

## 逐项核对

PR 列给出原始实现或移除记录。测试名可在仓库中直接搜索。最后一列列出测试条件和需要工程师区分的验收范围。

| 编号 | 事项 | PR | 核对边界 | 代表用例 | 证据和限制 |
| --- | --- | --- | --- | --- | --- |
| E-5 | Playwright MCP | [#71](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/71) | 岗位可见范围与工具清单 | `tools_can_be_limited_to_a_list` | 模拟 MCP。独立浏览器未启动，见 [#307](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/307) 和[浏览器验收](browser.md)。 |
| E-6 | Claude Code | [#43](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/43) | 续接、按进程增量记账 | `claude_code_turns_resume_with_only_new_messages` | Linux 假 CLI。未核对真实账号账单。 |
| E-10 | Codex 续接 | [#42](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/42) | 累计用量、失败轮、缺项与显式零值 | `codex_turns_resume_with_only_new_messages` | 原用例通过后仍能复现缺项时重复记账，修复见 [#306](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/306)。未回填历史数据。 |
| E-12 | Slack 代理 | [#46](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/46) | Socket Mode 连接、代理选择与重连 | `socket_mode_connects_through_http_proxy` | 假 Slack 和本地代理。真实环境见 [#135](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/135)。 |
| E-13 | Slack 报告 | [#63](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/63) | 报告选择、版本更新、上传失败与降级 | `slack_report_versions_and_failure` | 模拟服务。未向真实频道发送文件。 |
| E-15 | 命令资源上限 | [#45](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/45)、[#70](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/70) | Linux 沙箱的进程、内存与文件上限 | `bwrap_limits_processes_per_command` | Linux CI 还跑了 `bwrap_limits_memory_per_process`、`bwrap_limits_file_size_and_tmp`。未验证生产容器的实际配额。 |
| F-6 | 断线补发 | [#18](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/18) | 事件排序、续传与历史缺口 | `resumes_events_after_reconnect` | 测试主机。真实双云节点的验收另见 [#297](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/297)。 |
| F-7 | 设备配对 | [#19](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/19) | 配对码过期、一次使用、设备撤销 | `devices_pair_sign_with_their_name_and_can_be_revoked` | 服务端测试和 Flutter 假主机。未配对生产设备。 |
| F-8 | 设备权限 | [#20](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/20) | 新设备默认权限、日常和管理请求 | `daily_devices_only_get_daily_requests` | 另有 `new_devices_are_daily_until_promoted`。未用生产账号。 |
| F-9 | 通知规则 | [#21](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/21) | 设备偏好、静音、预览和撤销 | `alerts_follow_each_connections_settings` | 另有 `previews_never_show_secrets`。不含手机系统投递。 |
| F-10 | Web Push | [#22](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/22) | 订阅、前后台状态、投递与失效 | `web_push_reaches_subscribed_devices` | 假推送服务。未向真实浏览器发通知。 |
| F-11 | Tauri 存储 | [#23](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/23)、[#168](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/168) | 历史客户端和来源规则已移除 | 已移除 | 当前树没有 `apps/desktop/`。见 [D-34](m2-spec.md) 和 [Q-10](apps-plan.md)。建议由工程师确认历史处置，Flutter 单列。 |
| F-13 | Flutter 配对与存储 | [#24](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/24)、[#35](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/35) | 连接、配对、分开存放主机列表和令牌、忘记设备 | `pairing_test.dart` | 另有 `client_test.dart`。假主机和测试存储，未验真实系统钥匙串。 |
| F-21 | 手机锁屏推送 | [#40](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/40)、[#41](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/41)、[#47](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/47)、[#50](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/50) | 中转转发、登记、令牌更新与通知 | `lock_push_test.dart` | 另有 `apns_push_is_forwarded_as_is`、`fcm_push_is_forwarded_as_a_data_message`。Android 实机记录见 [#162](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/162)，iPhone TestFlight 仍见 [#137](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/137)。 |
| F-23 ①⑤⑨ | 对话、协调岗位、轨道 | [#75](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/75) | 对话归属与共享轨道持久化 | `orbit_pins_are_shared_validated_and_kept` | 另有 `threads_remember_the_last_agent_who_replied`。未验多台实体设备同时操作。 |
| F-23 ③ | 在线组织编辑 | [#77](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/77) | 组织变更、恢复和渠道联动 | `org_can_be_changed_online_and_survives_restart` | 临时库。未改生产组织。 |
| F-23 ⑦ | 改删岗位 | [#79](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/79) | 编辑、删除与已有关联 | `roles_can_be_updated_and_deleted_online` | 另有 `org_editor_test.dart`。未改真实岗位。 |
| F-23 ⑧ | 定时任务配置 | [#81](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/81) | 新建、启停、修改和删除 | `schedules_can_be_changed_online` | 在临时库测试，未观察长周期值守。 |
| F-23 ④ | 重要度与排队 | [#86](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/86) | 协调员优先、按重要度和先后顺序排队 | `full_gate_admits_coordinator_then_by_importance_then_fifo` | 另有 `agent_importance_is_shared_validated_and_kept`。共享资源反馈见 [#139](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/139)。 |
| F-23 ⑫⑯ | 定时运行记录 | [#87](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/87) | 运行时长、当日记录与状态刷新 | `views_fill_durations_and_today_runs` | 另有 `turn_ends_push_spend_reports_and_schedules`。未验生产时区切换。 |
| F-23 ⑬ | 叫停员工 | [#89](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/89) | 终止当前工作、队列与进程组 | `stopping_an_engine_turn_kills_the_whole_process_group` | Linux 假引擎，另有 `run_controls_test.dart`。没有叫停真实任务。 |
| F-23 ⑪ | 执行小兵与暂停 | [#91](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/91)、[#95](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/95)、[#100](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/100) | 归属、对话分类、暂停与恢复 | `pause_and_stop_cascade_to_sub_agents` | 另有 `thread_list_marks_kinds_and_hides_sub_agent_threads`。未做生产并发演练。 |
| F-23 ⑥ | 附件上传 | [#92](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/92) | 上传、按消息引用、工作目录副本 | `attachments_upload_read_and_ride_along_with_messages` | 另有 `attachments_test.dart`。旧 macOS 应用权限与当前签名包分开核对，见 [#255](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/255)。 |
| F-23 ⑭ | 按员工计费和模型槽 | [#98](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/98) | 用量归属、重启读回与端点展示 | `model_slots_and_agent_capabilities_leak_no_secrets` | 另有 `spend_is_tallied_per_agent_and_survives_restart`。未验证模型供应商账单。 |
| F-23 删除附件 | 附件删除 | [#109](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/109) | 管理权限、事件广播与删除后的引用 | `admins_delete_attachments_and_everyone_hears_about_it` | 另有 `deleted_attachments_leave_the_workspace_and_the_prompt`。只操作临时数据。 |

## 运行范围

- Windows 使用独立临时 PostgreSQL 和 SQLite，测试数据与业务库分开。以基线运行 `cargo test --locked --no-fail-fast`，另设 `IP_TEST_BACKEND=sqlite` 跑 `ip-runtime`、`ip-server`、`ip-cli`，SQLite 这组 Cargo 报告 484 项通过，包含上述三项 TCMS 提前返回。
- Windows 全工作区第一次运行时，`survives_directory_swaps` 因目录切换次数不足未通过。保持代码和断言不变，单独以 `--test-threads=1` 复跑 `ip-tools`，20 项全部通过。首次结果保留，不据此判断高负载下的稳定性。
- [Linux CI](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52777743586/job/163358469054) 用与基线相同的 Rust 源码跑了 Unix 引擎、Linux 沙箱与双后端测试。外部引擎用模拟进程，Slack、APNs、FCM 用测试服务。
- Windows 上用 Flutter 3.47.9 分别跑默认身份和 `--dart-define-from-file=product/personal.env` 的全套测试，ToB 347 项通过、2 项按产品跳过，Partner 348 项通过、1 项按产品跳过。
- 没有连接生产主机、调用付费模型或向真实设备和渠道发消息。表里的历史实测只说明对应版本和环境。

## 合并前的组合回归

在基线之上临时合并 #305（`dee301c`）、#306（`84298ae`）、#307（`805de01`）、#308 的初版记录（`408445c`）和 #309（`e785238`），未更新主分支。Windows 使用 Rust stable、单测试线程、独立的 PostgreSQL 17 和临时 SQLite 数据。两组测试均完成，测试库已停。

| 测试 | 通过 | 失败 | 忽略 |
| --- | ---: | ---: | ---: |
| 默认后端全工作区，含 PostgreSQL 和存储层的双后端用例 | 772 | 0 | 5 |
| SQLite 的 `ip-runtime`、`ip-server`、`ip-cli`、`ip-engines` | 509 | 0 | 3 |

两组都忽略了 3 项外部 TCMS 测试。第一组另有 1 项真实浏览器测试和 1 项连接器文档示例。Codex 缺项和多次快照用例在两组均通过，Windows 文件工具的切换用例在第一组通过。

//! Codex 自己的命令先问人（`docs/ip/m2-spec.md` D-67，backlog E-20）：岗位在 `action_approvals` 里写了
//! `codex.shell(<命令前缀>*)` 时，这个岗位的 Codex 不用 `codex exec`，改用 `codex app-server`（逐行 JSON-RPC），
//! 这样 Codex 来要批准时有人能答。
//!
//! 做法（2026-12-13 用 codex-cli 0.177.4 加假模型接口核对过）：
//!
//! - 规则写成 Codex 自己的命令规则（`$CODEX_HOME/rules/ip-action-approvals.rules`，
//!   `prefix_rule(pattern=[…], decision="prompt")`），对上的命令 Codex 会发 `item/commandExecution/requestApproval`；
//! - 审批策略用 `granular`：只问规则要问的（`rules=true`），沙箱要放宽的一律不问、直接拒绝（`sandbox_approval=false`，
//!   和 `codex exec` 下的 `approval_policy="never"` 一样），所以批准了的命令照样在 Codex 的沙箱里跑；
//! - 收到审批请求就经 [`ActionGate`] 发卡片等人，批准回 `accept`，拒绝、超时回 `decline`（这条命令不执行，这一轮接着做）。
//!
//! stdio 的 app-server 不认 `CODEX_API_KEY`，用 API key 时改成一个自定义的模型提供方（`ip_openai`），
//! 从同一个环境变量读 key，不调登录接口、不把 key 写进文件。会话记录里的提供方因此和 `codex exec` 的不同，
//! 引擎会话种类也分开（`codex:approvals`），旧会话不续接。
//!
//! 订阅模式下只往审批岗位独立的 `CODEX_HOME` 写规则，共享的订阅目录不变。

use std::path::Path;
use std::time::{Duration, Instant};

use ip_core::Body;
use ip_runtime::action_approval::glob;
use ip_runtime::engine::{BoxFuture, TurnContext, TurnReport};
use serde_json::{Value, json};
use tokio::process::Command;

use crate::acp::{self, Client, Conn, RpcError};
use crate::codex::tokens;
use crate::process::{GroupGuard, UsageSnapshot, clip, tail};

const NAME: &str = "Codex";

/// 规则文件名，在 `$CODEX_HOME/rules/` 下，每轮开始时按配置重写。
pub(crate) const RULES_FILE: &str = "ip-action-approvals.rules";

/// 用 API key 时自定义的模型提供方 id。
pub(crate) const API_PROVIDER: &str = "ip_openai";

/// 卡片和规则里 Codex 命令的工具名，和记进对话的一样。
pub const SHELL_TOOL: &str = "codex.shell";
/// Codex 改文件记进对话的工具名。改文件不能先问人（工作目录里的改动 Codex 不来要批准）。
pub const EDIT_TOOL: &str = "codex.edit";

/// 从一个岗位的 `action_approvals` 规则里挑出管 Codex 命令的，换成命令前缀（按空白分开的词）。
///
/// 只认 `codex.shell(<词> <词>…)`，末尾可以带 `*`：`codex.shell(git push*)` 是“以 git push 开头的命令”。
/// Codex 的规则只能按词前缀比，所以中间带 `*`、不带括号（所有命令）、`codex.edit` 都回错，启动时拒绝。
/// 别的规则（`mcp__*`、组织工具）经 `/mcp` 管，这里不看。
pub fn shell_prefixes(rules: &[String]) -> Result<Vec<Vec<String>>, String> {
    let mut out = vec![];
    for rule in rules {
        let rule = rule.trim();
        let (tool, arg) = match rule.find('(') {
            Some(i) => (rule[..i].trim(), rule[i + 1..].strip_suffix(')')),
            None => (rule, None),
        };
        if glob(tool, EDIT_TOOL) {
            return Err(format!(
                "`{rule}`：Codex 改工作目录里的文件时不来要批准，没法先问人。要管就换成只读（sandbox: read-only）"
            ));
        }
        if !glob(tool, SHELL_TOOL) {
            continue;
        }
        let Some(arg) = arg else {
            return Err(format!(
                "`{rule}`：Codex 只能按命令前缀问人，写成 codex.shell(git push*) 这样，不能所有命令都问"
            ));
        };
        let prefix = arg.trim().trim_end_matches('*').trim_end();
        if prefix.contains('*') {
            return Err(format!("`{rule}`：Codex 只能按命令前缀问人，`*` 只能写在最后"));
        }
        let words: Vec<String> = prefix.split_whitespace().map(String::from).collect();
        if words.is_empty() {
            return Err(format!("`{rule}`：括号里要写命令开头的词"));
        }
        out.push(words);
    }
    Ok(out)
}

/// 规则文件的内容：每个前缀一条 `prefix_rule(..., decision = "prompt")`。
pub(crate) fn rules_file(prefixes: &[Vec<String>]) -> String {
    let mut s = String::from("# intelligent-position 按 ip.yaml 的 action_approvals 生成，每轮重写，不要手改。\n");
    for words in prefixes {
        let pattern: Vec<String> = words.iter().map(|w| Value::String(w.clone()).to_string()).collect();
        s.push_str(&format!(
            "prefix_rule(pattern = [{}], decision = \"prompt\")\n",
            pattern.join(", ")
        ));
    }
    s
}

/// 写或删规则文件。
pub(crate) fn write_rules(codex_home: &Path, prefixes: &[Vec<String>]) -> Result<(), String> {
    let dir = codex_home.join("rules");
    let path = dir.join(RULES_FILE);
    if prefixes.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("删除 {} 失败：{e}", path.display())),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建 {} 失败：{e}", dir.display()))?;
    // 同一岗位的员工可以并发启动。先写完再原子替换，不能让另一个进程读到半条规则。
    use std::io::Write as _;
    let write = || -> std::io::Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        tmp.write_all(rules_file(prefixes).as_bytes())?;
        tmp.persist(&path)?;
        Ok(())
    };
    write().map_err(|e| format!("写 {} 失败：{e}", path.display()))
}

/// `codex app-server` 的审批策略：只问规则要问的。
pub(crate) const APPROVAL_POLICY: &str = "approval_policy={granular={rules=true,sandbox_approval=false,mcp_elicitations=false,request_permissions=false,skill_approval=false}}";

/// 用 API key 时的模型提供方（`-c` 的两项）。
pub(crate) fn api_provider_args() -> [String; 4] {
    [
        "-c".into(),
        format!("model_provider=\"{API_PROVIDER}\""),
        "-c".into(),
        format!(
            r#"model_providers.{API_PROVIDER}={{name="OpenAI",base_url="https://api.openai.com/v1",wire_api="responses",env_key="CODEX_API_KEY"}}"#
        ),
    ]
}

/// 跑一轮：起 `codex app-server`，开或续一个 thread，交任务，处理通知和审批请求，等到 `turn/completed`。
/// 和 `codex exec` 一样，按会话基线拆出这一轮的用量。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn drive(
    mut cmd: Command,
    ctx: &TurnContext<'_>,
    workspace: &Path,
    sandbox: &str,
    model: Option<&str>,
    prompt: String,
    started: Instant,
    timeout: Duration,
) -> TurnReport {
    let mut report = TurnReport::default();
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            report.error = Some(format!(
                "启动 {} 失败：{e}",
                cmd.as_std().get_program().to_string_lossy()
            ));
            return report;
        }
    };
    // app-server 一轮结束后不会自己退出，这里丢掉时整组终止。
    let _group = GroupGuard(child.id().and_then(|p| i32::try_from(p).ok()));
    let stderr = child.stderr.take().map(|s| tokio::spawn(tail(s)));
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        report.error = Some("拿不到 codex app-server 的标准输入输出".into());
        return report;
    };
    let mut conn = Conn::new(stdin, stdout);
    let mut turn = AppTurn::new(ctx);
    let outcome = tokio::time::timeout(
        timeout.saturating_sub(started.elapsed()),
        converse(&mut conn, &mut turn, ctx, workspace, sandbox, model, prompt),
    )
    .await;
    report.steps = turn.steps;
    report.session_id = turn.session.clone();
    turn.usage.record(ctx, &mut report);
    let last = turn
        .warning
        .as_ref()
        .map(|w| format!("；最后一条错误：{w}"))
        .unwrap_or_default();
    report.error = match outcome {
        Err(_) => Some(format!("{NAME} 超过 {} 秒没有完成，已终止", timeout.as_secs())),
        Ok(Err(e)) => {
            drop(conn);
            let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
            let tail = match stderr {
                Some(task) => tokio::time::timeout(Duration::from_secs(2), task)
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or_default(),
                None => String::new(),
            };
            let hint = tail
                .lines()
                .rev()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .filter(|l| !e.contains(l))
                .map(|l| format!("（{l}）"))
                .unwrap_or_default();
            Some(format!("{NAME} 报错：{e}{hint}{last}"))
        }
        Ok(Ok(())) => turn.failure.take().map(|e| format!("{NAME} 报错：{e}")),
    };
    report
}

async fn converse(
    conn: &mut Conn,
    turn: &mut AppTurn<'_>,
    ctx: &TurnContext<'_>,
    workspace: &Path,
    sandbox: &str,
    model: Option<&str>,
    prompt: String,
) -> Result<(), String> {
    let info = json!({
        "clientInfo": {
            "name": "intelligent_position",
            "title": "intelligent-position",
            "version": env!("CARGO_PKG_VERSION"),
        }
    });
    conn.call("initialize", info, turn)
        .await
        .map_err(|e| format!("初始化失败：{e}"))?;
    conn.notify("initialized", json!({}))
        .await
        .map_err(|e| format!("初始化失败：{e}"))?;
    // 订阅会话可能默认交给 auto_review。命中规则时必须由 I.P. 的审批卡片决定，
    // 新开和续接都显式指定，并在发出提示词前确认最终生效的策略。
    let mut params = json!({
        "cwd": workspace.display().to_string(),
        "sandbox": sandbox,
        "approvalsReviewer": "user",
    });
    if let Some(m) = model {
        params["model"] = json!(m);
    }
    let (method, what) = match ctx.session {
        Some(id) => {
            params["threadId"] = json!(id);
            params["excludeTurns"] = json!(true);
            ("thread/resume", "续接会话")
        }
        None => ("thread/start", "开会话"),
    };
    let started = conn
        .call(method, params, turn)
        .await
        .map_err(|e| format!("{what}失败：{e}"))?;
    require_manual_approval(&started)?;
    let thread = started
        .pointer("/thread/id")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{method} 没有回 thread.id"))?
        .to_string();
    turn.session = Some(thread.clone());
    conn.call(
        "turn/start",
        json!({"threadId": thread, "input": [{"type": "text", "text": prompt}]}),
        turn,
    )
    .await
    .map_err(|e| format!("交任务失败：{e}"))?;
    conn.serve("这一轮", turn).await.map_err(|e| e.to_string())
}

fn require_manual_approval(thread: &Value) -> Result<(), String> {
    if thread.get("approvalsReviewer").and_then(Value::as_str) != Some("user")
        || thread
            .pointer("/approvalPolicy/granular/rules")
            .and_then(Value::as_bool)
            != Some(true)
    {
        return Err("Codex 未确认由用户审批命令规则，未发送任务。请检查 CLI 版本与审批策略".into());
    }
    Ok(())
}

/// 一轮里的状态：把通知写进对话，答审批请求。
struct AppTurn<'a> {
    ctx: &'a TurnContext<'a>,
    session: Option<String>,
    /// Codex 报的会话累计用量（`thread/tokenUsage/updated` 的 `total`）。
    usage: UsageSnapshot,
    steps: u32,
    done: bool,
    failure: Option<String>,
    warning: Option<String>,
}

impl<'a> AppTurn<'a> {
    fn new(ctx: &'a TurnContext<'a>) -> Self {
        Self {
            ctx,
            session: None,
            usage: UsageSnapshot::default(),
            steps: 0,
            done: false,
            failure: None,
            warning: None,
        }
    }

    async fn append(&mut self, body: Body) {
        if !matches!(body, Body::ToolResult { .. }) {
            self.steps += 1;
        }
        if let Err(e) = self.ctx.sink.append(body).await {
            tracing::warn!(engine = NAME, error = %e, "写回引擎的输出失败");
        }
    }

    /// Codex 来要批准一条命令：发卡片等人。没有 [`ActionGate`]（不该出现）时拒绝。
    async fn approve_command(&mut self, params: &Value) -> Value {
        let command = shown_command(params);
        let args = json!({ "command": command });
        let decision = match self.ctx.actions {
            Some(gate) => match gate.ask(SHELL_TOOL, &args).await {
                Ok(_) => "accept",
                Err(reason) => {
                    self.warning = Some(reason);
                    "decline"
                }
            },
            None => {
                self.warning = Some(format!(
                    "Codex 要批准 `{command}`，但这个岗位没有配先问人的规则，拒绝了"
                ));
                "decline"
            }
        };
        json!({ "decision": decision })
    }
}

impl Client for AppTurn<'_> {
    fn on_request<'b>(&'b mut self, method: &'b str, params: &'b Value) -> BoxFuture<'b, Result<Value, RpcError>> {
        Box::pin(async move {
            match method {
                "item/commandExecution/requestApproval" => Ok(self.approve_command(params).await),
                // 按上面的审批策略不会来；来了一律拒绝，不替人放宽。
                "item/fileChange/requestApproval" | "applyPatchApproval" | "execCommandApproval" => {
                    Ok(json!({"decision": "decline"}))
                }
                "mcpServer/elicitation/request" => Ok(json!({"action": "decline", "content": null})),
                other => Err(RpcError::Remote {
                    code: acp::METHOD_NOT_FOUND,
                    message: format!("intelligent-position 不提供 {other}"),
                }),
            }
        })
    }

    fn on_notification<'b>(&'b mut self, method: &'b str, params: &'b Value) -> BoxFuture<'b, ()> {
        Box::pin(async move {
            match method {
                "item/completed" => {
                    if let Some(item) = params.get("item") {
                        for body in item_bodies(item) {
                            self.append(body).await;
                        }
                    }
                }
                "thread/tokenUsage/updated" => {
                    if let Some(total) = params.pointer("/tokenUsage/total") {
                        self.usage.update(usage_snapshot(total));
                    }
                }
                "turn/completed" => {
                    self.done = true;
                    let turn = params.get("turn").cloned().unwrap_or(Value::Null);
                    match turn.get("status").and_then(Value::as_str) {
                        Some("completed") => {}
                        Some("interrupted") => self.failure = Some("这一轮被中断了".into()),
                        other => {
                            let message = turn
                                .pointer("/error/message")
                                .and_then(Value::as_str)
                                .map(String::from)
                                .unwrap_or_else(|| format!("这一轮失败（status：{}）", other.unwrap_or("没给")));
                            self.failure = Some(message);
                        }
                    }
                }
                "error" => {
                    if let Some(m) = params.pointer("/error/message").and_then(Value::as_str) {
                        tracing::warn!(engine = NAME, error = m, "引擎报了一条错误");
                        self.warning = Some(m.to_string());
                    }
                }
                _ => {}
            }
        })
    }

    fn done(&self) -> bool {
        self.done
    }
}

fn usage_snapshot(total: &Value) -> UsageSnapshot {
    UsageSnapshot {
        prompt_tokens: tokens(total, "inputTokens"),
        cached_tokens: tokens(total, "cachedInputTokens"),
        cache_write_tokens: tokens(total, "cacheWriteInputTokens"),
        completion_tokens: tokens(total, "outputTokens"),
    }
}

fn str_of<'v>(v: &'v Value, key: &str) -> &'v str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// 给人看的命令：Codex 拆出的只有一条时用它（`git push origin main`），不然用完整的（`/bin/bash -lc '…'`）。
fn shown_command(v: &Value) -> String {
    if let Some([one]) = v.get("commandActions").and_then(Value::as_array).map(Vec::as_slice)
        && let Some(c) = one.get("command").and_then(Value::as_str)
    {
        return c.to_string();
    }
    str_of(v, "command").to_string()
}

/// 一个完成的条目写成对话里的消息（和 `codex exec` 的写法一样：`codex.shell`、`codex.edit`、`mcp__<服务>__<工具>`）。
fn item_bodies(item: &Value) -> Vec<Body> {
    let id = str_of(item, "id").to_string();
    let call = |name: &str, input: Value| Body::ToolCall {
        call_id: id.clone(),
        name: name.to_string(),
        input,
    };
    let result = |ok: bool, output: String| Body::ToolResult {
        call_id: id.clone(),
        ok,
        output,
    };
    let status = str_of(item, "status");
    match str_of(item, "type") {
        "agentMessage" => {
            let text = str_of(item, "text");
            if text.trim().is_empty() {
                vec![]
            } else {
                vec![Body::text(text.to_string())]
            }
        }
        "commandExecution" => {
            let exit = item.get("exitCode").and_then(Value::as_i64);
            let output = if status == "declined" {
                "没有执行：要人批准，人拒绝了或没人选".to_string()
            } else {
                let mut out = clip(str_of(item, "aggregatedOutput"));
                if let Some(code) = exit.filter(|c| *c != 0) {
                    out.push_str(&format!("\n（退出码 {code}）"));
                }
                out
            };
            let ok = status == "completed" && exit.is_none_or(|c| c == 0);
            vec![
                call(SHELL_TOOL, json!({ "command": shown_command(item) })),
                result(ok, output),
            ]
        }
        "fileChange" => {
            let changes = item.get("changes").cloned().unwrap_or_else(|| json!([]));
            let list: Vec<String> = changes
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|c| {
                            let kind = c
                                .pointer("/kind/type")
                                .and_then(Value::as_str)
                                .unwrap_or_else(|| str_of(c, "kind"));
                            format!("{kind} {}", str_of(c, "path"))
                        })
                        .collect()
                })
                .unwrap_or_default();
            // 写进对话的只有路径和种类，补丁本身在 Codex 的会话记录里。
            let input: Vec<Value> = changes
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|c| json!({"path": str_of(c, "path"), "kind": c.pointer("/kind/type").cloned().unwrap_or(Value::Null)}))
                        .collect()
                })
                .unwrap_or_default();
            vec![
                call(EDIT_TOOL, json!({ "changes": input })),
                result(status == "completed", list.join("\n")),
            ]
        }
        "mcpToolCall" => {
            let name = format!("mcp__{}__{}", str_of(item, "server"), str_of(item, "tool"));
            let input = item.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let error = item.get("error").filter(|e| !e.is_null()).map(|e| {
                e.get("message")
                    .and_then(Value::as_str)
                    .map_or_else(|| e.to_string(), String::from)
            });
            let ok = error.is_none() && status != "failed";
            let output = error.unwrap_or_else(|| crate::codex::mcp_text(item.get("result").filter(|r| !r.is_null())));
            vec![call(&name, input), result(ok, clip(&output))]
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_partial_totals_keep_the_last_reported_counters() {
        use ip_models::Usage;
        let base = Usage {
            prompt_tokens: 100,
            cached_tokens: 35,
            cache_write_tokens: 45,
            completion_tokens: 10,
        };
        let mut snapshot = usage_snapshot(&json!({"inputTokens": 150, "cachedInputTokens": 40, "outputTokens": 11}));
        snapshot.update(usage_snapshot(&json!({"inputTokens": 150, "outputTokens": 20})));
        let (turn, total) = snapshot.split(base);
        assert_eq!(
            turn,
            Usage {
                prompt_tokens: 50,
                cached_tokens: 5,
                cache_write_tokens: 0,
                completion_tokens: 10
            }
        );
        assert_eq!(
            total,
            Usage {
                prompt_tokens: 150,
                cached_tokens: 40,
                cache_write_tokens: 45,
                completion_tokens: 20
            }
        );
        // 明确上报的 0 仍可触发按轮记账。
        snapshot.update(usage_snapshot(&json!({"cacheWriteInputTokens": 0})));
        assert_eq!(snapshot.split(base).0.prompt_tokens, 150);
        assert_eq!(UsageSnapshot::default().split(base), (Usage::default(), base));
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn only_accepts_confirmed_user_review_of_rules() {
        let mut reply = json!({"approvalsReviewer": "user", "approvalPolicy": {"granular": {"rules": true}}});
        assert!(require_manual_approval(&reply).is_ok());
        for reviewer in [json!("auto_review"), json!("guardian_subagent"), Value::Null] {
            reply["approvalsReviewer"] = reviewer;
            assert!(require_manual_approval(&reply).is_err());
        }
        reply["approvalsReviewer"] = json!("user");
        for policy in [json!({"granular": {"rules": false}}), json!("never"), Value::Null] {
            reply["approvalPolicy"] = policy;
            assert!(require_manual_approval(&reply).is_err());
        }
        assert!(require_manual_approval(&json!({})).is_err());
    }

    #[test]
    fn prefixes_from_rules() {
        assert_eq!(
            shell_prefixes(&s(&[
                "codex.shell(git push*)",
                "mcp__pay__*",
                "shell(rm *)",
                "codex.shell( rm  -rf )"
            ]))
            .unwrap(),
            vec![s(&["git", "push"]), s(&["rm", "-rf"])]
        );
        assert!(shell_prefixes(&s(&["codex.shell"])).unwrap_err().contains("命令前缀"));
        assert!(
            shell_prefixes(&s(&["codex.*"])).unwrap_err().contains("改工作目录"),
            "codex.* 也管到改文件"
        );
        assert!(shell_prefixes(&s(&["codex.edit(deploy/*)"])).is_err());
        assert!(
            shell_prefixes(&s(&["codex.shell(*push*)"]))
                .unwrap_err()
                .contains("最后")
        );
        assert!(shell_prefixes(&s(&["codex.shell(*)"])).is_err());
        assert!(shell_prefixes(&s(&["create_task", "Bash(rm *)"])).unwrap().is_empty());
    }

    #[test]
    fn rules_file_quotes_words() {
        let text = rules_file(&[s(&["git", "push"]), s(&["echo", "a\"b"])]);
        assert!(
            text.contains(r#"prefix_rule(pattern = ["git", "push"], decision = "prompt")"#),
            "{text}"
        );
        assert!(text.contains(r#"["echo", "a\"b"]"#), "{text}");
    }

    #[test]
    fn items_become_messages() {
        // codex-cli 0.177.4 的真实条目（2026-12-13，假模型接口）。
        let shell = item_bodies(&json!({
            "type": "commandExecution", "id": "call_1", "command": "/bin/bash -lc 'git push origin main'",
            "status": "declined", "commandActions": [{"type": "unknown", "command": "git push origin main"}],
            "aggregatedOutput": null, "exitCode": null
        }));
        assert_eq!(
            shell[0],
            Body::ToolCall {
                call_id: "call_1".into(),
                name: "codex.shell".into(),
                input: json!({"command": "git push origin main"})
            }
        );
        assert!(matches!(&shell[1], Body::ToolResult { ok: false, output, .. } if output.contains("拒绝")));
        let failed = item_bodies(&json!({
            "type": "commandExecution", "id": "c2", "command": "sh t.sh", "status": "failed",
            "aggregatedOutput": "FAIL", "exitCode": 1
        }));
        assert!(
            matches!(&failed[1], Body::ToolResult { ok: false, output, .. } if output.contains("FAIL") && output.contains("退出码 1"))
        );
        let edit = item_bodies(&json!({
            "type": "fileChange", "id": "c3", "status": "completed",
            "changes": [{"path": "a.rs", "kind": {"type": "update", "move_path": null}, "diff": "@@"}]
        }));
        assert!(matches!(&edit[1], Body::ToolResult { ok: true, output, .. } if output == "update a.rs"));
        let mcp = item_bodies(&json!({
            "type": "mcpToolCall", "id": "c4", "server": "ip", "tool": "update_task", "status": "completed",
            "arguments": {"task_id": "t1"}, "result": {"content": [{"type": "text", "text": "已更新"}]}, "error": null
        }));
        assert!(matches!(&mcp[0], Body::ToolCall { name, .. } if name == "mcp__ip__update_task"));
        assert!(matches!(&mcp[1], Body::ToolResult { ok: true, output, .. } if output == "已更新"));
        assert_eq!(
            item_bodies(&json!({"type": "agentMessage", "id": "m", "text": "做完了"})),
            [Body::text("做完了")]
        );
        assert!(item_bodies(&json!({"type": "userMessage", "id": "u"})).is_empty());
    }
}

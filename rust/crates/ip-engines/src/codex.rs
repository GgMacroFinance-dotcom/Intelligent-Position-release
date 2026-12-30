//! Codex 引擎（`docs/ip/m2-spec.md` D-21、D-22、D-24）。
//!
//! 用部署主人的 ChatGPT 订阅时（`auth: subscription`，D-64），`CODEX_HOME` 指向订阅目录，不给 API key。
//! 岗位要 Codex 的某些命令先问人时（D-67，backlog E-20）改走 `codex app-server`，见 [`crate::codex_app`]。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ip_core::Body;
use ip_models::Price;
use ip_runtime::engine::{BoxFuture, Engine, McpGrant, TurnContext, TurnReport};
use ip_tools::EngineJail;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::codex_app;
use crate::process::{self, Action, UsageSnapshot, clip};
use crate::subscription::{self as sub, Auth, AuthMode, CliKind};

const KIND: process::Kind = process::Kind {
    name: "Codex",
    end_event: "turn.completed",
    parse: parse_line,
};

/// MCP 服务端在 Codex 配置里的名字；组织工具在 Codex 里叫 `mcp__ip__<工具>`。
const MCP_NAME: &str = "ip";

/// Codex 能动工作目录的程度，对应 `codex --sandbox`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CodexSandbox {
    ReadOnly,
    #[default]
    WorkspaceWrite,
}

impl CodexSandbox {
    fn flag(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::WorkspaceWrite => "workspace-write",
        }
    }
}

/// `engines.<岗位>`，`kind: codex`。
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodexConfig {
    /// 可执行文件，默认 `codex`（在 PATH 里找）。
    #[serde(default = "default_command")]
    pub command: String,
    /// 传给 `codex -m` 的模型名；省略时用 Codex 的默认模型。
    #[serde(default)]
    pub model: Option<String>,
    /// 用 API key（默认）还是部署主人的订阅（D-64）。
    #[serde(default)]
    pub auth: AuthMode,
    /// 存放 API key 的环境变量名，值以 `CODEX_API_KEY` 交给 Codex。用订阅时不能写。
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default)]
    pub sandbox: CodexSandbox,
    /// Codex 里执行的命令能否联网。
    #[serde(default)]
    pub network: bool,
    /// 一轮最长多久，到时整组终止进程。
    #[serde(default = "default_timeout")]
    pub turn_timeout_secs: u64,
    /// 这个岗位同时最多跑几个 Codex 进程。省略时用 API key 是 4，用订阅是 1；用订阅时最多 2。
    #[serde(default)]
    pub max_concurrency: Option<usize>,
    /// 美元 / 百万 token，用来记账和执行岗位的 `budget_per_day_usd`。
    #[serde(default)]
    pub price: Option<Price>,
}

fn default_command() -> String {
    "codex".into()
}

fn default_timeout() -> u64 {
    1800
}

impl CodexConfig {
    /// 同时最多几个进程。
    pub fn concurrency(&self) -> usize {
        sub::concurrency(self.auth, self.max_concurrency)
    }

    /// 登录方式和其他字段搭不搭。用 API key 时 `api_key_env` 可以不写（D-21）。
    pub fn validate(&self) -> Result<(), String> {
        sub::validate(self.auth, self.api_key_env.as_deref(), self.max_concurrency, false)
    }
}

pub struct CodexEngine {
    config: CodexConfig,
    auth: Auth,
    /// 每个员工的 `CODEX_HOME` 放在 `<home_root>/<员工 id>/codex`，不在工作目录里。
    home_root: PathBuf,
    /// 引擎进程的外层沙箱（D-73）。
    jail: EngineJail,
    slots: Semaphore,
    /// 要先问人的命令前缀（D-67，backlog E-20）。不空时走 `codex app-server`。
    prompts: Vec<Vec<String>>,
}

impl CodexEngine {
    /// `auth` 由调用方在启动时按配置准备：API key 从 `api_key_env` 读，订阅给出目录和主人。
    pub fn new(config: CodexConfig, auth: Auth, home_root: impl Into<PathBuf>) -> Arc<Self> {
        Self::jailed(config, auth, home_root, EngineJail::None)
    }

    /// 同 [`Self::new`]，引擎进程包在 `jail` 里（D-73）。
    pub fn jailed(config: CodexConfig, auth: Auth, home_root: impl Into<PathBuf>, jail: EngineJail) -> Arc<Self> {
        let slots = Semaphore::new(config.concurrency());
        Arc::new(Self {
            config,
            auth,
            home_root: home_root.into(),
            jail,
            slots,
            prompts: vec![],
        })
    }

    /// 同 [`Self::jailed`]，`rules` 是这个岗位在 `action_approvals` 里的规则（D-67）：里面有 `codex.shell(…)` 时
    /// 这些命令先问人，改走 `codex app-server`。不能表达的规则回错（见 [`codex_app::shell_prefixes`]）。
    pub fn asking(
        config: CodexConfig,
        auth: Auth,
        home_root: impl Into<PathBuf>,
        jail: EngineJail,
        rules: &[String],
    ) -> Result<Arc<Self>, String> {
        let prompts = check_rules(config.auth, rules)?;
        let slots = Semaphore::new(config.concurrency());
        Ok(Arc::new(Self {
            config,
            auth,
            home_root: home_root.into(),
            jail,
            slots,
            prompts,
        }))
    }

    /// `codex app-server` 的参数（先问人时用）。模型、工作目录、沙箱在 `thread/start` 里给。
    fn app_args(&self, mcp: Option<&McpGrant>) -> Vec<String> {
        let mut a: Vec<String> = vec!["app-server".into(), "-c".into(), codex_app::APPROVAL_POLICY.into()];
        if self.config.network {
            a.push("-c".into());
            a.push("sandbox_workspace_write.network_access=true".into());
        }
        if let Some(grant) = mcp {
            a.extend(mcp_args(grant));
        }
        if matches!(self.auth, Auth::ApiKey(Some(_))) {
            a.extend(codex_app::api_provider_args());
        }
        a
    }

    /// 一轮的命令行参数。提示词从标准输入传（最后的 `-`）。
    fn args(&self, session: Option<&str>, workspace: &Path, mcp: Option<&McpGrant>) -> Vec<String> {
        let mut a: Vec<String> = vec!["exec".into(), "--json".into(), "--skip-git-repo-check".into()];
        a.push("--cd".into());
        a.push(workspace.display().to_string());
        a.push("--sandbox".into());
        a.push(self.config.sandbox.flag().into());
        a.push("-c".into());
        a.push(r#"approval_policy="never""#.into());
        if let Some(m) = &self.config.model {
            a.push("-m".into());
            a.push(m.clone());
        }
        if self.config.network {
            a.push("-c".into());
            a.push("sandbox_workspace_write.network_access=true".into());
        }
        if let Some(grant) = mcp {
            a.extend(mcp_args(grant));
        }
        if let Some(id) = session {
            a.push("resume".into());
            a.push(id.into());
        }
        a.push("-".into());
        a
    }

    async fn run(&self, ctx: TurnContext<'_>) -> TurnReport {
        let started = Instant::now();
        let timeout = self.turn_timeout();
        let fail = |e: String| TurnReport {
            error: Some(e),
            ..TurnReport::default()
        };
        let _slot = match process::acquire(&self.slots, timeout, KIND.name).await {
            Ok(slot) => slot,
            Err(e) => return fail(e),
        };
        let Some(workspace) = ctx.workspace else {
            return fail("Codex 引擎需要工作目录：这个员工的 tools 不能设为 false".into());
        };
        let home = self.home_root.join(ctx.agent.id.as_str());
        // 订阅岗位只有配置了命令审批才单独登录。绝不向共用的登录目录写入规则。
        let approval_role = match &self.auth {
            Auth::Subscription(_) if !self.prompts.is_empty() => Some(ctx.role.id.as_str()),
            _ => None,
        };
        let codex_home = match &self.auth {
            Auth::ApiKey(_) => home.join("codex"),
            Auth::Subscription(s) => match approval_role {
                Some(role) => {
                    // 子进程切到员工工作目录后，相对路径会指向别处，必须与登录时一致。
                    let dir = match std::path::absolute(sub::codex_approval_dir(&s.dir, role)) {
                        Ok(dir) => dir,
                        Err(e) => return fail(format!("解析岗位 {role} 的 Codex 审批目录失败：{e}")),
                    };
                    if let Err(e) = sub::prepare(&dir, CliKind::Codex) {
                        return fail(format!("准备岗位 {role} 的 Codex 审批目录失败：{e}"));
                    }
                    dir
                }
                None => s.dir.clone(),
            },
        };
        for dir in [&home, &codex_home] {
            if let Err(e) = std::fs::create_dir_all(dir) {
                return fail(format!("创建 {} 失败：{e}", dir.display()));
            }
        }
        let prompt = match ctx.session {
            None => format!("{}\n\n---\n\n{}", ctx.system_prompt, ctx.input),
            Some(_) => ctx.input.to_string(),
        };

        if (matches!(self.auth, Auth::ApiKey(_)) || approval_role.is_some())
            && let Err(e) = codex_app::write_rules(&codex_home, &self.prompts)
        {
            return fail(e);
        }
        let mut cmd = process::command(&self.jail, &self.config.command, workspace, &[&home, &codex_home]);
        if self.prompts.is_empty() {
            cmd.args(self.args(ctx.session, workspace, ctx.mcp.as_ref()));
        } else {
            cmd.args(self.app_args(ctx.mcp.as_ref()));
        }
        cmd.env("HOME", &home).env("CODEX_HOME", &codex_home);
        if let Auth::ApiKey(Some(key)) = &self.auth {
            cmd.env("CODEX_API_KEY", key);
        }
        if let Some(grant) = &ctx.mcp {
            cmd.env("IP_MCP_TOKEN", &grant.token);
        }
        let mut report = if self.prompts.is_empty() {
            process::drive(&KIND, cmd, prompt, started, timeout, &ctx).await
        } else {
            codex_app::drive(
                cmd,
                &ctx,
                workspace,
                self.config.sandbox.flag(),
                self.config.model.as_deref(),
                prompt,
                started,
                timeout,
            )
            .await
        };
        // 进程在上报用量前退出时，同一会话的基线仍要保留。
        if report.session_usage.is_none() {
            UsageSnapshot::default().record(&ctx, &mut report);
        }
        report.cost_usd = self.config.price.map_or(0.0, |p| p.cost(&report.usage));
        if matches!(self.auth, Auth::Subscription(_)) {
            report.error = report
                .error
                .map(|e| sub::hint_for_role(CliKind::Codex, e, approval_role));
        }
        report
    }
}

impl Engine for CodexEngine {
    fn kind(&self) -> &str {
        "codex"
    }

    fn turn_timeout(&self) -> Duration {
        Duration::from_secs(self.config.turn_timeout_secs.max(1))
    }

    fn turn<'a>(&'a self, ctx: TurnContext<'a>) -> BoxFuture<'a, TurnReport> {
        Box::pin(self.run(ctx))
    }

    fn session_kind(&self) -> &str {
        match self.auth {
            // app-server 用自定义的模型提供方，和 `codex exec` 的会话不能互相续接。
            Auth::ApiKey(_) if !self.prompts.is_empty() => "codex:approvals",
            Auth::ApiKey(_) => "codex",
            Auth::Subscription(_) if !self.prompts.is_empty() => "codex:subscription:approvals",
            Auth::Subscription(_) => "codex:subscription",
        }
    }

    fn owners(&self) -> Option<&[String]> {
        match &self.auth {
            Auth::ApiKey(_) => None,
            Auth::Subscription(s) => Some(&s.owners),
        }
    }
}

/// 组织工具的 MCP 服务器（`-c` 的三项）。
fn mcp_args(grant: &McpGrant) -> Vec<String> {
    vec![
        "-c".into(),
        format!("mcp_servers.{MCP_NAME}.url={}", toml_string(&grant.url)),
        "-c".into(),
        format!(r#"mcp_servers.{MCP_NAME}.bearer_token_env_var="IP_MCP_TOKEN""#),
        // codex-cli 0.169.0 默认要人批准 MCP 工具调用；approval_policy 是 never 时就直接拒掉，
        // 员工没法用 update_task 交回任务。组织工具已经由本轮令牌限定范围，这里一律放行。
        "-c".into(),
        format!(r#"mcp_servers.{MCP_NAME}.default_tools_approval_mode="approve""#),
    ]
}

/// 一个用 Codex 的岗位的 `action_approvals` 规则能不能做到（D-67，backlog E-20），能的话回要先问人的命令前缀。
/// 启动时校验配置也用它。
pub fn check_rules(_auth: AuthMode, rules: &[String]) -> Result<Vec<Vec<String>>, String> {
    codex_app::shell_prefixes(rules)
}

/// TOML 字符串字面量（`-c key=value` 的值按 TOML 解析）。
fn toml_string(s: &str) -> String {
    Value::String(s.to_string()).to_string()
}

pub(crate) fn tokens(v: &Value, key: &str) -> Option<u32> {
    v.get(key)
        .and_then(Value::as_u64)
        .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// 把 `codex exec --json` 的一行变成动作（D-24）。认不出的行返回空。
fn parse_line(line: &str) -> Vec<Action> {
    let Ok(event) = serde_json::from_str::<Value>(line.trim()) else {
        if !line.trim().is_empty() {
            tracing::debug!(line, "Codex 输出了非 JSON 的一行");
        }
        return vec![];
    };
    match str_of(&event, "type") {
        "thread.started" => match event.get("thread_id").and_then(Value::as_str) {
            Some(id) => vec![Action::Session(id.to_string())],
            None => vec![],
        },
        "turn.completed" => {
            let u = event.get("usage").cloned().unwrap_or_default();
            vec![
                Action::SessionUsage(UsageSnapshot {
                    prompt_tokens: tokens(&u, "input_tokens"),
                    cached_tokens: tokens(&u, "cached_input_tokens"),
                    completion_tokens: tokens(&u, "output_tokens"),
                    // 真实的 codex-cli 0.169.0 会报这一项（2026-11-14 验收时看到）。
                    cache_write_tokens: tokens(&u, "cache_write_input_tokens"),
                }),
                Action::Completed,
            ]
        }
        "turn.failed" => {
            let message = event
                .get("error")
                .map(|e| str_of(e, "message").to_string())
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "这一轮失败".into());
            vec![Action::Failed(message)]
        }
        "error" => vec![Action::Warning(str_of(&event, "message").to_string())],
        "item.completed" => event.get("item").map(item).unwrap_or_default(),
        other => {
            tracing::debug!(event = other, "忽略 Codex 事件");
            vec![]
        }
    }
}

/// 一个完成的条目写成对话里的消息。
fn item(item: &Value) -> Vec<Action> {
    let id = str_of(item, "id").to_string();
    let call = |name: String, input: Value| {
        Action::Append(Body::ToolCall {
            call_id: id.clone(),
            name,
            input,
        })
    };
    let result = |ok: bool, output: String| {
        Action::Append(Body::ToolResult {
            call_id: id.clone(),
            ok,
            output,
        })
    };
    match str_of(item, "type") {
        "agent_message" => {
            let text = str_of(item, "text");
            if text.trim().is_empty() {
                vec![]
            } else {
                vec![Action::Append(Body::text(text.to_string()))]
            }
        }
        "command_execution" => {
            let exit = item.get("exit_code").and_then(Value::as_i64);
            let ok = exit == Some(0) && str_of(item, "status") != "failed";
            let mut output = clip(str_of(item, "aggregated_output"));
            if let Some(code) = exit.filter(|c| *c != 0) {
                output.push_str(&format!("\n（退出码 {code}）"));
            }
            vec![
                call("codex.shell".into(), json!({ "command": str_of(item, "command") })),
                result(ok, output),
            ]
        }
        "file_change" => {
            let changes = item.get("changes").cloned().unwrap_or_else(|| json!([]));
            let list: Vec<String> = changes
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|c| format!("{} {}", str_of(c, "kind"), str_of(c, "path")))
                        .collect()
                })
                .unwrap_or_default();
            let ok = str_of(item, "status") != "failed";
            vec![
                call("codex.edit".into(), json!({ "changes": changes })),
                result(ok, list.join("\n")),
            ]
        }
        "mcp_tool_call" => {
            let name = format!("mcp__{}__{}", str_of(item, "server"), str_of(item, "tool"));
            let input = item.get("arguments").cloned().unwrap_or_else(|| json!({}));
            // codex-cli 0.169.0 成功时也带 `"error": null`，空的不算出错。
            let error = item
                .get("error")
                .filter(|e| !e.is_null())
                .map(|e| match e.get("message") {
                    Some(m) => m.as_str().unwrap_or_default().to_string(),
                    None => e.to_string(),
                });
            let ok = error.is_none() && str_of(item, "status") != "failed";
            let output = match error {
                Some(e) => e,
                None => mcp_text(item.get("result")),
            };
            vec![call(name, input), result(ok, clip(&output))]
        }
        "reasoning" => vec![],
        other => {
            tracing::debug!(item = other, "忽略 Codex 条目");
            vec![]
        }
    }
}

/// MCP 调用结果里的文字内容。
pub(crate) fn mcp_text(result: Option<&Value>) -> String {
    let Some(r) = result else { return String::new() };
    let texts: Vec<&str> = r
        .get("content")
        .and_then(Value::as_array)
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    if texts.is_empty() {
        r.to_string()
    } else {
        texts.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ip_models::Usage;

    fn engine(config: &str) -> Arc<CodexEngine> {
        CodexEngine::new(
            serde_json::from_str(config).unwrap(),
            Auth::ApiKey(None),
            "/tmp/ip-engines",
        )
    }

    #[test]
    fn config_defaults_and_unknown_fields() {
        let c: CodexConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(c.command, "codex");
        assert_eq!(c.sandbox, CodexSandbox::WorkspaceWrite);
        assert_eq!((c.turn_timeout_secs, c.concurrency(), c.network), (1800, 4, false));
        assert!(c.validate().is_ok(), "Codex 用 API key 时可以不写 api_key_env");
        assert!(serde_json::from_str::<CodexConfig>(r#"{"sandbox": "read-only"}"#).is_ok());
        assert!(serde_json::from_str::<CodexConfig>(r#"{"sandbox": "danger-full-access"}"#).is_err());
        assert!(serde_json::from_str::<CodexConfig>(r#"{"typo": 1}"#).is_err());
        let sub: CodexConfig = serde_json::from_str(r#"{"auth": "subscription"}"#).unwrap();
        assert!(sub.validate().is_ok());
        assert_eq!(sub.concurrency(), 1);
        for bad in [
            r#"{"auth": "subscription", "api_key_env": "K"}"#,
            r#"{"auth": "subscription", "max_concurrency": 4}"#,
        ] {
            assert!(
                serde_json::from_str::<CodexConfig>(bad).unwrap().validate().is_err(),
                "{bad}"
            );
        }
        let e = CodexEngine::new(
            sub,
            Auth::Subscription(sub::Subscription {
                dir: "/d/subscriptions/codex".into(),
                owners: vec![],
            }),
            "/tmp/ip-engines",
        );
        assert_eq!((e.kind(), e.session_kind()), ("codex", "codex:subscription"));
        assert_eq!(e.owners(), Some(&[][..]));
    }

    #[test]
    fn missing_cache_write_does_not_charge_prior_turns_again() {
        let baseline = Usage {
            prompt_tokens: 1200,
            cached_tokens: 200,
            cache_write_tokens: 350,
            completion_tokens: 300,
        };
        let actions = parse_line(
            r#"{"type":"turn.completed","usage":{"input_tokens":1300,"cached_input_tokens":220,"output_tokens":315}}"#,
        );
        let [Action::SessionUsage(raw), Action::Completed] = actions.as_slice() else {
            panic!("missing usage")
        };
        let (turn, total) = raw.split(baseline);
        assert_eq!(
            turn,
            Usage {
                prompt_tokens: 100,
                cached_tokens: 20,
                cache_write_tokens: 0,
                completion_tokens: 15
            }
        );
        assert_eq!(total.cache_write_tokens, 350);
        // 下一轮又给出缓存写入量，只记从最后已知值开始的增量。
        let next = UsageSnapshot {
            cache_write_tokens: Some(375),
            ..*raw
        };
        let (increment, _) = next.split(total);
        assert_eq!(
            increment,
            Usage {
                cache_write_tokens: 25,
                ..Usage::default()
            }
        );
        // 确实有一项回退时，缺的项不参与全额记账，也不会丢掉旧的累计值。
        let reset = UsageSnapshot {
            prompt_tokens: Some(5),
            ..UsageSnapshot::default()
        };
        let (charged, carried) = reset.split(total);
        assert_eq!(
            charged,
            Usage {
                prompt_tokens: 5,
                ..Usage::default()
            }
        );
        assert_eq!(
            carried,
            Usage {
                prompt_tokens: 1305,
                ..total
            }
        );
    }

    #[test]
    fn resumed_sessions_are_charged_only_the_difference() {
        let usage = |prompt_tokens, cached_tokens, cache_write_tokens, completion_tokens| Usage {
            prompt_tokens,
            cached_tokens,
            cache_write_tokens,
            completion_tokens,
        };
        // 第一轮：没有基线，报多少记多少。
        let split_usage = |baseline, reported: Usage| {
            UsageSnapshot {
                prompt_tokens: Some(reported.prompt_tokens),
                cached_tokens: Some(reported.cached_tokens),
                cache_write_tokens: Some(reported.cache_write_tokens),
                completion_tokens: Some(reported.completion_tokens),
            }
            .split(baseline)
        };
        let first = usage(12_492, 0, 12_489, 5);
        assert_eq!(split_usage(Usage::default(), first), (first, first));
        // 续接的第二轮报的是累计值（2026-11-14 用真实 Codex 核对的数）：只记差值。
        let second = usage(25_006, 12_489, 12_511, 23);
        assert_eq!(split_usage(first, second), (usage(12_514, 12_489, 22, 18), second));
        // 这一轮没报用量（没有 turn.completed）：不记，累计值不变。
        assert_eq!(split_usage(second, Usage::default()), (Usage::default(), second));
        // 报的数比基线小，说明不是累计值：全额记，累计值往上加。
        let per_turn = usage(9_000, 100, 0, 40);
        assert_eq!(
            split_usage(second, per_turn),
            (per_turn, usage(34_006, 12_589, 12_511, 63))
        );
    }

    #[test]
    fn first_turn_and_resume_args() {
        let e = engine(r#"{"model": "m1", "network": true}"#);
        let grant = McpGrant {
            url: "http://127.0.0.1:7878/mcp".into(),
            token: "t".into(),
        };
        let first = e.args(None, Path::new("/w"), Some(&grant)).join(" ");
        assert_eq!(
            first,
            r#"exec --json --skip-git-repo-check --cd /w --sandbox workspace-write -c approval_policy="never" -m m1 -c sandbox_workspace_write.network_access=true -c mcp_servers.ip.url="http://127.0.0.1:7878/mcp" -c mcp_servers.ip.bearer_token_env_var="IP_MCP_TOKEN" -c mcp_servers.ip.default_tools_approval_mode="approve" -"#
        );
        let again = e.args(Some("sess-1"), Path::new("/w"), None).join(" ");
        assert!(
            again.ends_with("resume sess-1 -") && !again.contains("mcp_servers"),
            "{again}"
        );
    }

    #[test]
    fn parses_events_and_items() {
        assert_eq!(
            parse_line(r#"{"type":"thread.started","thread_id":"abc"}"#),
            [Action::Session("abc".into())]
        );
        assert_eq!(
            parse_line(
                r#"{"type":"turn.completed","usage":{"input_tokens":1200,"cached_input_tokens":200,"output_tokens":300}}"#
            ),
            [
                Action::SessionUsage(UsageSnapshot {
                    prompt_tokens: Some(1200),
                    cached_tokens: Some(200),
                    completion_tokens: Some(300),
                    cache_write_tokens: None,
                }),
                Action::Completed
            ]
        );
        // codex-cli 0.169.0 的真实输出（2026-11-14）：多了缓存写入和推理 token。
        assert_eq!(
            parse_line(
                r#"{"type":"turn.completed","usage":{"input_tokens":26535,"cached_input_tokens":13175,"cache_write_input_tokens":13354,"output_tokens":134,"reasoning_output_tokens":0}}"#
            ),
            [
                Action::SessionUsage(UsageSnapshot {
                    prompt_tokens: Some(26535),
                    cached_tokens: Some(13175),
                    completion_tokens: Some(134),
                    cache_write_tokens: Some(13354),
                }),
                Action::Completed
            ]
        );
        assert_eq!(
            parse_line(r#"{"type":"turn.failed","error":{"message":"额度不足"}}"#),
            [Action::Failed("额度不足".into())]
        );
        assert_eq!(
            parse_line(r#"{"type":"error","message":"Reconnecting... 2/5"}"#),
            [Action::Warning("Reconnecting... 2/5".into())]
        );
        assert_eq!(
            parse_line(r#"{"type":"item.completed","item":{"id":"i1","type":"agent_message","text":"修好了"}}"#),
            [Action::Append(Body::text("修好了"))]
        );
        let shell = parse_line(
            r#"{"type":"item.completed","item":{"id":"i2","type":"command_execution","command":"sh test.sh","aggregated_output":"FAIL","exit_code":1,"status":"failed"}}"#,
        );
        assert_eq!(
            shell[0],
            Action::Append(Body::ToolCall {
                call_id: "i2".into(),
                name: "codex.shell".into(),
                input: json!({"command": "sh test.sh"})
            })
        );
        assert!(
            matches!(&shell[1], Action::Append(Body::ToolResult { ok: false, output, .. }) if output.contains("FAIL") && output.contains("退出码 1"))
        );
        let edit = parse_line(
            r#"{"type":"item.completed","item":{"id":"i3","type":"file_change","changes":[{"path":"growth.sh","kind":"update"}],"status":"completed"}}"#,
        );
        assert!(
            matches!(&edit[1], Action::Append(Body::ToolResult { ok: true, output, .. }) if output == "update growth.sh")
        );
        let mcp = parse_line(
            r#"{"type":"item.completed","item":{"id":"i4","type":"mcp_tool_call","server":"ip","tool":"update_task","arguments":{"task_id":"t1"},"result":{"content":[{"type":"text","text":"已更新"}]},"status":"completed"}}"#,
        );
        assert!(matches!(&mcp[0], Action::Append(Body::ToolCall { name, .. }) if name == "mcp__ip__update_task"));
        assert!(matches!(&mcp[1], Action::Append(Body::ToolResult { ok: true, output, .. }) if output == "已更新"));
        // 推理过程、不认识的事件、不是 JSON 的行都忽略。
        assert!(
            parse_line(r#"{"type":"item.completed","item":{"id":"i5","type":"reasoning","text":"..."}}"#).is_empty()
        );
        assert!(parse_line(r#"{"type":"turn.started"}"#).is_empty());
        assert!(parse_line("not json").is_empty());
        // codex-cli 0.169.0 的 MCP 调用：成功时 `error` 是 null，不能当成失败（2026-11-14 真实验收时看到）。
        let ok_call = parse_line(
            r#"{"type":"item.completed","item":{"id":"item_4","type":"mcp_tool_call","server":"ip","tool":"list_tasks","arguments":{},"result":{"content":[{"type":"text","text":"[]"}]},"error":null,"status":"completed"}}"#,
        );
        assert!(
            matches!(ok_call.last(), Some(Action::Append(Body::ToolResult { ok: true, output, .. })) if output == "[]"),
            "{ok_call:?}"
        );
        let bad_call = parse_line(
            r#"{"type":"item.completed","item":{"id":"item_5","type":"mcp_tool_call","server":"ip","tool":"update_task","arguments":{},"result":null,"error":{"message":"任务不存在"},"status":"failed"}}"#,
        );
        assert!(
            matches!(bad_call.last(), Some(Action::Append(Body::ToolResult { ok: false, output, .. })) if output == "任务不存在"),
            "{bad_call:?}"
        );
    }
}

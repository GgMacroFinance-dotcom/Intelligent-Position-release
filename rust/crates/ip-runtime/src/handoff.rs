//! 换执行方时的交接摘要（`docs/ip/m2-spec.md` D-66）。
//!
//! 外部引擎靠自己的会话记住之前的内容，会话按引擎种类存（D-23）。岗位换了引擎（或登录方式），
//! 或者两轮引擎之间有内置循环替这位员工做过事，新接手的一方看不到员工之前的回复、工具调用和计划。
//! 这里按对话记录整理出一份和引擎无关的交接摘要：计划、改过的文件、测试和检查的结果、最近的工具步骤、
//! 更早的压缩摘要。员工之前的文字回复另外按原来的先后放进对话记录里（见 `agent.rs` 的 `engine_turn`）。
//!
//! 只用存下的消息拼文字，不调模型、不读工作目录：便宜、确定，换哪种引擎都一样。

use std::collections::HashMap;

use ip_core::{AgentId, Author, Body, Message, PlanStepStatus};
use ip_store::PlanRecord;
use serde_json::Value;

/// 整份摘要最多多少字，多的截掉。
pub const MAX_CHARS: usize = 6000;
/// 改过的文件最多列几个（列最近的）。
const MAX_FILES: usize = 30;
/// 测试和检查最多列几条（每条命令只留最后一次）。
const MAX_CHECKS: usize = 6;
/// 最近的工具步骤最多列几步。
const MAX_STEPS: usize = 12;
/// 一步的参数最多多少字。
const INPUT_CHARS: usize = 160;
/// 失败的检查附上输出的最后多少字。
const OUTPUT_TAIL_CHARS: usize = 400;
/// 更早的压缩摘要最多多少字。
const SUMMARY_CHARS: usize = 2000;

/// 这段消息里有没有要交接的东西：员工自己写的消息，或者压缩摘要。
pub fn needed(me: &AgentId, messages: &[&Message]) -> bool {
    messages
        .iter()
        .any(|m| is_mine(me, m) || matches!(m.body, Body::Summary { .. }))
}

/// 整理交接摘要。`messages` 是新接手的一方没见过的那段（只看其中员工自己写的和压缩摘要），
/// `plan` 是这个对话现在的计划。没什么可交接时为 `None`。
pub fn summary(me: &AgentId, messages: &[&Message], plan: Option<&PlanRecord>) -> Option<String> {
    if !needed(me, messages) {
        return None;
    }
    let mut out = format!(
        "【交接】这个对话之前有一部分是别的执行方（内置循环或另一种外部引擎）以你的名义做的，\
         你自己的会话里没有这些内容。下面是按对话记录整理的交接摘要；对话记录里写着“员工 {me}”的消息就是你之前的回复。\
         接着往下做，做过的不要从头再来；拿不准的先看工作目录里的文件。\n"
    );
    if let Some(text) = messages.iter().rev().find_map(|m| match &m.body {
        Body::Summary { text, .. } => Some(text),
        _ => None,
    }) {
        out.push_str(&format!("\n更早的对话摘要：\n{}\n", clip(text, SUMMARY_CHARS)));
    }
    if let Some(plan) = plan.filter(|p| !p.steps.is_empty()) {
        out.push_str("\n现在的计划（[x] 做完，[>] 正在做，[ ] 没开始）：\n");
        for step in &plan.steps {
            let mark = match step.status {
                PlanStepStatus::Completed => "[x]",
                PlanStepStatus::InProgress => "[>]",
                PlanStepStatus::Pending => "[ ]",
            };
            let human = if step.needs_human { "（要人拍板）" } else { "" };
            out.push_str(&format!("- {mark} {}{human}\n", step.step));
        }
        if let Some(explanation) = plan.explanation.as_deref().filter(|e| !e.trim().is_empty()) {
            out.push_str(&format!("计划的说明：{explanation}\n"));
        }
    }

    let results: HashMap<&str, (bool, &str)> = messages
        .iter()
        .filter(|m| is_mine(me, m))
        .filter_map(|m| match &m.body {
            Body::ToolResult { call_id, ok, output } => Some((call_id.as_str(), (*ok, output.as_str()))),
            _ => None,
        })
        .collect();
    let calls: Vec<Call> = messages
        .iter()
        .filter(|m| is_mine(me, m))
        .filter_map(|m| match &m.body {
            Body::ToolCall { call_id, name, input } => Some(Call {
                name,
                input,
                result: results.get(call_id.as_str()).copied(),
            }),
            _ => None,
        })
        .collect();

    let mut files: Vec<String> = Vec::new();
    for call in calls.iter().filter(|c| c.kind() == Kind::Edit) {
        for path in paths(call.input) {
            files.retain(|f| *f != path);
            files.push(path);
        }
    }
    if !files.is_empty() {
        let skipped = files.len().saturating_sub(MAX_FILES);
        out.push_str("\n改过的文件（按最后一次改的先后）：\n");
        if skipped > 0 {
            out.push_str(&format!("- ……更早的 {skipped} 个没列\n"));
        }
        for f in &files[skipped..] {
            out.push_str(&format!("- {f}\n"));
        }
    }

    // 每条命令只留最后一次的结果。
    let mut checks: Vec<(String, Option<(bool, &str)>)> = Vec::new();
    for call in calls.iter().filter(|c| c.kind() == Kind::Shell) {
        let Some(command) = command(call.input) else { continue };
        if !is_check(&command) {
            continue;
        }
        checks.retain(|(c, _)| *c != command);
        checks.push((command, call.result));
    }
    if !checks.is_empty() {
        out.push_str("\n测试和检查（每条命令最后一次的结果）：\n");
        for (command, result) in &checks[checks.len().saturating_sub(MAX_CHECKS)..] {
            let command = clip(command, INPUT_CHARS);
            match result {
                Some((true, _)) => out.push_str(&format!("- 通过：{command}\n")),
                Some((false, output)) => out.push_str(&format!(
                    "- 失败：{command}\n  输出的最后部分：{}\n",
                    tail(output, OUTPUT_TAIL_CHARS).replace('\n', "\n  ")
                )),
                None => out.push_str(&format!("- 没有结果（可能被打断）：{command}\n")),
            }
        }
    }

    if !calls.is_empty() {
        let skipped = calls.len().saturating_sub(MAX_STEPS);
        out.push_str(&format!("\n最近的工具步骤（共 {} 步）：\n", calls.len()));
        if skipped > 0 {
            out.push_str(&format!("- ……更早的 {skipped} 步没列\n"));
        }
        for call in &calls[skipped..] {
            let status = match call.result {
                Some((true, _)) => "成功",
                Some((false, _)) => "失败",
                None => "没有结果",
            };
            out.push_str(&format!("- {}：{} → {status}\n", call.name, call.brief()));
        }
    }

    Some(clip(&out, MAX_CHARS))
}

fn is_mine(me: &AgentId, m: &Message) -> bool {
    matches!(&m.author, Author::Agent { agent_id } if agent_id == me)
}

struct Call<'a> {
    name: &'a str,
    input: &'a Value,
    result: Option<(bool, &'a str)>,
}

#[derive(PartialEq, Eq)]
enum Kind {
    Shell,
    Edit,
    Other,
}

impl Call<'_> {
    /// 按工具名分类。引擎写回的工具名带前缀（`codex.shell`、`claude.Bash`、`antigravity.execute`），去掉再比。
    fn kind(&self) -> Kind {
        let base = self.name.rsplit('.').next().unwrap_or(self.name).to_ascii_lowercase();
        match base.as_str() {
            "shell" | "bash" | "execute" | "exec_command" | "local_shell" => Kind::Shell,
            "write_file" | "edit_file" | "edit" | "write" | "multiedit" | "notebookedit" | "apply_patch" | "delete"
            | "move" => Kind::Edit,
            _ => Kind::Other,
        }
    }

    fn brief(&self) -> String {
        let text = match self.kind() {
            Kind::Shell => command(self.input),
            Kind::Edit => Some(paths(self.input).join("、")).filter(|s| !s.is_empty()),
            Kind::Other => None,
        };
        clip(&text.unwrap_or_else(|| self.input.to_string()), INPUT_CHARS)
    }
}

/// 参数里的命令：顶层或 `input` 下的 `command`，字符串或字符串数组。
fn command(input: &Value) -> Option<String> {
    let c = input
        .get("command")
        .or_else(|| input.get("input").and_then(|i| i.get("command")))?;
    match c {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Array(parts) => Some(parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")),
        _ => None,
    }
    .filter(|s| !s.is_empty())
}

/// 参数里的文件路径：几层以内的 `path`、`file_path`、`notebook_path`（Codex 的 `changes[].path` 也算）。
fn paths(input: &Value) -> Vec<String> {
    fn walk(v: &Value, depth: usize, out: &mut Vec<String>) {
        if depth > 3 {
            return;
        }
        match v {
            Value::Object(map) => {
                for (k, v) in map {
                    match (k.as_str(), v) {
                        ("path" | "file_path" | "notebook_path", Value::String(p)) if !p.is_empty() => {
                            if !out.contains(p) {
                                out.push(p.clone());
                            }
                        }
                        _ => walk(v, depth + 1, out),
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|i| walk(i, depth + 1, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(input, 0, &mut out);
    out
}

/// 像是测试、检查或构建的命令。
fn is_check(command: &str) -> bool {
    const WORDS: [&str; 16] = [
        "test", "tests", "pytest", "jest", "vitest", "nextest", "clippy", "lint", "check", "build", "tsc", "mypy",
        "ruff", "eslint", "fmt", "unittest",
    ];
    command
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|w| WORDS.contains(&w) || w.starts_with("test_"))
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push_str("…（已截断）");
    out
}

fn tail(s: &str, max: usize) -> String {
    let s = s.trim_end();
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let mut out = String::from("…");
    out.extend(s.chars().skip(n - max));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ip_core::{MessageId, PlanStep, ThreadId};
    use serde_json::json;

    fn msg(author: Author, body: Body) -> Message {
        Message {
            id: MessageId::new(),
            thread_id: ThreadId::from("t"),
            at_ms: 1,
            author,
            body,
            notice: None,
        }
    }

    fn me() -> Author {
        Author::Agent { agent_id: "a".into() }
    }

    fn call(id: &str, name: &str, input: Value) -> Message {
        msg(
            me(),
            Body::ToolCall {
                call_id: id.into(),
                name: name.into(),
                input,
            },
        )
    }

    fn result(id: &str, ok: bool, output: &str) -> Message {
        msg(
            me(),
            Body::ToolResult {
                call_id: id.into(),
                ok,
                output: output.into(),
            },
        )
    }

    #[test]
    fn nothing_to_hand_over_without_the_agents_own_messages() {
        let human = msg(Author::human("张三"), Body::text("你好"));
        let other = msg(Author::Agent { agent_id: "b".into() }, Body::text("我是 b"));
        assert!(summary(&"a".into(), &[&human, &other], None).is_none());
    }

    #[test]
    fn collects_plan_files_checks_and_steps_across_engines() {
        let messages = [
            msg(me(), Body::text("我先看一下代码")),
            call(
                "1",
                "edit_file",
                json!({"path": "src/lib.rs", "old_string": "a", "new_string": "b"}),
            ),
            result("1", true, "已改"),
            call(
                "2",
                "codex.edit",
                json!({"changes": [{"path": "growth.sh", "kind": "update"}]}),
            ),
            result("2", true, "growth.sh"),
            call("3", "claude.Write", json!({"file_path": "README.md", "content": "x"})),
            result("3", true, "ok"),
            call("4", "shell", json!({"command": "cargo test --locked"})),
            result("4", false, "running 3 tests\ntest a ... FAILED\n（退出码 101）"),
            call("5", "codex.shell", json!({"command": "ls"})),
            result("5", true, "src"),
            call("6", "claude.Bash", json!({"command": "npm run lint"})),
            result("6", true, "ok"),
            call("7", "shell", json!({"command": "cargo test --locked"})),
        ];
        let refs: Vec<&Message> = messages.iter().collect();
        let plan = PlanRecord {
            thread_id: "t".into(),
            agent_id: "a".into(),
            steps: vec![
                PlanStep {
                    step: "读代码".into(),
                    status: PlanStepStatus::Completed,
                    needs_human: false,
                },
                PlanStep {
                    step: "修测试".into(),
                    status: PlanStepStatus::InProgress,
                    needs_human: false,
                },
                PlanStep {
                    step: "上线".into(),
                    status: PlanStepStatus::Pending,
                    needs_human: true,
                },
            ],
            explanation: Some("测试挂了".into()),
            created_ms: 1,
            updated_ms: 1,
            revisions: 2,
            first_total: 3,
            done_ms: None,
        };
        let s = summary(&"a".into(), &refs, Some(&plan)).unwrap();
        assert!(s.contains("“员工 a”"), "{s}");
        assert!(s.contains("- [x] 读代码\n- [>] 修测试\n- [ ] 上线（要人拍板）"), "{s}");
        assert!(s.contains("计划的说明：测试挂了"), "{s}");
        assert!(s.contains("- src/lib.rs\n- growth.sh\n- README.md\n"), "{s}");
        // 同一条命令只留最后一次：最后一次没结果。
        assert!(s.contains("- 没有结果（可能被打断）：cargo test --locked"), "{s}");
        assert!(!s.contains("FAILED"), "旧的结果被新的盖掉：{s}");
        assert!(s.contains("- 通过：npm run lint"), "{s}");
        assert!(!s.contains("：ls\n- "), "ls 不算检查：{s}");
        assert!(s.contains("最近的工具步骤（共 7 步）"), "{s}");
        assert!(s.contains("- codex.shell：ls → 成功"), "{s}");
        assert!(s.contains("- shell：cargo test --locked → 没有结果"), "{s}");
    }

    #[test]
    fn failed_checks_carry_the_tail_of_the_output_and_summaries_are_kept() {
        let long = format!("{}\nerror: 断言失败", "x".repeat(2000));
        let messages = [
            msg(
                Author::System,
                Body::Summary {
                    text: "之前做到第三步".into(),
                    covers_through: MessageId::new(),
                },
            ),
            call(
                "1",
                "antigravity.execute",
                json!({"title": "跑测试", "input": {"command": "pytest -q"}}),
            ),
            result("1", false, &long),
        ];
        let refs: Vec<&Message> = messages.iter().collect();
        let s = summary(&"a".into(), &refs, None).unwrap();
        assert!(s.contains("更早的对话摘要：\n之前做到第三步"), "{s}");
        assert!(s.contains("- 失败：pytest -q"), "{s}");
        assert!(s.contains("error: 断言失败"), "{s}");
        assert!(!s.contains(&"x".repeat(500)), "只留最后一段：{s}");
    }

    #[test]
    fn long_histories_are_capped() {
        let mut messages = Vec::new();
        for i in 0..200 {
            messages.push(call(
                &i.to_string(),
                "write_file",
                json!({"path": format!("f{i}.txt"), "content": "x"}),
            ));
            messages.push(result(&i.to_string(), true, "ok"));
        }
        let refs: Vec<&Message> = messages.iter().collect();
        let s = summary(&"a".into(), &refs, None).unwrap();
        assert!(s.chars().count() <= MAX_CHARS + 10, "{}", s.chars().count());
        assert!(s.contains("更早的 170 个没列"), "{s}");
        assert!(s.contains("- f199.txt"), "{s}");
        assert!(s.contains("更早的 188 步没列"), "{s}");
    }

    #[test]
    fn check_commands() {
        assert!(is_check("cargo test --locked"));
        assert!(is_check("cd rust && cargo clippy --all-targets"));
        assert!(is_check("python -m pytest tests/"));
        assert!(is_check("npm run build"));
        assert!(is_check("python test_growth.py"));
        assert!(!is_check("ls -la"));
        assert!(!is_check("cat latest.md"));
    }
}

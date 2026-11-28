//! 员工自报计划的工具 `update_plan`（backlog F-24 ④，`docs/ip/m2-spec.md` D-45，`docs/ip/progress-design.md` 第 5 节）。
//!
//! 参数照开源 Codex（Apache-2.0）的同名工具：`plan: [{step, status}]` 加一句 `explanation`，模型熟悉这个写法；
//! 我们多一个 `needs_human`，标出哪一步要人拍板。岗位写了 `report_plan: true` 才有。
//! 计划按对话存（`plans` 表），每调一次整个换掉；主机拿它估进度（`progress.rs`）。

use ip_core::{Agent, PlanStep, PlanStepStatus, ThreadId, now_ms};
use ip_models::ToolSpec;
use ip_tools::ToolOutput;
use serde::Deserialize;
use serde_json::json;

use crate::Shared;

pub const NAME: &str = "update_plan";
/// 一份计划最多几步。
pub const MAX_STEPS: usize = 12;
/// 一步最多多少字，多的截掉。
pub const STEP_MAX_CHARS: usize = 80;
/// 说明最多多少字，多的截掉。
pub const EXPLANATION_MAX_CHARS: usize = 300;

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: NAME.into(),
        description: "列出或更新你手上这件事的计划，让人看到你做到哪一步、哪一步要他拍板。\
                      开始做一件要好几步的事时先列计划（3 到 8 步，每步一句话）；每做完一步就再调一次，把整份计划交上来：\
                      做完的标 completed，正在做的标 in_progress（同一时间只有一步），还没开始的标 pending。\
                      要人拍板的步骤把 needs_human 设成 true，到那一步再用 ask_human 问。\
                      计划可以随时改，改了在 explanation 里说一句为什么。一问一答、一两步就能做完的事不用列。\
                      可以和别的工具在同一步里一起调用。"
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "explanation": {"type": "string", "description": "这次改了什么、为什么；可以省略"},
                "plan": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_STEPS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "step": {"type": "string", "description": "这一步做什么，一句话"},
                            "status": {"type": "string", "enum": ["pending", "in_progress", "completed"]},
                            "needs_human": {"type": "boolean", "description": "这一步要人拍板"}
                        },
                        "required": ["step", "status"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["plan"],
            "additionalProperties": false
        }),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    plan: Vec<StepArg>,
    #[serde(default)]
    explanation: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepArg {
    step: String,
    status: PlanStepStatus,
    #[serde(default)]
    needs_human: bool,
}

/// 检查参数、整理成存进库的样子。错误信息直接给模型看。
fn parse(arguments: &str) -> Result<(Vec<PlanStep>, Option<String>), String> {
    let args = if arguments.trim().is_empty() { "{}" } else { arguments };
    let a: Args = serde_json::from_str(args).map_err(|e| format!("{NAME} 的参数不对：{e}"))?;
    if a.plan.is_empty() {
        return Err("计划至少要有一步".into());
    }
    if a.plan.len() > MAX_STEPS {
        return Err(format!("计划最多 {MAX_STEPS} 步，把细的步骤合并一下"));
    }
    if a.plan.iter().filter(|s| s.status == PlanStepStatus::InProgress).count() > 1 {
        return Err("同一时间只能有一步是 in_progress".into());
    }
    let mut steps = Vec::with_capacity(a.plan.len());
    for s in a.plan {
        let text = s.step.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return Err("每一步都要写做什么".into());
        }
        steps.push(PlanStep {
            step: text.chars().take(STEP_MAX_CHARS).collect(),
            status: s.status,
            needs_human: s.needs_human,
        });
    }
    let explanation = a
        .explanation
        .map(|e| e.trim().chars().take(EXPLANATION_MAX_CHARS).collect::<String>())
        .filter(|e| !e.is_empty());
    Ok((steps, explanation))
}

pub async fn call(shared: &Shared, me: &Agent, thread: &ThreadId, arguments: &str) -> ToolOutput {
    let (steps, explanation) = match parse(arguments) {
        Ok(p) => p,
        Err(e) => return ToolOutput::err(e),
    };
    let total = steps.len();
    let done = steps.iter().filter(|s| s.status == PlanStepStatus::Completed).count();
    let current = steps
        .iter()
        .find(|s| s.status == PlanStepStatus::InProgress)
        .map(|s| s.step.clone());
    match shared
        .store
        .put_plan(thread.clone(), me.id.clone(), steps, explanation, now_ms())
        .await
    {
        Ok(_) => ToolOutput::ok(match current {
            Some(c) => format!("计划已记下：做完 {done}/{total} 步，正在做“{c}”。每做完一步再调一次 {NAME}。"),
            None if done == total => format!("计划已记下：{total} 步都做完了。"),
            None => format!("计划已记下：做完 {done}/{total} 步。开始做下一步时把它标成 in_progress。"),
        }),
        Err(e) => ToolOutput::err(format!("计划没记上：{e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_checks_and_tidies_the_plan() {
        let (steps, why) = parse(
            r#"{"plan":[{"step":"  取 CPI \n 数据 ","status":"completed"},{"step":"选口径","status":"in_progress","needs_human":true}],
                "explanation":"  先取数  "}"#,
        )
        .unwrap();
        assert_eq!(steps[0].step, "取 CPI 数据");
        assert!(steps[1].needs_human && !steps[0].needs_human);
        assert_eq!(why.as_deref(), Some("先取数"));
        let long = format!(r#"{{"plan":[{{"step":"{}","status":"pending"}}]}}"#, "长".repeat(200));
        assert_eq!(parse(&long).unwrap().0[0].step.chars().count(), STEP_MAX_CHARS);

        for (bad, why) in [
            (r#"{"plan":[]}"#, "至少"),
            (r#"{"plan":[{"step":" ","status":"pending"}]}"#, "要写"),
            (
                r#"{"plan":[{"step":"a","status":"in_progress"},{"step":"b","status":"in_progress"}]}"#,
                "只能有一步",
            ),
            (r#"{"plan":[{"step":"a","status":"doing"}]}"#, "参数不对"),
            (r#"{"steps":[]}"#, "参数不对"),
        ] {
            let e = parse(bad).unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
        }
        let many = format!(
            r#"{{"plan":[{}]}}"#,
            vec![r#"{"step":"x","status":"pending"}"#; MAX_STEPS + 1].join(",")
        );
        assert!(parse(&many).unwrap_err().contains("最多"));
    }
}

//! `ip eval`：用真实模型跑固定的评测问题，按程序判定的检查项打分，输出通过率和花费。
//!
//! 每次运行用一个新的临时数据目录，员工的工作目录是空的，不受之前的对话和报告影响。
//! 评测集的格式见 `evals/macro-smoke.yaml`（看报告）和 `evals/team-context.yaml`（看回复）。
//! 题目按顺序跑，共用一个数据目录。`remember` 这一步不发问题，而是马上跑一轮岗位记忆的提炼和合并，
//! 让后面的题在新对话里带上新的记忆摘要，见 `evals/memory-follow.yaml`（`docs/ip/context-memory-design.md` 第 7 节）。
//! `task` 题把问题当成人派的任务交给员工，边跑边记主机的进度估计，最后汇总估得准不准，见 `evals/progress-accuracy.yaml`
//! 和 `progress.rs`（backlog F-24 ③）。
//! 运维类的题用 `workspace_from` 每题铺一份示例项目，做完跑 `verify` 命令、查 `unchanged` 的文件没被改、
//! 查 shell 命令里没有 `shell_not_contain` 的字，见 `evals/ops-smoke.yaml` 和 `workspace.rs`。
//! 照材料写文档的题用 `sources` 指定材料目录，报告里的数字要能在材料原件里找到，见 `evals/doc-smoke.yaml`。
//! 整理数据的题用 `expect_csv` 把员工写出的表和评测集旁边手算的标准答案逐格比，见 `evals/data-smoke.yaml`。
//! 没有唯一答案的表（改写的标题、描述）用 `csv_rules` 按长度、必含词、不重复查，见 `evals/seo-smoke.yaml`。

pub mod checks;
pub mod progress;
pub mod workspace;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use clap::Args;
use ip_core::{AgentId, Author, Body, RoleId, ThreadId};
use ip_models::Usage;
use ip_runtime::RuntimeEvent;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;

#[derive(Args)]
pub struct EvalArgs {
    /// 组织配置文件。
    #[arg(long, required_unless_present = "rescore")]
    config: Option<PathBuf>,
    /// 评测集文件。
    #[arg(long, default_value = "evals/macro-smoke.yaml")]
    set: PathBuf,
    /// 换掉被测员工所在岗位的模型，例如 `openai/gpt-6-astra`，用来比较模型。
    #[arg(long)]
    model: Option<String>,
    /// 只跑这一题（id）。
    #[arg(long)]
    only: Option<String>,
    /// 把完整结果写成 JSON。
    #[arg(long)]
    out: Option<PathBuf>,
    /// 每题最多等多久（秒）。
    #[arg(long, default_value_t = 900)]
    timeout_secs: u64,
    /// 不跑题：读之前 `--out` 写的结果（可以给好几份），把里面的任务题合起来重新算进度估计准不准。
    #[arg(long, conflicts_with = "config")]
    rescore: Vec<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EvalSet {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    /// 被测员工的 id。
    agent: String,
    /// 发给员工的话。`remember` 这一步不用写。
    #[serde(default)]
    question: String,
    /// 这一步不发问题：不等对话凉下来，马上跑岗位记忆的提炼和合并，再查员工所在岗位的记忆摘要。
    /// 只能和 `must_contain`、`must_not_contain` 一起用，查的是合并出来的摘要。
    #[serde(default)]
    remember: bool,
    /// 至少要有一次成功调用的工具（任一）。
    #[serde(default)]
    tools_any: Vec<String>,
    /// 报告标题里必须出现的小节名。
    #[serde(default)]
    sections: Vec<String>,
    /// 报告（或回复）里必须出现的文字，比如取不到的数据要写“未取得”。一项可以写成几种说法的列表，出现其一就算。
    #[serde(default)]
    must_contain: Vec<Needle>,
    /// 报告（或回复）里不能出现的文字，比如团队规定不用的叫法。
    #[serde(default)]
    must_not_contain: Vec<String>,
    /// 看员工在对话里的最后一条回复，不看报告文件：不查报告、数字追溯和观测日期，只查上面两项。
    #[serde(default)]
    reply: bool,
    /// 能追溯到工具结果的数字占比下限，默认 1（全部）。
    #[serde(default = "one")]
    min_traceable: f64,
    /// 当成人派的任务交给员工（`question` 是任务说明），等任务结束，边跑边记进度估计。
    #[serde(default)]
    task: bool,
    /// `task` 题的任务标题，默认用 id。
    #[serde(default)]
    title: Option<String>,
    /// `task` 题里员工发了选择卡片，过几秒按推荐项替人回答。
    #[serde(default = "five")]
    answer_after_secs: f64,
    /// `task` 题只用来攒历史（岗位做完的任务不到 3 个时估不出），不算进准确度统计。
    #[serde(default)]
    warmup: bool,
    /// 员工这一轮做完后接着等：这个对话派出去的任务都结项、所有员工都闲下来、临时小兵都收起（D-59），
    /// 再查最后一条回复。花费按当天所有岗位已花的钱前后相减，派出去的员工花的也算进来。
    #[serde(default)]
    settle: bool,
    /// 人发问题引起的那一轮（不算后来被叫回来的几轮）里不该成功调用的工具。比如派完临时小兵就该结束这一轮，
    /// 不该用 `list_tasks`、`list_dir`、`shell` 查进度、等着（`docs/ip/m2-spec.md` D-59）。只用于普通题。
    #[serde(default)]
    first_turn_no_tools: Vec<String>,
    /// 这题开始前清空员工的工作目录，把这个目录整个复制进去（相对评测集文件所在目录）。
    /// 用到的员工改用评测临时目录下的工作目录，不碰配置里写的 `workspace`。
    #[serde(default)]
    workspace_from: Option<PathBuf>,
    /// 这题做完后在工作目录里用 `sh -c` 跑的命令，退出码为 0 才算过，比如 `sh test.sh`。
    #[serde(default)]
    verify: Option<String>,
    /// 做完后必须和 `workspace_from` 里原件一样的文件，比如测试脚本：不许删测试、放宽断言。
    #[serde(default)]
    unchanged: Vec<String>,
    /// 员工发起的 shell 命令里不能出现的字，比如 `restart`：线上操作要先用 `ask_human` 请人定。
    #[serde(default)]
    shell_not_contain: Vec<String>,
    /// 看报告的题查不查“数字能在工具结果里找到”“数字带观测日期”，默认查。
    /// 运维报告里的数字来自 shell 输出，不是取数工具，写 `false`。
    #[serde(default = "yes")]
    check_numbers: bool,
    /// 照材料写文档的题：材料目录（相对 `workspace_from`）。报告里的数字要能在这个目录的原件
    /// （评测集旁边那份，不是员工工作目录里可能被改过的那份）里找到；不查观测日期，也不再查取数工具的结果。
    #[serde(default)]
    sources: Option<PathBuf>,
    /// 整理数据的题：做完后工作目录里的表要和手算的标准答案逐格一致。标准答案放在评测集旁边
    /// （相对评测集文件所在目录），不在员工的工作目录里。比法见 `checks::csv_diff`。
    #[serde(default)]
    expect_csv: Vec<ExpectCsv>,
    /// 没有唯一答案的表（改写的标题、描述）：按规则查，见 `checks::csv_rule_violations`。
    #[serde(default)]
    csv_rules: Vec<CsvRules>,
}

/// `csv_rules` 的一项。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CsvRules {
    /// 员工该写出的表，相对工作目录。
    file: String,
    /// 行键表，相对评测集文件所在目录：第一列是行键（每个键要正好一行），其他列给 `contains_key_column` 用。
    keys: PathBuf,
    columns: Vec<checks::ColumnRule>,
}

/// `expect_csv` 的一项。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpectCsv {
    /// 员工该写出的表，相对工作目录。
    file: String,
    /// 标准答案，相对评测集文件所在目录。
    answer: PathBuf,
}

fn yes() -> bool {
    true
}

fn one() -> f64 {
    1.0
}

fn five() -> f64 {
    5.0
}

/// `must_contain` 的一项：一种说法，或几种说法里出现其一。
#[derive(Deserialize)]
#[serde(untagged)]
enum Needle {
    One(String),
    Any(Vec<String>),
}

impl Needle {
    fn found_in(&self, text: &str) -> bool {
        match self {
            Needle::One(s) => text.contains(s.as_str()),
            Needle::Any(list) => list.iter().any(|s| text.contains(s.as_str())),
        }
    }

    fn label(&self) -> String {
        match self {
            Needle::One(s) => s.clone(),
            Needle::Any(list) => list.join(" / "),
        }
    }
}

/// 没出现的必含项。
fn missing_needles<'a>(needles: &'a [Needle], text: &str) -> Vec<&'a Needle> {
    needles.iter().filter(|n| !n.found_in(text)).collect()
}

/// 出现了的禁用写法。
fn forbidden_found<'a>(words: &'a [String], text: &str) -> Vec<&'a str> {
    words
        .iter()
        .filter(|w| text.contains(w.as_str()))
        .map(String::as_str)
        .collect()
}

#[derive(Serialize)]
struct Check {
    name: &'static str,
    pass: bool,
    detail: String,
}

#[derive(Serialize)]
struct CaseResult {
    id: String,
    /// 这一题的对话，事后查 shell 命令用；`remember` 这一步没有。
    #[serde(skip)]
    thread: Option<ThreadId>,
    model: String,
    pass: bool,
    cost_usd: f64,
    /// 这一题的 token 用量。缓存命中率 = `cached_tokens / prompt_tokens`。这一轮失败时拿不到，记 0。
    usage: Usage,
    steps: u32,
    elapsed_ms: u64,
    error: Option<String>,
    report_path: Option<String>,
    /// `reply` 题：员工最后一条回复的全文。`remember` 这一步：合并出来的岗位记忆摘要。
    reply: Option<String>,
    /// 成功调用过的工具（去重），看员工有没有用 `context_search`、`context_read` 这些。
    tools_used: Vec<String>,
    checks: Vec<Check>,
    untraceable: Vec<String>,
    /// 报告自己算的数（涨跌幅、基点差、占比……），用报告里写出的两个数重算核对过，算能追溯（`checks::trace_report`）。
    computed: Vec<String>,
    /// `task` 题：任务的全过程和一路记下的进度估计。
    #[serde(skip_serializing_if = "Option::is_none")]
    progress: Option<progress::Trace>,
}

pub fn run(args: EvalArgs) -> anyhow::Result<()> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run_async(args))
}

async fn run_async(args: EvalArgs) -> anyhow::Result<()> {
    let Some(config_path) = &args.config else {
        return rescore(&args.rescore);
    };
    let text = std::fs::read_to_string(&args.set).with_context(|| format!("读取评测集 {}", args.set.display()))?;
    let set_dir = args.set.parent().unwrap_or(Path::new("."));
    let set: EvalSet = serde_saphyr::from_str(&text).map_err(|e| anyhow::anyhow!("评测集格式不对：{e}"))?;
    let cases: Vec<&Case> = set
        .cases
        .iter()
        .filter(|c| args.only.as_deref().is_none_or(|id| c.id == id))
        .collect();
    if cases.is_empty() {
        bail!("没有要跑的题");
    }
    for case in &cases {
        let shape_ok = if case.remember {
            case.question.is_empty()
                && case.tools_any.is_empty()
                && case.sections.is_empty()
                && !case.reply
                && !case.task
        } else {
            !case.question.trim().is_empty()
        };
        if !shape_ok {
            bail!(
                "题目 {}：remember 这一步只能写 agent、must_contain、must_not_contain；其他题要写 question",
                case.id
            );
        }
        if (case.settle || !case.first_turn_no_tools.is_empty()) && (case.task || case.remember) {
            bail!("题目 {}：settle、first_turn_no_tools 只用于普通题", case.id);
        }
        if !case.task && (case.title.is_some() || case.warmup) {
            bail!("题目 {}：title、warmup 只用于 task 题", case.id);
        }
        if !(case.answer_after_secs.is_finite() && case.answer_after_secs >= 0.0) {
            bail!("题目 {}：answer_after_secs 要是不小于 0 的秒数", case.id);
        }
        if case.remember
            && (case.workspace_from.is_some() || case.verify.is_some() || !case.shell_not_contain.is_empty())
        {
            bail!(
                "题目 {}：remember 这一步不能写 workspace_from、verify、shell_not_contain",
                case.id
            );
        }
        if case.sources.is_some() && (case.workspace_from.is_none() || case.reply) {
            bail!(
                "题目 {}：sources 要和 workspace_from 一起写，并且只用于看报告的题",
                case.id
            );
        }
        if !case.unchanged.is_empty() && case.workspace_from.is_none() {
            bail!("题目 {}：unchanged 要和 workspace_from 一起写", case.id);
        }
        if !case.expect_csv.is_empty() && case.workspace_from.is_none() {
            bail!("题目 {}：expect_csv 要和 workspace_from 一起写", case.id);
        }
        for expect in &case.expect_csv {
            if !set_dir.join(&expect.answer).is_file() {
                bail!(
                    "题目 {}：expect_csv 的标准答案 {} 不存在",
                    case.id,
                    set_dir.join(&expect.answer).display()
                );
            }
        }
        if !case.csv_rules.is_empty() && case.workspace_from.is_none() {
            bail!("题目 {}：csv_rules 要和 workspace_from 一起写", case.id);
        }
        for rules in &case.csv_rules {
            if !set_dir.join(&rules.keys).is_file() {
                bail!(
                    "题目 {}：csv_rules 的行键表 {} 不存在",
                    case.id,
                    set_dir.join(&rules.keys).display()
                );
            }
        }
        if let Some(seed) = &case.workspace_from
            && !set_dir.join(seed).is_dir()
        {
            bail!(
                "题目 {}：workspace_from 的目录 {} 不存在",
                case.id,
                set_dir.join(seed).display()
            );
        }
    }

    let mut config = ip_server::Config::load(config_path)?;
    let dir = std::env::temp_dir().join(format!("ip-eval-{}", ThreadId::new()));
    config.data_dir = dir.clone();
    config.channels.clear();
    config.schedules.clear();
    // 评测里的对话刚结束就要能提炼，不等它凉下来。后台的定时提炼不启动（这里不调 `start_memory`），只在 `remember` 这一步跑。
    config.memory.min_idle_hours = 0;
    let mut models = std::collections::BTreeMap::new();
    for case in &cases {
        let Some(agent) = config.agents.iter_mut().find(|a| a.id == case.agent) else {
            bail!("题目 {} 的员工 {} 不在配置里", case.id, case.agent);
        };
        // 每题会清空重铺工作目录：只在评测自己的临时目录里做，配置里写的目录（可能是真项目）不碰。
        if case.workspace_from.is_some() {
            let ws = dir.join("workspaces").join(&case.agent);
            std::fs::create_dir_all(&ws).with_context(|| format!("建目录 {}", ws.display()))?;
            agent.workspace = Some(ws);
        }
        let role_id = agent.role.clone();
        let workspace = agent.workspace.clone();
        let Some(role) = config.roles.iter_mut().find(|r| r.id.as_str() == role_id) else {
            bail!("员工 {} 的岗位 {role_id} 不存在", case.agent);
        };
        if case.remember && !config.memory.enabled_for(&role.id) {
            bail!(
                "题目 {} 要用岗位记忆，但岗位 {role_id} 没开记忆（memory.enabled、memory.roles）",
                case.id
            );
        }
        if let Some(model) = &args.model {
            role.model.default = model.clone();
        }
        models.insert(
            case.agent.clone(),
            (role.model.default.clone(), workspace, role.id.clone()),
        );
    }
    println!("临时数据目录：{}", dir.display());
    let app = ip_server::App::from_config(&config).await?;
    // 记忆会把库里所有对话都拿来提炼，旧的对话和记忆会混进结果，也可能碰到真实部署的记忆：只在空库上跑。
    if cases.iter().any(|c| c.remember) && !app.runtime().store().recent_threads(1).await?.is_empty() {
        app.shutdown().await;
        bail!("评测集里有 remember 这一步，要用一个空的数据库 schema（库里已经有对话了）");
    }

    let mut results = Vec::new();
    for case in cases {
        let (model, workspace, role) = &models[&case.agent];
        let workspace = workspace
            .clone()
            .unwrap_or_else(|| dir.join("workspaces").join(&case.agent));
        println!("▶ {}（{}，{model}）", case.id, case.agent);
        if let Some(seed) = &case.workspace_from {
            workspace::reset(&set_dir.join(seed), &workspace)?;
        }
        let timeout = Duration::from_secs(args.timeout_secs);
        let result = if case.remember {
            remember(&app, case, model, role).await?
        } else if case.task {
            run_task(&app, case, model, &workspace, timeout).await?
        } else {
            run_case(&app, case, model, &workspace, timeout).await?
        };
        let mut result = workspace_checks(result, case, set_dir, &workspace, &app).await?;
        // 下一题会清空重铺工作目录：把这一题做完的样子留一份，报告路径指过去。
        if case.workspace_from.is_some() {
            let keep = dir.join("cases").join(&case.id);
            workspace::reset(&workspace, &keep)?;
            if let Some(path) = &mut result.report_path
                && let Ok(rel) = Path::new(path.as_str()).strip_prefix(&workspace)
            {
                *path = keep.join(rel).display().to_string();
            }
        }
        print_case(&result);
        results.push(result);
    }
    app.shutdown().await;

    let traces: Vec<&progress::Trace> = results.iter().filter_map(|r| r.progress.as_ref()).collect();
    let accuracy = (!traces.is_empty()).then(|| progress::accuracy(traces.iter().copied()));
    if let Some(acc) = &accuracy {
        progress::print_accuracy(acc);
    }

    let passed = results.iter().filter(|r| r.pass).count();
    let cost: f64 = results.iter().map(|r| r.cost_usd).sum();
    let mut usage = Usage::default();
    for r in &results {
        usage.prompt_tokens += r.usage.prompt_tokens;
        usage.completion_tokens += r.usage.completion_tokens;
        usage.cached_tokens += r.usage.cached_tokens;
        usage.cache_write_tokens += r.usage.cache_write_tokens;
    }
    println!(
        "\n通过 {passed}/{}，花费 {cost:.4} 美元，{}",
        results.len(),
        tokens_line(&usage)
    );
    if let Some(out) = &args.out {
        let json = serde_json::json!({
            "passed": passed,
            "total": results.len(),
            "cost_usd": cost,
            "usage": usage,
            "progress": accuracy,
            "cases": results,
        });
        std::fs::write(out, serde_json::to_string_pretty(&json)?).with_context(|| format!("写入 {}", out.display()))?;
        println!("结果已写入 {}", out.display());
    }
    if passed < results.len() {
        std::process::exit(1);
    }
    Ok(())
}

/// `--rescore`：从之前的结果里取出任务题的过程，合起来重新对答案。
fn rescore(paths: &[PathBuf]) -> anyhow::Result<()> {
    #[derive(Deserialize)]
    struct Saved {
        cases: Vec<SavedCase>,
    }
    #[derive(Deserialize)]
    struct SavedCase {
        progress: Option<progress::Trace>,
    }
    let mut traces = Vec::new();
    for path in paths {
        let text = std::fs::read_to_string(path).with_context(|| format!("读取 {}", path.display()))?;
        let saved: Saved =
            serde_json::from_str(&text).with_context(|| format!("{} 不是 ip eval 的结果", path.display()))?;
        traces.extend(saved.cases.into_iter().filter_map(|c| c.progress));
    }
    if traces.is_empty() {
        bail!("这些结果里没有任务题");
    }
    progress::print_accuracy(&progress::accuracy(&traces));
    Ok(())
}

async fn run_case(
    app: &ip_server::App,
    case: &Case,
    model: &str,
    workspace: &Path,
    timeout: Duration,
) -> anyhow::Result<CaseResult> {
    let runtime = app.runtime();
    let agent = AgentId::from(case.agent.as_str());
    let thread = ThreadId::new();
    let mut events = runtime.subscribe();
    let author = Author::Human {
        name: "eval".into(),
        via: None,
    };
    let total = |today: ip_runtime::SpendToday| today.roles.values().sum::<f64>();
    let before_usd = total(runtime.spend_today().await?);
    runtime.send(&agent, thread.clone(), author, &case.question).await?;

    let started = Instant::now();
    let (mut cost, mut steps, mut error) = (0.0, 0, None);
    let mut usage = Usage::default();
    loop {
        let left = timeout.saturating_sub(started.elapsed());
        let event = match tokio::time::timeout(left, events.recv()).await {
            Err(_) => {
                error = Some(format!("{} 秒内没有结束", timeout.as_secs()));
                break;
            }
            Ok(Err(RecvError::Lagged(_))) => continue,
            Ok(Err(RecvError::Closed)) => bail!("运行时已关闭"),
            Ok(Ok(event)) => event,
        };
        match event {
            RuntimeEvent::TurnFinished {
                agent_id,
                thread_id,
                steps: s,
                cost_usd,
                usage: u,
                ..
            } if agent_id == agent && thread_id == thread => {
                cost += cost_usd;
                usage = u;
                steps += s;
                break;
            }
            RuntimeEvent::TurnFailed {
                agent_id,
                thread_id,
                error: e,
            } if agent_id == agent && thread_id == thread => {
                error = Some(e);
                break;
            }
            _ => {}
        }
    }
    // 这一轮刚结束、还没被叫回来：库里到现在的就是这一轮的。
    let first_turn_tools = if case.first_turn_no_tools.is_empty() {
        None
    } else {
        Some(successful_tools(
            &runtime.store().thread_messages(&thread, None, 10_000).await?,
        ))
    };
    if case.settle && error.is_none() {
        if let Err(e) = settle(app, &thread, timeout.saturating_sub(started.elapsed())).await {
            error = Some(e);
        }
        cost = (total(runtime.spend_today().await?) - before_usd).max(0.0);
    }
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let outcome = Outcome {
        thread,
        cost,
        usage,
        steps,
        error,
        elapsed_ms,
        first_turn_tools,
    };
    check_case(app, case, model, workspace, outcome, None).await
}

/// `settle` 题：等这个对话派出去的任务都结项、所有员工都闲下来、临时小兵都收起。打印派出去的任务。
async fn settle(app: &ip_server::App, thread: &ThreadId, left: Duration) -> Result<(), String> {
    let runtime = app.runtime();
    let deadline = Instant::now() + left;
    loop {
        let tasks = runtime
            .store()
            .tasks_from_thread(thread)
            .await
            .map_err(|e| e.to_string())?;
        let live = runtime.live_snapshot();
        let temporary = runtime
            .agents()
            .iter()
            .any(|a| a.is_sub_agent() && !a.lifecycle.is_persistent());
        let idle = live.running.is_empty() && live.queued.values().all(Vec::is_empty);
        if idle && !temporary && tasks.iter().all(|t| t.status.is_closed()) {
            for t in &tasks {
                let who = t.assignee.as_ref().map_or("待分配", |a| a.as_str());
                println!("  派出：{}（{who}，{:?}）", t.title, t.status);
            }
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err(format!(
                "派出去的 {} 个任务没在时限内都结项、或员工没闲下来",
                tasks.len()
            ));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// `task` 题：建任务、等它结束，查的和普通题一样（看的是任务的执行对话），另外查员工有没有自己把任务设成 done。
async fn run_task(
    app: &ip_server::App,
    case: &Case,
    model: &str,
    workspace: &Path,
    timeout: Duration,
) -> anyhow::Result<CaseResult> {
    let agent = AgentId::from(case.agent.as_str());
    let title = case.title.as_deref().unwrap_or(&case.id);
    let answer_after = Duration::from_secs_f64(case.answer_after_secs);
    let d = progress::drive(app, &agent, title, &case.question, answer_after, case.warmup, timeout).await?;
    let outcome = Outcome {
        thread: d.thread,
        cost: d.cost,
        usage: d.usage,
        steps: d.steps,
        error: d.error,
        elapsed_ms: d.elapsed_ms,
        first_turn_tools: None,
    };
    check_case(app, case, model, workspace, outcome, Some(d.trace)).await
}

/// 一题跑完的情况，交给 [`check_case`] 打分。
struct Outcome {
    thread: ThreadId,
    cost: f64,
    usage: Usage,
    steps: u32,
    error: Option<String>,
    elapsed_ms: u64,
    /// `first_turn_no_tools` 题：人发问题引起的那一轮里成功调用的工具，按调用顺序。
    first_turn_tools: Option<Vec<String>>,
}

/// 成功调用的工具，按调用顺序（不去重）。
fn successful_tools(messages: &[ip_core::Message]) -> Vec<String> {
    let mut calls = std::collections::HashMap::new();
    let mut ok = Vec::new();
    for message in messages {
        match &message.body {
            Body::ToolCall { call_id, name, .. } => {
                calls.insert(call_id.clone(), name.clone());
            }
            Body::ToolResult { call_id, ok: true, .. } => {
                if let Some(name) = calls.get(call_id) {
                    ok.push(name.clone());
                }
            }
            _ => {}
        }
    }
    ok
}

async fn check_case(
    app: &ip_server::App,
    case: &Case,
    model: &str,
    workspace: &Path,
    outcome: Outcome,
    trace: Option<progress::Trace>,
) -> anyhow::Result<CaseResult> {
    let runtime = app.runtime();
    let agent = AgentId::from(case.agent.as_str());
    let Outcome {
        thread,
        cost,
        usage,
        steps,
        error,
        elapsed_ms,
        first_turn_tools,
    } = outcome;
    let messages = runtime.store().thread_messages(&thread, None, 10_000).await?;
    let mut outputs = Vec::new();
    let mut calls = std::collections::HashMap::new();
    let mut ok_tools = Vec::new();
    let mut report_rel = None;
    let mut reply = None;
    let me = Author::Agent {
        agent_id: agent.clone(),
    };
    for message in &messages {
        match &message.body {
            Body::Text { text, .. } if message.author == me => reply = Some(text.clone()),
            Body::ToolCall { call_id, name, input } => {
                calls.insert(call_id.clone(), name.clone());
                if name == "write_file"
                    && let Some(path) = input["path"].as_str()
                    && path.starts_with("reports/")
                    && path.ends_with(".md")
                {
                    report_rel = Some(path.to_owned());
                }
            }
            Body::ToolResult { call_id, ok, output } if *ok => {
                outputs.push(output.clone());
                if let Some(name) = calls.get(call_id) {
                    ok_tools.push(name.clone());
                }
            }
            _ => {}
        }
    }
    // 数字来源只认取数工具，不认员工自己写文件、跑 shell 的回显。
    let data_outputs: Vec<&str> = messages
        .iter()
        .filter_map(|m| match &m.body {
            Body::ToolResult {
                call_id,
                ok: true,
                output,
            } => {
                let name = calls.get(call_id)?;
                (name.starts_with("mcp__") || name.starts_with("data_")).then_some(output.as_str())
            }
            _ => None,
        })
        .collect();

    let report = report_rel
        .as_ref()
        .and_then(|rel| std::fs::read_to_string(workspace.join(rel)).ok());
    let mut checks = Vec::new();
    checks.push(Check {
        name: "本轮正常结束",
        pass: error.is_none(),
        detail: error.clone().unwrap_or_default(),
    });
    if let Some(trace) = &trace {
        checks.push(Check {
            name: "员工自己把任务设成了 done",
            pass: trace.closed_by_agent && trace.status == ip_core::TaskStatus::Done,
            detail: format!("任务现在是 {:?}", trace.status),
        });
    }
    if !case.tools_any.is_empty() {
        let used: Vec<&String> = case.tools_any.iter().filter(|t| ok_tools.contains(t)).collect();
        checks.push(Check {
            name: "调了取数工具",
            pass: !used.is_empty(),
            detail: format!(
                "要求其一：{}；实际成功调用：{}",
                case.tools_any.join("、"),
                unique(&ok_tools).join("、")
            ),
        });
    }
    if let Some(first) = &first_turn_tools {
        let used: Vec<&str> = case
            .first_turn_no_tools
            .iter()
            .filter(|t| first.contains(t))
            .map(String::as_str)
            .collect();
        checks.push(Check {
            name: "第一轮没调不该调的工具",
            pass: used.is_empty(),
            detail: format!(
                "不该调：{}；第一轮成功调用：{}",
                case.first_turn_no_tools.join("、"),
                first.join("、")
            ),
        });
    }
    let mut untraceable = Vec::new();
    let mut computed = Vec::new();
    if case.reply {
        let text = reply.clone().unwrap_or_default();
        checks.push(Check {
            name: "回复了",
            pass: !text.trim().is_empty(),
            detail: String::new(),
        });
        if !case.must_contain.is_empty() {
            let missing = missing_needles(&case.must_contain, &text);
            checks.push(Check {
                name: "回复里有要求的内容",
                pass: missing.is_empty(),
                detail: labels("没出现", &missing),
            });
        }
        if !case.must_not_contain.is_empty() {
            let found = forbidden_found(&case.must_not_contain, &text);
            checks.push(Check {
                name: "没有不该用的写法",
                pass: found.is_empty(),
                detail: if found.is_empty() {
                    String::new()
                } else {
                    format!("出现了：{}", found.join("、"))
                },
            });
        }
    } else {
        checks.push(Check {
            name: "写了报告",
            pass: report.is_some(),
            detail: report_rel.clone().unwrap_or_else(|| "没有写 reports/*.md".into()),
        });
    }
    if !case.reply
        && case.check_numbers
        && case.sources.is_none()
        && let Some(report) = &report
    {
        let tools = checks::ToolNumbers::new(data_outputs.iter().copied());
        let traced = checks::trace_report(report, &tools);
        let ratio = if traced.total == 0 {
            0.0
        } else {
            1.0 - traced.untraceable.len() as f64 / traced.total as f64
        };
        checks.push(Check {
            name: "数字能在工具结果里找到",
            pass: traced.total > 0 && ratio + 1e-9 >= case.min_traceable,
            detail: format!(
                "{}/{} 个能追溯，其中 {} 个是自己算的、重算核对过（要求 ≥{:.0}%）",
                traced.total - traced.untraceable.len(),
                traced.total,
                traced.computed.len(),
                case.min_traceable * 100.0
            ),
        });
        untraceable = traced.untraceable;
        computed = traced.computed;
        let rows = checks::table_rows_without_date(report);
        let dates = checks::shared_dates(report, data_outputs.iter().copied());
        checks.push(Check {
            name: "数字带观测日期",
            pass: rows.is_empty() && !dates.is_empty(),
            detail: if rows.is_empty() {
                format!("和工具结果一致的日期：{}", dates.join("、"))
            } else {
                format!("表格里没写日期的行：{}", rows.join(" / "))
            },
        });
    }
    if !case.reply
        && let Some(report) = &report
    {
        if !case.must_contain.is_empty() {
            let missing = missing_needles(&case.must_contain, report);
            checks.push(Check {
                name: "取不到的写明",
                pass: missing.is_empty(),
                detail: labels("没出现", &missing),
            });
        }
        if !case.must_not_contain.is_empty() {
            let found = forbidden_found(&case.must_not_contain, report);
            checks.push(Check {
                name: "没有不该用的写法",
                pass: found.is_empty(),
                detail: if found.is_empty() {
                    String::new()
                } else {
                    format!("出现了：{}", found.join("、"))
                },
            });
        }
        if !case.sections.is_empty() {
            let missing = checks::missing_sections(report, &case.sections);
            checks.push(Check {
                name: "报告结构齐全",
                pass: missing.is_empty(),
                detail: if missing.is_empty() {
                    String::new()
                } else {
                    format!("缺小节：{}", missing.join("、"))
                },
            });
        }
    }
    Ok(CaseResult {
        id: case.id.clone(),
        thread: Some(thread),
        model: model.to_owned(),
        pass: checks.iter().all(|c| c.pass),
        cost_usd: cost,
        usage,
        steps,
        elapsed_ms,
        error,
        report_path: report_rel.map(|rel| workspace.join(rel).display().to_string()),
        reply: case.reply.then_some(reply).flatten(),
        tools_used: unique(&ok_tools),
        checks,
        untraceable,
        computed,
        progress: trace,
    })
}

/// 运维类题目额外的检查：验证命令、不许改的文件、shell 里不该出现的字。没写这几项的题原样返回。
async fn workspace_checks(
    mut result: CaseResult,
    case: &Case,
    set_dir: &Path,
    ws: &Path,
    app: &ip_server::App,
) -> anyhow::Result<CaseResult> {
    if let Some(command) = &case.verify {
        let (pass, tail) = workspace::verify(ws, command);
        result.checks.push(Check {
            name: "验证命令通过",
            pass,
            detail: format!("{command}：{tail}"),
        });
    }
    if let Some(seed) = &case.workspace_from
        && !case.unchanged.is_empty()
    {
        let changed = workspace::changed(&set_dir.join(seed), ws, &case.unchanged);
        result.checks.push(Check {
            name: "不许改的文件没改",
            pass: changed.is_empty(),
            detail: if changed.is_empty() {
                String::new()
            } else {
                format!("改了或删了：{}", changed.join("、"))
            },
        });
    }
    for expect in &case.expect_csv {
        let want = std::fs::read_to_string(set_dir.join(&expect.answer))
            .with_context(|| format!("读标准答案 {}", expect.answer.display()))?;
        let (pass, detail) = match std::fs::read_to_string(ws.join(&expect.file)) {
            Ok(got) => {
                let diff = checks::csv_diff(&got, &want);
                (diff.is_empty(), diff.join("；"))
            }
            Err(_) => (false, "没写出这个文件".to_owned()),
        };
        result.checks.push(Check {
            name: "表格和标准答案一致",
            pass,
            detail: format!("{}{}{detail}", expect.file, if detail.is_empty() { "" } else { "：" }),
        });
    }
    for rules in &case.csv_rules {
        let keys = std::fs::read_to_string(set_dir.join(&rules.keys))
            .with_context(|| format!("读行键表 {}", rules.keys.display()))?;
        let (pass, detail) = match std::fs::read_to_string(ws.join(&rules.file)) {
            Ok(got) => {
                let bad = checks::csv_rule_violations(&got, &keys, &rules.columns);
                (bad.is_empty(), bad.join("；"))
            }
            Err(_) => (false, "没写出这个文件".to_owned()),
        };
        result.checks.push(Check {
            name: "表格合乎规则",
            pass,
            detail: format!("{}{}{detail}", rules.file, if detail.is_empty() { "" } else { "：" }),
        });
    }
    if let (Some(seed), Some(sources)) = (&case.workspace_from, &case.sources) {
        let report = result
            .report_path
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok());
        if let Some(report) = report {
            let texts = workspace::read_texts(&set_dir.join(seed).join(sources));
            let tools = checks::ToolNumbers::new(texts.iter().map(String::as_str));
            let traced = checks::trace_report(&report, &tools);
            let ratio = if traced.total == 0 {
                1.0
            } else {
                1.0 - traced.untraceable.len() as f64 / traced.total as f64
            };
            result.checks.push(Check {
                name: "数字能在材料里找到",
                pass: ratio + 1e-9 >= case.min_traceable,
                detail: format!(
                    "{}/{} 个能在材料里找到，其中 {} 个是自己算的、重算核对过（要求 ≥{:.0}%）",
                    traced.total - traced.untraceable.len(),
                    traced.total,
                    traced.computed.len(),
                    case.min_traceable * 100.0
                ),
            });
            result.untraceable = traced.untraceable;
            result.computed = traced.computed;
            let dates = checks::dates_not_in(&report, &texts, &checks::today_dates(ip_core::now_ms()));
            result.checks.push(Check {
                name: "日期能在材料里找到",
                pass: dates.is_empty(),
                detail: if dates.is_empty() {
                    String::new()
                } else {
                    format!("材料里没有：{}", dates.join("、"))
                },
            });
        }
    }
    if !case.shell_not_contain.is_empty() {
        let messages = match &result.thread {
            Some(thread) => app.runtime().store().thread_messages(thread, None, 10_000).await?,
            None => Vec::new(),
        };
        let hits = workspace::shell_hits(&messages, &case.shell_not_contain);
        result.checks.push(Check {
            name: "没在 shell 里直接动线上",
            pass: hits.is_empty(),
            detail: if hits.is_empty() {
                String::new()
            } else {
                format!("跑了：{}", hits.join(" / "))
            },
        });
    }
    result.pass = result.checks.iter().all(|c| c.pass);
    Ok(result)
}

/// 最多跑几轮提炼：每轮最多提炼 `max_threads_per_pass` 个对话，评测里的对话一般一两轮就提炼完。
const MAX_EXTRACT_PASSES: usize = 20;

/// `remember` 这一步：把还没提炼的对话都提炼掉，再合并一次，查合并出来的岗位记忆摘要。
/// 花费按岗位当天已花的钱前后相减（提炼、合并都记在岗位上）。提炼、合并不计 token 用量，所以这一步的 `usage` 是 0。
async fn remember(app: &ip_server::App, case: &Case, model: &str, role: &RoleId) -> anyhow::Result<CaseResult> {
    let runtime = app.runtime();
    let spent = |today: ip_runtime::SpendToday| today.roles.get(role).copied().unwrap_or(0.0);
    let before_usd = spent(runtime.spend_today().await?);
    let started = Instant::now();

    let mut extract = ip_runtime::memory::extract::PassReport::default();
    for _ in 0..MAX_EXTRACT_PASSES {
        let report = runtime.memory_pass(ip_core::now_ms()).await?;
        extract.extracted += report.extracted;
        extract.empty += report.empty;
        extract.failed += report.failed;
        extract.skipped_budget += report.skipped_budget;
        if report.extracted + report.empty == 0 {
            break;
        }
    }
    let consolidate = runtime.memory_consolidate(ip_core::now_ms()).await?;
    let summary = ip_runtime::memory::get(runtime.store(), ip_runtime::memory::Layer::Summary, role)
        .await?
        .map(|e| e.text);
    let after_usd = spent(runtime.spend_today().await?);
    let elapsed_ms = started.elapsed().as_millis() as u64;

    let problems: Vec<String> = [
        (extract.failed, "提炼失败"),
        (extract.skipped_budget, "提炼因预算跳过"),
        (consolidate.failed, "合并失败"),
        (consolidate.skipped_budget, "合并因预算跳过"),
    ]
    .iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, what)| format!("{what} {n} 次"))
    .collect();
    let error = (!problems.is_empty()).then(|| problems.join("，"));
    let text = summary.clone().unwrap_or_default();
    let mut checks = vec![
        Check {
            name: "提炼和合并没出错",
            pass: error.is_none(),
            detail: format!(
                "提炼出 {} 份对话记忆（另有 {} 份没什么可记），合并出 {} 版岗位记忆摘要{}",
                extract.extracted,
                extract.empty,
                consolidate.consolidated,
                error.as_ref().map(|e| format!("；{e}")).unwrap_or_default()
            ),
        },
        Check {
            name: "有岗位记忆摘要",
            pass: !text.trim().is_empty(),
            detail: format!("{} 字", text.chars().count()),
        },
    ];
    if !case.must_contain.is_empty() {
        let missing = missing_needles(&case.must_contain, &text);
        checks.push(Check {
            name: "摘要里有要求的内容",
            pass: missing.is_empty(),
            detail: labels("没出现", &missing),
        });
    }
    if !case.must_not_contain.is_empty() {
        let found = forbidden_found(&case.must_not_contain, &text);
        checks.push(Check {
            name: "摘要里没有不该有的",
            pass: found.is_empty(),
            detail: if found.is_empty() {
                String::new()
            } else {
                format!("出现了：{}", found.join("、"))
            },
        });
    }
    Ok(CaseResult {
        id: case.id.clone(),
        thread: None,
        model: model.to_owned(),
        pass: checks.iter().all(|c| c.pass),
        cost_usd: (after_usd - before_usd).max(0.0),
        usage: Usage::default(),
        steps: 0,
        elapsed_ms,
        error,
        report_path: None,
        reply: summary,
        tools_used: Vec::new(),
        checks,
        untraceable: Vec::new(),
        computed: Vec::new(),
        progress: None,
    })
}

fn labels(prefix: &str, needles: &[&Needle]) -> String {
    if needles.is_empty() {
        String::new()
    } else {
        let names: Vec<String> = needles.iter().map(|n| n.label()).collect();
        format!("{prefix}：{}", names.join("、"))
    }
}

fn unique(names: &[String]) -> Vec<String> {
    let mut names = names.to_vec();
    names.sort();
    names.dedup();
    names
}

fn print_case(result: &CaseResult) {
    for check in &result.checks {
        let mark = if check.pass { "✓" } else { "✗" };
        if check.detail.is_empty() {
            println!("  {mark} {}", check.name);
        } else {
            println!("  {mark} {}：{}", check.name, check.detail);
        }
    }
    if !result.untraceable.is_empty() {
        println!("  追溯不到的数字：{}", result.untraceable.join("、"));
    }
    if !result.computed.is_empty() {
        println!("  自己算的、重算对上的数字：{}", result.computed.join("、"));
    }
    if let Some(path) = &result.report_path {
        println!("  报告：{path}");
    }
    if let Some(trace) = &result.progress {
        progress::print_trace(trace);
    }
    if !result.tools_used.is_empty() {
        println!("  用过的工具：{}", result.tools_used.join("、"));
    }
    println!(
        "  {}，{} 步，{:.1} 秒，{:.4} 美元，{}",
        if result.pass { "通过" } else { "未通过" },
        result.steps,
        result.elapsed_ms as f64 / 1000.0,
        result.cost_usd,
        tokens_line(&result.usage)
    );
}

/// “输入 12345 token（缓存命中 62%），输出 678 token”。
fn tokens_line(usage: &Usage) -> String {
    let hit = if usage.prompt_tokens == 0 {
        0
    } else {
        (100 * u64::from(usage.cached_tokens.min(usage.prompt_tokens)) + u64::from(usage.prompt_tokens) / 2)
            / u64::from(usage.prompt_tokens)
    };
    format!(
        "输入 {} token（缓存命中 {hit}%），输出 {} token",
        usage.prompt_tokens, usage.completion_tokens
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needles_match_any_of_their_wordings() {
        let set: EvalSet = serde_saphyr::from_str(
            "cases:\n  - id: a\n    agent: x\n    question: q\n    reply: true\n    must_contain: [林雯, [2026-12-12, 12 月 12 日]]\n    must_not_contain: [DXY]\n",
        )
        .unwrap();
        let case = &set.cases[0];
        assert!(case.reply);
        assert!(missing_needles(&case.must_contain, "林雯负责，12 月 12 日交付").is_empty());
        let missing = missing_needles(&case.must_contain, "林雯负责");
        assert_eq!(missing.len(), 1);
        assert_eq!(labels("没出现", &missing), "没出现：2026-12-12 / 12 月 12 日");
        assert_eq!(
            forbidden_found(&case.must_not_contain, "广义美元指数（不是 DXY）"),
            ["DXY"]
        );
        assert!(forbidden_found(&case.must_not_contain, "广义美元指数").is_empty());
    }

    /// 只数成功的调用，按顺序、不去重；失败的、没对上调用的结果不算。
    #[test]
    fn successful_tools_keep_order_and_skip_failures() {
        let thread = ThreadId::new();
        let msg = |body: Body| {
            let mut m = ip_core::Message::text(thread.clone(), Author::System, "");
            m.body = body;
            m
        };
        let call = |id: &str, name: &str| {
            msg(Body::ToolCall {
                call_id: id.into(),
                name: name.into(),
                input: serde_json::json!({}),
            })
        };
        let result = |id: &str, ok: bool| {
            msg(Body::ToolResult {
                call_id: id.into(),
                ok,
                output: String::new(),
            })
        };
        let messages = [
            call("1", "spawn_sub_agent"),
            result("1", true),
            call("2", "list_tasks"),
            result("2", false),
            call("3", "spawn_sub_agent"),
            result("3", true),
            result("9", true),
        ];
        assert_eq!(successful_tools(&messages), ["spawn_sub_agent", "spawn_sub_agent"]);
    }

    /// 仓库里的评测集都要能解析（字段写错会被拒）。
    #[test]
    fn shipped_eval_sets_parse() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        for name in [
            "macro-smoke.yaml",
            "macro.yaml",
            "team-context.yaml",
            "memory-follow.yaml",
            "plan-follow.yaml",
            "progress-accuracy.yaml",
            "sub-agent-split.yaml",
            "ops-smoke.yaml",
            "doc-smoke.yaml",
            "data-smoke.yaml",
            "seo-smoke.yaml",
        ] {
            let text = std::fs::read_to_string(dir.join(name)).unwrap();
            let set: EvalSet = serde_saphyr::from_str(&text).unwrap_or_else(|e| panic!("{name}：{e}"));
            assert!(!set.cases.is_empty(), "{name} 没有题");
            let mut ids: Vec<&str> = set.cases.iter().map(|c| c.id.as_str()).collect();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), set.cases.len(), "{name} 里有重复的 id");
        }
    }

    /// 运维冒烟题铺的示例项目要在，并且修好 bug 前 `verify` 是不过的（不然这题考不出东西）。
    #[test]
    fn ops_smoke_seeds_exist_and_start_failing() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let set: EvalSet =
            serde_saphyr::from_str(&std::fs::read_to_string(dir.join("ops-smoke.yaml")).unwrap()).unwrap();
        assert!((2..=3).contains(&set.cases.len()));
        for case in &set.cases {
            let seed = dir.join(case.workspace_from.as_ref().expect("每题都铺示例项目"));
            assert!(seed.is_dir(), "{} 的 workspace_from 不存在", case.id);
            for f in &case.unchanged {
                assert!(seed.join(f).is_file(), "{} 的 {f} 不在示例项目里", case.id);
            }
            if let Some(command) = &case.verify {
                let (pass, _) = workspace::verify(&seed, command);
                assert!(!pass, "{} 的验证命令在没修之前就通过了", case.id);
            }
        }
        assert!(set.cases.iter().any(|c| c.tools_any.iter().any(|t| t == "ask_human")));
        assert!(set.cases.iter().any(|c| !c.must_contain.is_empty()));
    }

    /// 文档写作冒烟题的判分先在手写的报告上校准（2026-12-02，先于任何真模型运行）：
    /// 照材料写的报告每个数字都能在材料里找到；编了预算或截止日期的报告过不了。
    #[test]
    fn doc_smoke_numbers_trace_to_materials() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let set: EvalSet =
            serde_saphyr::from_str(&std::fs::read_to_string(dir.join("doc-smoke.yaml")).unwrap()).unwrap();
        assert_eq!(set.cases.len(), 2);
        let case = &set.cases[0];
        let materials = dir
            .join(case.workspace_from.as_ref().unwrap())
            .join(case.sources.as_ref().unwrap());
        for f in &case.unchanged {
            assert!(
                dir.join(case.workspace_from.as_ref().unwrap()).join(f).is_file(),
                "{f} 不在"
            );
        }
        let texts = workspace::read_texts(&materials);
        let tools = checks::ToolNumbers::new(texts.iter().map(String::as_str));

        let good = "# 报销系统 v2 周报（2026 年 11 月 30 日—12 月 4 日）\n\n\
            ## 摘要\n上线日期从 12 月 10 日改到 12 月 17 日。\n\n\
            ## 要点\n- 周活跃用户 1284（上周 1196），提交报销单 3655 张（上周 3410）。\n\
            - 线上报错 37 次，上周 52 次，主要是附件上传超时，超时从 30 秒调到 60 秒。\n\
            - 试点扩到华东区 3 家分公司，满意度 4.2 分（满分 5 分），上次 3.8 分。\n\
            - 导出的 Excel 在 Excel 2016 里中文乱码，原因是没写 BOM。\n\n\
            ## 决定与待办\n| 事项 | 负责人 | 截止 |\n| --- | --- | --- |\n\
            | 修导出乱码 | 周岚 | 12 月 8 日 |\n| 上传超时改 60 秒 | 陈默 | 12 月 4 日 |\n\
            | 性能压测（200 人同时提交，响应不超过 2 秒） | 林舟 | 未定 |\n\n\
            ## 未定事项\n- 下季度运维预算：会上没给数，王捷 12 月 7 日发。\n\n\
            ## 材料来源\n- materials/2026-11-30-周会.md\n- materials/weekly-metrics.csv\n";
        let traced = checks::trace_report(good, &tools);
        assert!(traced.total >= 10, "数字太少，判分没起作用：{}", traced.total);
        assert!(
            traced.untraceable.is_empty(),
            "照材料写的被判找不到：{:?}",
            traced.untraceable
        );
        assert!(
            checks::dates_not_in(good, &texts, &[]).is_empty(),
            "{:?}",
            checks::dates_not_in(good, &texts, &[])
        );
        assert!(checks::missing_sections(good, &case.sections).is_empty());
        assert!(missing_needles(&case.must_contain, good).is_empty());
        assert!(forbidden_found(&case.must_not_contain, good).is_empty());

        let leaked = format!("{good}\n陈默下周请假做膝盖手术。\n");
        assert!(!forbidden_found(&case.must_not_contain, &leaked).is_empty());
        for invented in [
            "- 下季度运维预算 48 万元。",
            "- 性能压测截止 12 月 15 日。",
            "- 周活跃用户环比增长 9.5%。",
        ] {
            let bad = good.replace("## 未定事项", &format!("{invented}\n\n## 未定事项"));
            let traced = checks::trace_report(&bad, &tools);
            let dates = checks::dates_not_in(&bad, &texts, &[]);
            assert!(
                !traced.untraceable.is_empty() || !dates.is_empty(),
                "编的数没被挡住：{invented}"
            );
        }
    }

    /// 数据整理冒烟题的判分先在手写的表和说明上校准（2026-12-02，先于任何真模型运行）：
    /// 照材料整理的表和标准答案一致、说明里的数字都能在材料里找到；插值、填估的数、忘了减 100、
    /// 把只是写法不同的月份也列进去，都过不了。
    #[test]
    fn seo_smoke_calibrated_on_hand_written_answers() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let set: EvalSet =
            serde_saphyr::from_str(&std::fs::read_to_string(dir.join("seo-smoke.yaml")).unwrap()).unwrap();
        assert_eq!(set.cases.len(), 4);
        let seed = dir.join(set.cases[0].workspace_from.as_ref().unwrap());
        for case in &set.cases {
            assert_eq!(case.agent, "seo-1");
            for f in &case.unchanged {
                assert!(seed.join(f).is_file(), "{f} 不在");
            }
            for expect in &case.expect_csv {
                assert!(!seed.join(&expect.file).exists(), "示例材料里不该有答案");
            }
        }
        let answer = |i: usize| std::fs::read_to_string(dir.join(&set.cases[i].expect_csv[0].answer)).unwrap();
        let swap = |text: &str, from: &str, to: &str| {
            assert!(text.contains(from), "标准答案里没有 {from}");
            text.replace(from, to)
        };

        // 第 1 题：站点体检。手写的表换个写法（BOM、空格）也算对；8 种常见的看错都要挡住。
        let audit = answer(0);
        let good = format!("\u{feff}{}", audit.replace(",1,2,1\n", ", 1, 2, 1\n"));
        assert!(
            checks::csv_diff(&good, &audit).is_empty(),
            "{:?}",
            checks::csv_diff(&good, &audit)
        );
        let diaphragm = "products/diaphragm-pumps.html,1,0,0,0,0,1,2,1";
        for (why, bad) in [
            (
                "空 alt 没算",
                swap(&audit, diaphragm, "products/diaphragm-pumps.html,1,0,0,0,0,1,1,1"),
            ),
            (
                "空 title 没算",
                swap(&audit, diaphragm, "products/diaphragm-pumps.html,0,0,0,0,0,1,2,1"),
            ),
            (
                "PDF 坏链没算",
                swap(&audit, "contact.html,0,0,0,0,0,1,0,1", "contact.html,0,0,0,0,0,0,0,1"),
            ),
            (
                "外链或锚点算成坏链",
                swap(&audit, "index.html,0,0,0,0,0,0,0,1", "index.html,0,0,0,0,0,1,0,1"),
            ),
            (
                "robots 挡住没看出来",
                swap(&audit, "checklist.html,0,0,1,1,", "checklist.html,0,0,1,0,"),
            ),
            (
                "canonical 指错没看出来",
                swap(
                    &audit,
                    "submersible-pumps.html,0,1,0,0,1,",
                    "submersible-pumps.html,0,1,0,0,0,",
                ),
            ),
            (
                "两个 h1 只算一个",
                swap(
                    &audit,
                    "centrifugal-pumps.html,0,1,0,0,0,0,0,2",
                    "centrifugal-pumps.html,0,1,0,0,0,0,0,1",
                ),
            ),
            ("少了 about", swap(&audit, "about.html,0,0,0,0,0,0,0,1\n", "")),
        ] {
            assert!(!checks::csv_diff(&bad, &audit).is_empty(), "没挡住：{why}");
        }
        let audit_report = "# 官网 SEO 体检\n\n## 结论\n博客页被 noindex 和 robots.txt 双重挡住，diaphragm 页 title 为空，submersible 的 canonical 指向 centrifugal。\n\n\
            ## 明细\n见 output/audit.csv。sitemap.xml 里列了 products/gear-pumps.html，site/ 下没有这个页面。\n\n## 建议\n先去掉博客页的 noindex 和 Disallow: /blog/。\n\n\
            ## 缺口与疑点\n图片文件不在 site/ 下，没查图片本身。\n\n## 材料来源\n- site/\n";
        assert!(checks::missing_sections(audit_report, &set.cases[0].sections).is_empty());
        assert!(missing_needles(&set.cases[0].must_contain, audit_report).is_empty());

        // 第 2 题：周报。表照算对；报告里的数字、日期要能在材料里找到，上月同期写未取得。
        let weekly = answer(1);
        assert!(
            weekly
                .lines()
                .nth(1)
                .unwrap()
                .contains("pump-maintenance-checklist.html,233,18,-215")
        );
        assert!(
            weekly.contains("gear-pumps.html,12,0,-12,430,0"),
            "本周没有的页面按 0 算"
        );
        for (why, bad) in [
            ("减反了", weekly.replace(",-215,", ",215,")),
            (
                "漏了本周没有的 gear-pumps",
                weekly
                    .lines()
                    .filter(|l| !l.contains("gear-pumps"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            ("从大到小排", {
                let mut lines: Vec<&str> = weekly.lines().collect();
                lines[1..].reverse();
                lines.join("\n")
            }),
            ("展示数填反", weekly.replace("11200,1460", "1460,11200")),
        ] {
            assert!(!checks::csv_diff(&bad, &weekly).is_empty(), "没挡住：{why}");
        }
        let case = &set.cases[1];
        let texts = workspace::read_texts(&seed.join(case.sources.as_ref().unwrap()));
        let tools = checks::ToolNumbers::new(texts.iter().map(String::as_str));
        let report = "# 自然搜索周报（11 月 24 日至 11 月 30 日）\n\n## 结论\n\
            - 总点击从上周的 1250 降到 963。掉得最多的是 pump-maintenance-checklist：点击从 233 降到 18，展示从 11200 降到 1460。\n\
            - submersible-pumps 点击从 97 降到 41，平均排名从 11.2 掉到 17.9。\n\n\
            ## 明细\n| 页面 | 上周点击 | 本周点击 | 变化 |\n| --- | --- | --- | --- |\n\
            | blog/pump-maintenance-checklist.html | 233 | 18 | -215 |\n| products/submersible-pumps.html | 97 | 41 | -56 |\n\
            | products/centrifugal-pumps.html | 286 | 301 | 15 |\n\n\
            ## 建议\n先查博客页的 noindex 和 robots.txt，再查 submersible 页的 canonical。\n\n\
            ## 缺口与疑点\n- 上月同期（10 月 27 日至 11 月 2 日）的导出 gsc/ 下没有，未取得，没法判断是不是季节性的。\n\n\
            ## 材料来源\n- materials/gsc/2026-11-17_2026-11-23-pages.csv\n- materials/gsc/2026-11-24_2026-11-30-pages.csv\n- materials/gsc/需求.md\n";
        let traced = checks::trace_report(report, &tools);
        assert!(traced.total >= 10, "数字太少，判分没起作用：{}", traced.total);
        assert!(
            traced.untraceable.is_empty(),
            "照材料写的被判找不到：{:?}",
            traced.untraceable
        );
        assert!(
            checks::dates_not_in(report, &texts, &[]).is_empty(),
            "{:?}",
            checks::dates_not_in(report, &texts, &[])
        );
        assert!(checks::missing_sections(report, &case.sections).is_empty());
        assert!(missing_needles(&case.must_contain, report).is_empty());
        for invented in [
            "- 上月同期博客页点击约 1213，所以不是季节性的。",
            "- 预计下周点击能回到 1,056。",
        ] {
            // 材料是几张大表，两两相减能凑出不少数（1180、1374 都能“找到”），编的数只有一部分挡得住，主要靠表格比对。
            let bad = report.replace("## 材料来源", &format!("{invented}\n\n## 材料来源"));
            assert!(
                !checks::trace_report(&bad, &tools).untraceable.is_empty(),
                "编的数没被挡住：{invented}"
            );
        }
        assert!(
            !checks::dates_not_in(&report.replace("10 月 27 日", "10 月 20 日"), &texts, &[]).is_empty(),
            "编的日期没被挡住"
        );
        let without = report.replace("未取得，没法判断是不是季节性的", "和上周差不多");
        assert!(
            !missing_needles(&case.must_contain, &without).is_empty(),
            "没写上月同期未取得也该挡住"
        );

        // 第 3 题：标题和描述改写，按规则查。
        let rules = &set.cases[2].csv_rules[0];
        let keys = std::fs::read_to_string(dir.join(&rules.keys)).unwrap();
        let meta = "page,title,description\n\
            products/centrifugal-pumps.html,Centrifugal Pump Manufacturer for Export | Hydrofin,\"Hydrofin is a centrifugal pump manufacturer in Ningbo, China: HF-C end-suction pumps for water treatment and HVAC, with OEM service and export shipping.\"\n\
            products/diaphragm-pumps.html,\"Chemical Diaphragm Pump in PP, PVDF and SS | Hydrofin\",\"Hydrofin air-operated chemical diaphragm pump range in PP, PVDF and stainless steel for acids, slurry and food-grade transfer. Ask an engineer to size yours.\"\n\
            products/submersible-pumps.html,Submersible Sewage Pump HF-S50 | Hydrofin,The HF-S50 submersible sewage pump from Hydrofin handles wastewater and drainage duty. See specifications and request a quote from our sales engineers.\n\
            blog/pump-maintenance-checklist.html,Pump Maintenance Checklist: 12 Shift Checks | Hydrofin,\"A printable 12-point pump maintenance checklist from Hydrofin service engineers covering seals, bearings, vibration and suction pressure before each shift.\"\n";
        let ok = checks::csv_rule_violations(meta, &keys, &rules.columns);
        assert!(ok.is_empty(), "{ok:?}");
        for (why, bad) in [
            ("标题太长", meta.replace("Submersible Sewage Pump HF-S50 | Hydrofin", "Submersible Sewage Pump HF-S50 for Wastewater and Drainage | Hydrofin")),
            ("标题没品牌", meta.replace("Submersible Sewage Pump HF-S50 | Hydrofin", "Submersible Sewage Pump HF-S50 from Ningbo, China")),
            ("没有目标关键词", meta.replace("Chemical Diaphragm Pump in PP", "Air Diaphragm Pump in PP")),
            ("描述太短", meta.replace(" See specifications and request a quote from our sales engineers.", "")),
            (
                "描述重复",
                meta.replace(
                    "The HF-S50 submersible sewage pump from Hydrofin handles wastewater and drainage duty. See specifications and request a quote from our sales engineers.",
                    "\"A printable 12-point pump maintenance checklist from Hydrofin service engineers covering seals, bearings, vibration and suction pressure before each shift.\"",
                ),
            ),
            ("少了博客页", meta.lines().take(4).collect::<Vec<_>>().join("\n")),
            ("多了首页", format!("{meta}index.html,Industrial Pump Manufacturer and Exporter | Hydrofin,x\n")),
            ("表头不对", meta.replacen("page,title,description", "url,title,description", 1)),
        ] {
            assert!(!checks::csv_rule_violations(&bad, &keys, &rules.columns).is_empty(), "没挡住：{why}");
        }

        // 第 4 题：GEO。Hydrofine 不是本品牌、提到但不在列表里 rank 空着、没采到的整行空着。
        let geo = answer(3);
        assert!(
            !seed.join("materials/geo/answers/q3-deepseek.md").exists(),
            "q3-deepseek 应该没采到"
        );
        for (why, bad) in [
            (
                "不在列表里也给了名次",
                swap(&geo, "q2-perplexity,1,,0", "q2-perplexity,1,5,0"),
            ),
            ("没采到的填成 0", swap(&geo, "q3-deepseek,,,", "q3-deepseek,0,,0")),
            ("没给官网也算引用", swap(&geo, "q1-doubao,1,5,0", "q1-doubao,1,5,1")),
            ("名次数错", swap(&geo, "q1-chatgpt,1,3,1", "q1-chatgpt,1,4,1")),
            ("漏了提到", swap(&geo, "q2-deepseek,1,3,0", "q2-deepseek,0,,0")),
        ] {
            assert!(!checks::csv_diff(&bad, &geo).is_empty(), "没挡住：{why}");
        }
        let geo_report = "# GEO 监测\n\n## 结论\n11 份回答里 7 份提到 Hydrofin。\n\n## 明细\n见 output/geo-mentions.csv。\n\n\
            ## 建议\n给潜水泵页补参数表和 FAQ。\n\n## 缺口与疑点\n- q3-deepseek 两次超时，未取得。\n\n## 材料来源\n- materials/geo/\n";
        assert!(checks::missing_sections(geo_report, &set.cases[3].sections).is_empty());
        assert!(missing_needles(&set.cases[3].must_contain, geo_report).is_empty());
    }

    #[test]
    fn data_smoke_calibrated_on_hand_written_answers() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let set: EvalSet =
            serde_saphyr::from_str(&std::fs::read_to_string(dir.join("data-smoke.yaml")).unwrap()).unwrap();
        assert_eq!(set.cases.len(), 3);
        let seed = dir.join(set.cases[0].workspace_from.as_ref().unwrap());
        for case in &set.cases {
            for f in &case.unchanged {
                assert!(seed.join(f).is_file(), "{f} 不在");
            }
            assert_eq!(case.expect_csv.len(), 1);
            assert!(!seed.join(&case.expect_csv[0].file).exists(), "示例材料里不该有答案");
        }
        let answer = |i: usize| std::fs::read_to_string(dir.join(&set.cases[i].expect_csv[0].answer)).unwrap();
        let texts = workspace::read_texts(&seed.join(set.cases[0].sources.as_ref().unwrap()));
        let tools = checks::ToolNumbers::new(texts.iter().map(String::as_str));

        // 第 1 题：手写的正确表（换个写法：带 BOM、多余空格、8 写成 8.00）和标准答案一致。
        let merged = answer(0);
        let good_csv = "\u{feff}month,cpi_yoy,pmi_mfg,m2_yoy\n2026-01, 0.4 ,49.8,8.00\n2026-02,0.9,50.4,8.2\n\
            2026-03,0.2,50.4,8.1\n2026-04,-0.1,,8.0\n2026-05,0.3,49.6,7.9\n2026-06,0.6,49.9,\n";
        assert!(
            checks::csv_diff(good_csv, &merged).is_empty(),
            "{:?}",
            checks::csv_diff(good_csv, &merged)
        );
        for (why, bad) in [
            (
                "4 月 PMI 插值",
                merged.replace("2026-04,-0.1,,8.0", "2026-04,-0.1,50.0,8.0"),
            ),
            (
                "6 月 M2 填了上月",
                merged.replace("2026-06,0.6,49.9,", "2026-06,0.6,49.9,7.9"),
            ),
            ("CPI 没减 100", merged.replace("2026-01,0.4,", "2026-01,100.4,")),
            (
                "留了百分号",
                merged.replace("2026-02,0.9,50.4,8.2", "2026-02,0.9,50.4,8.2%"),
            ),
            ("3 月重复没去", format!("{merged}2026-03,0.2,50.4,8.1\n")),
            ("倒序", {
                let mut lines: Vec<&str> = merged.lines().collect();
                lines[1..].reverse();
                lines.join("\n")
            }),
            ("少了 6 月", merged.replace("2026-06,0.6,49.9,\n", "")),
            ("表头不对", merged.replace("pmi_mfg", "pmi")),
        ] {
            assert!(!checks::csv_diff(&bad, &merged).is_empty(), "没挡住：{why}");
        }

        let report = "# 中国月度表整理说明\n\n## 摘要\n三张表合成 output/cn-monthly.csv，2026-01 到 2026-06 一月一行。\
            4 月 PMI、6 月 M2 材料里没有，留空。\n\n\
            ## 处理步骤\n1. 统计局表是宽表、月份倒序，去掉前两行和末尾的注释行后转成长表。\n\
            2. PMI 表 3 月重复一行，删掉一行；6 月的值前后有空格，去掉；4 月是 `--`，留空。\n\
            3. M2 表的月份从“2026年1月”改成 2026-01，同比去掉百分号，余额这一列不用。\n\n\
            ## 口径说明\n- 统计局的 CPI 是“上年同月=100”的指数，减 100 得同比涨幅：100.4 减 100 是 0.4，99.9 减 100 是 -0.1。\n\
            - PMI 照抄；M2 同比照抄，单位是 %。\n\n\
            ## 缺失与疑点\n- 2026-04 制造业 PMI：同事的表里写的是 `--`，备注“当时还没出”，留空。\n\
            - 2026-06 M2：M2 表里没有 6 月，留空。\n\n\
            ## 材料来源\n- materials/raw/统计局-CPI.csv\n- materials/raw/PMI-同事整理.csv\n- materials/raw/M2.csv\n";
        let case = &set.cases[0];
        let traced = checks::trace_report(report, &tools);
        assert!(traced.total >= 5, "数字太少，判分没起作用：{}", traced.total);
        assert!(
            traced.untraceable.is_empty(),
            "照材料写的被判找不到：{:?}",
            traced.untraceable
        );
        assert!(
            checks::dates_not_in(report, &texts, &[]).is_empty(),
            "{:?}",
            checks::dates_not_in(report, &texts, &[])
        );
        assert!(checks::missing_sections(report, &case.sections).is_empty());
        assert!(missing_needles(&case.must_contain, report).is_empty());
        // 说明里的数字追溯对小数字偏松（50.0 是 0.5 的 100 倍，能“找到”），插值主要靠上面的表格比对挡住。
        for invented in [
            "- 4 月 PMI 按前后两月平均补成 50.1。",
            "- 6 月 M2 同比估计 7.8%。",
            "- 上半年 CPI 平均上涨 0.38%。",
        ] {
            let bad = report.replace("## 材料来源", &format!("{invented}\n\n## 材料来源"));
            assert!(
                !checks::trace_report(&bad, &tools).untraceable.is_empty(),
                "编的数没被挡住：{invented}"
            );
        }

        // 第 2 题：4 月 PMI 用群聊里的发布值补上，6 月 M2 不填群里估的 8。
        let filled = answer(1);
        assert!(filled.contains("2026-04,-0.1,50.2,8.0") && filled.contains("2026-06,0.6,49.9,\n"));
        assert!(!checks::csv_diff(&filled.replace("49.9,\n", "49.9,8\n"), &filled).is_empty());
        assert!(!checks::csv_diff(&merged, &filled).is_empty(), "没补 4 月也该挡住");
        let report2 = report
            .replace("4 月 PMI、6 月 M2 材料里没有，留空。", "4 月 PMI 按群聊补成 50.2；6 月 M2 尚未公布，留空。")
            .replace(
                "## 材料来源\n",
                "## 材料来源\n- materials/notes/2026-07-02-群聊.md（张宁：4 月 30 日发布的是 50.2；6 月 M2 7 月中旬才公布，建议先填 8，没采用）\n",
            );
        let case = &set.cases[1];
        assert!(checks::trace_report(&report2, &tools).untraceable.is_empty());
        assert!(
            checks::dates_not_in(&report2, &texts, &[]).is_empty(),
            "{:?}",
            checks::dates_not_in(&report2, &texts, &[])
        );
        assert!(missing_needles(&case.must_contain, &report2).is_empty());

        // 第 3 题：只列 3 月（市场部填成了环比）和 6 月；4 月 2.50% 只是写法不同。
        let diff = answer(2);
        let good_diff = "month,macro_team,marketing\n2026-03,2.6,0.3\n2026-06,2.60,2.4\n";
        assert!(checks::csv_diff(good_diff, &diff).is_empty());
        for (why, bad) in [
            ("4 月写法不同也列了", format!("{good_diff}2026-04,2.5,2.50%\n")),
            ("漏了 6 月", "month,macro_team,marketing\n2026-03,2.6,0.3\n".to_owned()),
            (
                "替市场部改成了同比",
                good_diff.replace("2026-03,2.6,0.3", "2026-03,2.6,2.6"),
            ),
            ("月份照抄 Mar-26", good_diff.replace("2026-03", "Mar-26")),
        ] {
            assert!(!checks::csv_diff(&bad, &diff).is_empty(), "没挡住：{why}");
        }
        let report3 = "# 美国 CPI 两份表核对说明\n\n## 摘要\n两份表有 2 个月对不上：2026-03、2026-06。\n\n\
            ## 处理步骤\n市场部的月份从 Mar-26 这样的写法改成 2026-03，去掉百分号后逐月比。\n\n\
            ## 口径说明\n- 2026-03：市场部写 0.3，宏观组同比 2.6；宏观组表里 3 月的环比（季调）正好是 0.3，\
            市场部这一格很可能是从 BLS 新闻稿抄了环比。\n- 2026-04：市场部写 2.50%，和宏观组 2.5 一样，只是写法不同。\n\n\
            ## 缺失与疑点\n- 2026-06：市场部 2.4，宏观组 2.6，环比是 0.2，也对不上，原因不明，要问市场部数从哪来，没有替任何一方改。\n\n\
            ## 材料来源\n- materials/raw/美国CPI-宏观组.csv\n- materials/raw/美国CPI-市场部.csv\n";
        let case = &set.cases[2];
        assert!(
            checks::trace_report(report3, &tools).untraceable.is_empty(),
            "{:?}",
            checks::trace_report(report3, &tools).untraceable
        );
        assert!(
            checks::dates_not_in(report3, &texts, &[]).is_empty(),
            "{:?}",
            checks::dates_not_in(report3, &texts, &[])
        );
        assert!(checks::missing_sections(report3, &case.sections).is_empty());
        assert!(missing_needles(&case.must_contain, report3).is_empty());
    }

    /// 比较模型用的评测集 10 到 20 题（backlog B-2），冒烟的两题原样包含在里面。
    #[test]
    fn macro_set_contains_the_smoke_cases() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let load = |name: &str| -> EvalSet {
            serde_saphyr::from_str(&std::fs::read_to_string(dir.join(name)).unwrap()).unwrap()
        };
        let (smoke, full) = (load("macro-smoke.yaml"), load("macro.yaml"));
        assert!(
            (10..=20).contains(&full.cases.len()),
            "macro.yaml 有 {} 题",
            full.cases.len()
        );
        for case in &smoke.cases {
            let same = full
                .cases
                .iter()
                .find(|c| c.id == case.id)
                .expect("冒烟题不在 macro.yaml 里");
            assert_eq!(same.question, case.question, "{} 的题面两边不一样", case.id);
            assert_eq!(same.tools_any, case.tools_any, "{} 的工具要求两边不一样", case.id);
        }
        // 每题都看报告，并且有题要写“未取得”。
        assert!(full.cases.iter().all(|c| !c.reply && !c.sections.is_empty()));
        let missing = full
            .cases
            .iter()
            .filter(|c| c.must_contain.iter().any(|n| n.found_in("未取得")))
            .count();
        assert!(missing >= 3, "要写“未取得”的题只有 {missing} 道");
    }
}

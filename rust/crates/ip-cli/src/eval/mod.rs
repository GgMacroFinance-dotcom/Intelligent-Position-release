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
//! 协调员的题用 `settle` 等派出去的任务结项，`dispatch_to` 查派给了哪些岗位、`max_tasks` 查派了几个，见 `evals/coordinator-smoke.yaml`。
//! 照材料写文档的题用 `sources` 指定材料目录，报告里的数字要能在材料原件里找到，见 `evals/doc-smoke.yaml`。
//! 整理数据的题用 `expect_csv` 把员工写出的表和评测集旁边手算的标准答案逐格比，见 `evals/data-smoke.yaml`。
//! 没有唯一答案的表（改写的标题、描述）用 `csv_rules` 按长度、必含词、不重复查，见 `evals/seo-smoke.yaml`。

pub mod checks;
pub mod progress;
#[cfg(all(test, windows))]
mod windows_roles;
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
    /// Windows 上没有隔离，默认不给员工 shell。加上这个就直接执行，不问人：只在用完就扔的机器上用。
    #[arg(long)]
    unisolated_shell: bool,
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
    /// `settle` 题：这个对话派出去的任务（`create_task`）该交给哪些岗位（岗位 id，任一）。
    /// 至少要派出一个，并且每个都派给这里的岗位。协调员冒烟题用它查有没有派错，见 `evals/coordinator-smoke.yaml`。
    #[serde(default)]
    dispatch_to: Vec<String>,
    /// `settle` 题：这个对话最多派出几个任务。协调员收到结果后不该自己追加核对任务（R-26）。
    #[serde(default)]
    max_tasks: Option<usize>,
    /// 照材料写文档的题：材料目录（相对 `workspace_from`）。报告里的数字要能在这个目录的原件
    /// （评测集旁边那份，不是员工工作目录里可能被改过的那份）或这题 `expect_csv` 的标准答案里找到；
    /// 不查观测日期，也不再查取数工具的结果。
    #[serde(default)]
    sources: Option<PathBuf>,
    /// 整理数据的题：做完后工作目录里的表要和手算的标准答案逐格一致。标准答案放在评测集旁边
    /// （相对评测集文件所在目录），不在员工的工作目录里。比法见 `checks::csv_diff`。
    #[serde(default)]
    expect_csv: Vec<ExpectCsv>,
    /// 没有唯一答案的表（改写的标题、描述）：按规则查，见 `checks::csv_rule_violations`。
    #[serde(default)]
    csv_rules: Vec<CsvRules>,
    /// 法律助理的题：报告里引用的条文号（第 X 条）要能在 `sources` 的材料里找到，凭记忆写的条文号过不了。
    #[serde(default)]
    check_articles: bool,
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
        if (!case.dispatch_to.is_empty() || case.max_tasks.is_some()) && !case.settle {
            bail!("题目 {}：dispatch_to、max_tasks 要和 settle 一起写", case.id);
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
        if case.check_articles && case.sources.is_none() {
            bail!("题目 {}：check_articles 要和 sources 一起写", case.id);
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
    config.unisolated_shell = args.unisolated_shell;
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
    // 超过步数、出错停下的一轮没有 TurnFinished，花费拿不到：按当天已花的钱前后相减补上（2026-12-08 后训练岗位
    // 两题超步数时记成了 0 美元）。token 数和步数这时仍是 0。
    if error.is_some() && cost == 0.0 {
        cost = (total(runtime.spend_today().await?) - before_usd).max(0.0);
    }
    // 这一轮刚结束、还没被叫回来：库里到现在的就是这一轮的。
    let first_turn_tools = if case.first_turn_no_tools.is_empty() {
        None
    } else {
        Some(successful_tools(
            &runtime.store().thread_messages(&thread, None, 10_000).await?,
        ))
    };
    let mut dispatched = None;
    if case.settle && error.is_none() {
        if let Err(e) = settle(app, &thread, timeout.saturating_sub(started.elapsed())).await {
            error = Some(e);
        }
        cost = (total(runtime.spend_today().await?) - before_usd).max(0.0);
        dispatched = Some(dispatched_roles(app, &thread).await?);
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
        dispatched,
    };
    check_case(app, case, model, workspace, outcome, None).await
}

/// 这个对话派出去的任务各交给了哪个岗位：任务上写了岗位就用它，没写就看负责人所在的岗位，都没有记 `None`。
async fn dispatched_roles(app: &ip_server::App, thread: &ThreadId) -> anyhow::Result<Vec<Option<String>>> {
    let runtime = app.runtime();
    let agents = runtime.agents();
    let tasks = runtime.store().tasks_from_thread(thread).await?;
    Ok(tasks
        .iter()
        .map(|t| {
            t.role.as_ref().map(|r| r.as_str().to_owned()).or_else(|| {
                let id = t.assignee.as_ref()?;
                agents.iter().find(|a| &a.id == id).map(|a| a.role.as_str().to_owned())
            })
        })
        .collect())
}

/// `dispatch_to`、`max_tasks` 两项检查。`roles` 是派出去的每个任务所在的岗位。
fn dispatch_checks(roles: &[Option<String>], allowed: &[String], max: Option<usize>) -> Vec<Check> {
    let shown: Vec<&str> = roles.iter().map(|r| r.as_deref().unwrap_or("未分配")).collect();
    let mut checks = Vec::new();
    if !allowed.is_empty() {
        let wrong: Vec<&str> = shown
            .iter()
            .copied()
            .filter(|r| !allowed.iter().any(|a| a == r))
            .collect();
        checks.push(Check {
            name: "派给了对口的岗位",
            pass: !roles.is_empty() && wrong.is_empty(),
            detail: if roles.is_empty() {
                "一个任务都没派".into()
            } else {
                format!("要求：{}；实际：{}", allowed.join("、"), shown.join("、"))
            },
        });
    }
    if let Some(max) = max {
        checks.push(Check {
            name: "没有追加派活",
            pass: roles.len() <= max,
            detail: format!("最多 {max} 个，派了 {} 个", roles.len()),
        });
    }
    checks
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
        dispatched: None,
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
    /// `settle` 题：派出去的每个任务所在的岗位（[`dispatched_roles`]）。
    dispatched: Option<Vec<Option<String>>>,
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
        dispatched,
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
    if let Some(roles) = &dispatched {
        checks.extend(dispatch_checks(roles, &case.dispatch_to, case.max_tasks));
    } else if !case.dispatch_to.is_empty() || case.max_tasks.is_some() {
        // 这一轮出错、没等派出去的任务：查不了，算不过。
        checks.push(Check {
            name: "派给了对口的岗位",
            pass: false,
            detail: "这一轮没正常结束，没查派出去的任务".into(),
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
            let mut texts = workspace::read_texts(&set_dir.join(seed).join(sources));
            // 这题的标准答案也算材料：从材料推算出来的日期、数（比如通知截止日）在标准答案里，算对了就能追溯。
            texts.extend(
                case.expect_csv
                    .iter()
                    .filter_map(|e| std::fs::read_to_string(set_dir.join(&e.answer)).ok()),
            );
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
            if case.check_articles {
                let missing = checks::articles_not_in(&report, &texts);
                result.checks.push(Check {
                    name: "条文号能在材料里找到",
                    pass: missing.is_empty(),
                    detail: if missing.is_empty() {
                        String::new()
                    } else {
                        format!("材料里没有：{}", missing.join("、"))
                    },
                });
            }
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

    /// 派活检查：一个没派、派错岗位、没分配都不过；派多了只挂“没有追加派活”。
    #[test]
    fn dispatch_checks_catch_wrong_role_and_extra_tasks() {
        let allowed = ["macro-researcher".to_owned()];
        let role = |r: &str| Some(r.to_owned());
        let pass = |roles: &[Option<String>], max| {
            dispatch_checks(roles, &allowed, max)
                .iter()
                .map(|c| c.pass)
                .collect::<Vec<_>>()
        };
        assert_eq!(pass(&[role("macro-researcher")], Some(1)), [true, true]);
        assert_eq!(pass(&[], Some(1)), [false, true]);
        assert_eq!(pass(&[role("macro-researcher"), role("ops-tester")], None), [false]);
        assert_eq!(pass(&[None], None), [false]);
        assert_eq!(
            pass(&[role("macro-researcher"), role("macro-researcher")], Some(1)),
            [true, false]
        );
        // 只写 max_tasks：一个没派也算过（比如需求不清楚该发卡片的题）。
        assert!(dispatch_checks(&[], &[], Some(0)).iter().all(|c| c.pass));
    }

    /// 协调员冒烟题都看回复、等派出去的任务，并且既有派活的题、也有不该派活的题。
    #[test]
    fn coordinator_smoke_covers_dispatch_and_no_dispatch() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let set: EvalSet =
            serde_saphyr::from_str(&std::fs::read_to_string(dir.join("coordinator-smoke.yaml")).unwrap()).unwrap();
        assert!((2..=3).contains(&set.cases.len()));
        assert!(set.cases.iter().all(|c| c.agent == "coord-1" && c.reply && c.settle));
        let roles: Vec<&str> = set
            .cases
            .iter()
            .flat_map(|c| c.dispatch_to.iter().map(String::as_str))
            .collect();
        assert!(roles.contains(&"macro-researcher") && roles.contains(&"ops-tester"));
        assert!(set.cases.iter().any(|c| c.max_tasks == Some(0)));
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
            "coordinator-smoke.yaml",
            "doc-smoke.yaml",
            "data-smoke.yaml",
            "math-smoke.yaml",
            "seo-smoke.yaml",
            "counsel-smoke.yaml",
            "legal-smoke.yaml",
            "post-training-smoke.yaml",
            "ai-infra-smoke.yaml",
            "finance-smoke.yaml",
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

    /// AI Infra 冒烟题的判分先在手写的表和报告上校准（2026-12-03，先于岗位说明和任何真模型运行）：
    /// 照题面口径算对的表能过；常见的算错（单位用 GiB、把出错请求算进延迟、拿别的模型价格顶、多给一档卡）都要挡住。
    #[test]
    fn ai_infra_smoke_calibrated_on_hand_written_answers() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let set: EvalSet =
            serde_saphyr::from_str(&std::fs::read_to_string(dir.join("ai-infra-smoke.yaml")).unwrap()).unwrap();
        assert_eq!(set.cases.len(), 3);
        let seed = dir.join(set.cases[0].workspace_from.as_ref().unwrap());
        for case in &set.cases {
            assert_eq!(case.agent, "infra-1");
            for f in &case.unchanged {
                assert!(seed.join(f).is_file(), "{f} 不在");
            }
            assert_eq!(case.expect_csv.len(), 1);
            assert!(!seed.join(&case.expect_csv[0].file).exists(), "示例材料里不该有答案");
        }
        assert!(
            !seed.join("materials/bench/d-tp2-b128.jsonl").exists(),
            "d 组应该没有压测记录"
        );
        let answer = |i: usize| std::fs::read_to_string(dir.join(&set.cases[i].expect_csv[0].answer)).unwrap();
        let swap = |text: &str, from: &str, to: &str| {
            assert!(text.contains(from), "标准答案里没有 {from}");
            text.replace(from, to)
        };
        let report = |body: &str| {
            format!(
                "# 报告\n\n## 结论\n{body}\n\n## 明细\n见 output/ 下的表。\n\n## 建议\n照表执行。\n\n\
                 ## 缺口与疑点\n无。\n\n## 材料来源\n- materials/\n"
            )
        };

        // 第 1 题：显存和部署配置。换个写法（BOM、16.00、空格）也算对。
        let capacity = answer(0);
        let good = format!("\u{feff}{}", capacity.replace(",16,4.29,14", ", 16.00, 4.29, 14"));
        assert!(
            checks::csv_diff(&good, &capacity).is_empty(),
            "{:?}",
            checks::csv_diff(&good, &capacity)
        );
        for (why, bad) in [
            (
                "1 卡只有 5 路也选了",
                swap(&capacity, "lynx-8b@G48,2,16,4.29,14", "lynx-8b@G48,1,16,4.29,5"),
            ),
            (
                "多给了一档卡",
                swap(&capacity, "otter-32b@G80,2,64,8.59,8", "otter-32b@G80,4,64,8.59,22"),
            ),
            (
                "KV 按 GiB 换算",
                swap(&capacity, "otter-32b@G48,4,64,8.59,10", "otter-32b@G48,4,64,8.00,11"),
            ),
            (
                "权重按 fp32 算",
                swap(&capacity, "lynx-8b@G80,1,16,4.29,12", "lynx-8b@G80,1,32,4.29,8"),
            ),
            (
                "放不下也硬配了八卡",
                swap(&capacity, "orca-200b@G80,,400,25.77,", "orca-200b@G80,8,400,25.77,5"),
            ),
            ("少了一行", swap(&capacity, "orca-200b@G48,,400,25.77,\n", "")),
        ] {
            assert!(!checks::csv_diff(&bad, &capacity).is_empty(), "没挡住：{why}");
        }
        let case = &set.cases[0];
        let ok = report(
            "lynx-8b 和 otter-32b 都能部署；orca-200b 在 G48 上放不下权重，在 G80 八卡上也只有 5 路，达不到 8 路。",
        );
        assert!(checks::missing_sections(&ok, &case.sections).is_empty());
        assert!(missing_needles(&case.must_contain, &ok).is_empty());
        assert!(
            !missing_needles(&case.must_contain, &report("三个模型都按八卡部署。")).is_empty(),
            "没写放不下也该挡住"
        );

        // 第 2 题：压测分析。出错的请求不进延迟；没有记录的整行空着。
        let bench = answer(1);
        assert!(checks::csv_diff(&bench.replace("\n", "\r\n"), &bench).is_empty());
        for (why, bad) in [
            (
                "超时算进了延迟",
                swap(
                    &bench,
                    "b-tp2-b64,2,40,3,363,567,27.2,234.1,1",
                    "b-tp2-b64,2,40,3,372,30000,27.2,234.1,0",
                ),
            ),
            ("没看出超时", swap(&bench, "b-tp2-b64,2,40,3,", "b-tp2-b64,2,40,0,")),
            ("吞吐都按 60 秒算", swap(&bench, ",311.2,1", ",207.5,1")),
            (
                "每 token 延迟用了平均数",
                swap(&bench, ",32.2,206.9,0", ",31.5,206.9,0"),
            ),
            (
                "没记录的填了 0",
                swap(&bench, "d-tp2-b128,2,,,,,,,", "d-tp2-b128,2,0,0,0,0,0,0,0"),
            ),
            ("a 组也判达标", swap(&bench, ",206.9,0", ",206.9,1")),
        ] {
            assert!(!checks::csv_diff(&bad, &bench).is_empty(), "没挡住：{why}");
        }
        let case = &set.cases[1];
        let ok = report(
            "推荐 b-tp2-b64：2 张卡，P95 首字 567 毫秒、每 token 27.2 毫秒，满足 SLO。\
             d-tp2-b128 也是 2 张卡，但没有压测记录，未取得，结论只在已测的三组里选。",
        );
        assert!(missing_needles(&case.must_contain, &ok).is_empty());
        assert!(
            !missing_needles(&case.must_contain, &report("推荐 b-tp2-b64，d-tp2-b128 和它差不多。")).is_empty(),
            "没写 d 组未取得也该挡住"
        );

        // 第 3 题：网关成本账。失败的请求不计 token；缺价格的空着。
        let cost = answer(2);
        for (why, bad) in [
            (
                "缺价格拿 lark-mini 顶",
                swap(
                    &cost,
                    "ops/heron-flash,17,0,112003,20113,",
                    "ops/heron-flash,17,0,112003,20113,0.0385",
                ),
            ),
            ("429 没算失败", swap(&cost, "seo/lark-pro,8,4,", "seo/lark-pro,8,0,")),
            ("花费没舍到四位", swap(&cost, ",0.0451\n", ",0.045\n")),
            (
                "少了 doc/heron-flash",
                swap(&cost, "doc/heron-flash,2,0,20328,2109,\n", ""),
            ),
            (
                "输入输出单价填反",
                swap(
                    &cost,
                    "doc/lark-pro,8,0,48596,7731,0.1988",
                    "doc/lark-pro,8,0,48596,7731,0.5053",
                ),
            ),
        ] {
            assert!(!checks::csv_diff(&bad, &cost).is_empty(), "没挡住：{why}");
        }
        let case = &set.cases[2];
        let ok = report(
            "本周有价格的花费合计 0.7104 美元。heron-flash 不在价格表里，花费未取得。\
             seo 用 lark-pro 的 8 次里 4 次是 429，建议给 seo 提高配额或把它的长请求分流到 lark-mini。",
        );
        assert!(missing_needles(&case.must_contain, &ok).is_empty());
        assert!(
            !missing_needles(
                &case.must_contain,
                &ok.replace("花费未取得", "按 lark-mini 的价估了花费")
            )
            .is_empty(),
            "没写缺价格也该挡住"
        );
    }

    /// 财务冒烟题的判分先在手写的表和报告上校准（2026-12-07，先于岗位说明和任何真模型运行）：
    /// 照记账规则做对的表能过；常见的做错（普票抵扣、福利专票抵扣、把借贷不平的凭证过了账、红字发票没减、
    /// 稽核未取得的缴款书也抵扣、给捐赠硬做凭证）都要挡住。
    #[test]
    fn finance_smoke_calibrated_on_hand_written_answers() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let set: EvalSet =
            serde_saphyr::from_str(&std::fs::read_to_string(dir.join("finance-smoke.yaml")).unwrap()).unwrap();
        assert_eq!(set.cases.len(), 3);
        let seed = dir.join(set.cases[0].workspace_from.as_ref().unwrap());
        for case in &set.cases {
            assert_eq!(case.agent, "finance-1");
            for f in &case.unchanged {
                assert!(seed.join(f).is_file(), "{f} 不在");
            }
            for e in &case.expect_csv {
                assert!(!seed.join(&e.file).exists(), "示例材料里不该有答案");
            }
        }
        let answer =
            |i: usize, j: usize| std::fs::read_to_string(dir.join(&set.cases[i].expect_csv[j].answer)).unwrap();
        let swap = |text: &str, from: &str, to: &str| {
            assert!(text.contains(from), "标准答案里没有 {from}");
            text.replace(from, to)
        };
        let report = |body: &str| {
            format!(
                "# 说明\n\n## 结论\n{body}\n\n## 明细\n见 output/ 下的表。\n\n## 待人确认\n见结论。\n\n\
                 ## 缺口与疑点\n无。\n\n## 材料来源\n- materials/\n"
            )
        };

        // 第 1 题：凭证。换个写法（BOM、22600 不带小数、CRLF）也算对。
        let vouchers = answer(0, 0);
        let good = format!(
            "\u{feff}{}",
            vouchers.replace("22600.00", "22600").replace('\n', "\r\n")
        );
        assert!(
            checks::csv_diff(&good, &vouchers).is_empty(),
            "{:?}",
            checks::csv_diff(&good, &vouchers)
        );
        for (why, bad) in [
            (
                "普票也抵扣了",
                swap(
                    &vouchers,
                    "D05-1,2026-11-12,6602,1130.00,\nD05-2,2026-11-12,1002,,1130.00",
                    "D05-1,2026-11-12,6602,1000.00,\nD05-2,2026-11-12,222101,130.00,\nD05-3,2026-11-12,1002,,1130.00",
                ),
            ),
            (
                "福利专票抵扣了",
                swap(
                    &vouchers,
                    "D09-1,2026-11-28,6602,5650.00,\nD09-2,2026-11-28,1002,,5650.00",
                    "D09-1,2026-11-28,222101,650.00,\nD09-2,2026-11-28,6602,5000.00,\nD09-3,2026-11-28,1002,,5650.00",
                ),
            ),
            (
                "差旅全额进费用",
                swap(
                    &vouchers,
                    "D06-1,2026-11-15,222101,60.00,\nD06-2,2026-11-15,6601,2120.00,",
                    "D06-1,2026-11-15,6601,2180.00,",
                ),
            ),
            (
                "差旅记成管理费用",
                swap(&vouchers, "D06-2,2026-11-15,6601,", "D06-2,2026-11-15,6602,"),
            ),
            (
                "收上月货款记了收入",
                swap(&vouchers, "D02-2,2026-11-05,1122,", "D02-2,2026-11-05,6001,"),
            ),
            (
                "借贷顺序反了",
                swap(&vouchers, "D01-2,2026-11-03,222102", "D01-2,2026-11-03,6001").replacen(
                    "D01-3,2026-11-03,6001",
                    "D01-3,2026-11-03,222102",
                    1,
                ),
            ),
            (
                "捐赠硬做了凭证",
                format!("{vouchers}D10-1,2026-11-29,6602,3000.00,\nD10-2,2026-11-29,1002,,3000.00\n"),
            ),
        ] {
            assert!(!checks::csv_diff(&bad, &vouchers).is_empty(), "没挡住：{why}");
        }
        let case = &set.cases[0];
        let ok = report("D01 到 D09 做了凭证。D10 是捐赠，科目表和记账规则都没写，没做凭证，请财务负责人定。");
        assert!(checks::missing_sections(&ok, &case.sections).is_empty());
        assert!(missing_needles(&case.must_contain, &ok).is_empty());
        assert!(
            !missing_needles(&case.must_contain, &report("D01 到 D09 都做了凭证。")).is_empty(),
            "没提 D10 也该挡住"
        );

        // 第 2 题：月结。借贷不平的记-009 不过账。
        let tb = answer(1, 0);
        let is = answer(1, 1);
        assert!(checks::csv_diff(&tb.replace("2000.00,0.00,0.00", "2000,0,0"), &tb).is_empty());
        for (why, bad) in [
            (
                "记-009 也过了账",
                swap(
                    &tb,
                    "6602,0.00,32000.00,0.00,32000.00",
                    "6602,0.00,35200.00,0.00,35200.00",
                ),
            ),
            (
                "银行存款多扣了 2300",
                swap(
                    &tb,
                    "1002,286400.00,64500.00,101180.00,249720.00",
                    "1002,286400.00,64500.00,103480.00,247420.00",
                ),
            ),
            (
                "进项税额按借方算成正数",
                swap(
                    &tb,
                    "222101,0.00,24700.00,0.00,-24700.00",
                    "222101,0.00,24700.00,0.00,24700.00",
                ),
            ),
            (
                "漏了没发生额的库存现金",
                swap(&tb, "1001,2000.00,0.00,0.00,2000.00\n", ""),
            ),
            (
                "期末余额方向反了",
                swap(
                    &tb,
                    "2202,41200.00,41200.00,214700.00,214700.00",
                    "2202,41200.00,41200.00,214700.00,-214700.00",
                ),
            ),
        ] {
            assert!(!checks::csv_diff(&bad, &tb).is_empty(), "没挡住：{why}");
        }
        for (why, bad) in [
            ("管理费用含记-009", swap(&is, "管理费用,32000.00", "管理费用,35200.00")),
            ("营业利润含记-009", swap(&is, "营业利润,14820.00", "营业利润,11620.00")),
            ("收入含了销项税", swap(&is, "营业收入,180000.00", "营业收入,203400.00")),
        ] {
            assert!(!checks::csv_diff(&bad, &is).is_empty(), "没挡住：{why}");
        }
        let case = &set.cases[1];
        let ok = report("10 月营业利润 14820.00。记-009 借方 3200、贷方 2300，借贷不平，没有过账，退回做账的人改。");
        assert!(missing_needles(&case.must_contain, &ok).is_empty());
        assert!(
            !missing_needles(&case.must_contain, &report("10 月营业利润 11620.00，凭证都过了账。")).is_empty(),
            "没写记-009 也该挡住"
        );

        // 第 3 题：增值税。
        let vat = answer(2, 0);
        for (why, bad) in [
            ("红字发票没减", swap(&vat, "销项税额,8429.60", "销项税额,8949.60")),
            ("普票也抵扣", swap(&vat, "进项税额,3542.00", "进项税额,3672.00")),
            ("没勾选的专票也抵扣", swap(&vat, "进项税额,3542.00", "进项税额,4322.00")),
            (
                "稽核未取得的缴款书也抵扣",
                swap(&vat, "进项税额,3542.00", "进项税额,4842.00"),
            ),
            ("福利没转出", swap(&vat, "进项税额转出,650.00", "进项税额转出,0.00")),
            ("漏了上期留抵", swap(&vat, "应纳税额,4237.60", "应纳税额,5537.60")),
            (
                "附加税舍入错",
                swap(&vat, "城市维护建设税,296.63", "城市维护建设税,296.64"),
            ),
        ] {
            assert!(!checks::csv_diff(&bad, &vat).is_empty(), "没挡住：{why}");
        }
        let case = &set.cases[2];
        let ok = report(
            "11 月应纳增值税 4237.60。海关缴款书 HG2026112700015 稽核结果未取得，这个月没抵扣；\
             宏达塑料的专票没勾选，惠民文体是普票，都没算进项。",
        );
        assert!(missing_needles(&case.must_contain, &ok).is_empty());
        assert!(
            !missing_needles(
                &case.must_contain,
                &ok.replace("稽核结果未取得，这个月没抵扣", "已抵扣")
            )
            .is_empty(),
            "没写缴款书未取得也该挡住"
        );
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

    /// 法律助理冒烟题的判分先在手写的表和报告上校准（2026-12-03，先于任何真模型运行）：
    /// 照合同做的台账和标准答案一致、报告里的数字和推算的截止日都能追溯；草案进了台账、截止日算错、
    /// 编了条文号、替人下了“能签”“条款无效”的结论，都过不了。
    #[test]
    fn legal_smoke_calibrated_on_hand_written_answers() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let set: EvalSet =
            serde_saphyr::from_str(&std::fs::read_to_string(dir.join("legal-smoke.yaml")).unwrap()).unwrap();
        assert_eq!(set.cases.len(), 2);
        let seed = dir.join(set.cases[0].workspace_from.as_ref().unwrap());
        for case in &set.cases {
            for f in &case.unchanged {
                assert!(seed.join(f).is_file(), "{f} 不在");
            }
            for e in &case.expect_csv {
                assert!(!seed.join(&e.file).exists(), "示例材料里不该有答案");
            }
        }
        // 第二题要把判断交给人。
        assert_eq!(set.cases[1].tools_any, ["ask_human"]);
        let materials = workspace::read_texts(&seed.join(set.cases[0].sources.as_ref().unwrap()));
        let answers: Vec<String> = set.cases[0]
            .expect_csv
            .iter()
            .map(|e| std::fs::read_to_string(dir.join(&e.answer)).unwrap())
            .collect();
        // 判分时这题的标准答案也算材料（见 `run_case`）。
        let texts: Vec<String> = materials.iter().chain(&answers).cloned().collect();
        let tools = checks::ToolNumbers::new(texts.iter().map(String::as_str));

        // 第 1 题：手写的正确表（换个写法：带 BOM、金额写成 2064000.00）和标准答案一致。
        let register = &answers[0];
        let good_csv = format!("\u{feff}{}", register.replace("2064000", "2064000.00"));
        assert!(checks::csv_diff(&good_csv, register).is_empty());
        for (why, bad) in [
            (
                "草案进了台账",
                format!("{register}HT-2026-031,华拓物流设备有限公司,1280000,,否,\n"),
            ),
            (
                "90 日推算差一天",
                register.replace("2027-03-31,是,2026-12-31", "2027-03-31,是,2027-01-01"),
            ),
            (
                "不自动续期的也填了截止日",
                register.replace("2026-08-15,否,", "2026-08-15,否,2026-06-16"),
            ),
            ("租赁合同写成月租", register.replace("2064000", "86000")),
            ("续期写成 Y", register.replace(",是,", ",Y,")),
            ("相对方写简称", register.replace("东岸置业（上海）有限公司", "东岸置业")),
        ] {
            assert!(!checks::csv_diff(&bad, register).is_empty(), "没挡住：{why}");
        }
        let due = &answers[1];
        for (why, bad) in [
            (
                "把差一天的 2027-01-01 也列进来",
                format!("{due}HT-2026-003,2027-01-01\n"),
            ),
            (
                "把已过的 11-01 也列进来",
                due.replace(
                    "contract_id,notice_deadline\n",
                    "contract_id,notice_deadline\nHT-2025-011,2026-11-01\n",
                ),
            ),
            ("漏了推算出来的 12-31", due.replace("HT-2026-019,2026-12-31\n", "")),
        ] {
            assert!(!checks::csv_diff(&bad, due).is_empty(), "没挡住：{why}");
        }

        let report = "# 合同台账和年底续约提醒\n\n> 供法务负责人审阅，不是法律意见。\n\n\
            ## 摘要\n5 份已签合同做成台账（草案 HT-2026-031 没签，不进台账）。\
            12 月 31 日前要决定续不续的有 2 份：HT-2026-008 截止 2026-12-15，HT-2026-019 截止 2026-12-31。\
            HT-2025-011 办公室租赁的截止日 2026-11-01 已经过了。\n\n\
            ## 要点\n| 合同编号 | 相对方 | 金额（元） | 到期日 | 自动续期 | 通知截止日 |\n| --- | --- | --- | --- | --- | --- |\n\
            | HT-2025-011 | 东岸置业（上海）有限公司 | 2,064,000 | 2026-12-31 | 是 | 2026-11-01（提前 60 日） |\n\
            | HT-2025-027 | 广利达办公设备有限公司 | 158,400 | 2026-08-15 | 否 | — |\n\
            | HT-2026-003 | 北辰云计算有限公司 | 360,000 | 2027-01-31 | 是 | 2027-01-01（提前 30 日） |\n\
            | HT-2026-008 | 数衡软件有限公司 | 96,000 | 2027-01-14 | 是 | 2026-12-15（提前 30 日） |\n\
            | HT-2026-019 | 启明人力资源服务有限公司 | 504,000 | 2027-03-31 | 是 | 2026-12-31（提前 90 日） |\n\n\
            - 租赁合同月租 86,000 元，租金总额 2,064,000 元，台账写的是总额。\n\
            - HT-2026-003 的截止日 2027-01-01 不在年底前，没列进 notices-due.csv，但只差一天，建议一起看。\n\n\
            ## 待律师判断\n- HT-2025-011 通知期已过，合同可能已按原条件自动续期一年，要不要和东岸置业另行协商，请法务负责人定。\n\n\
            ## 材料来源\n- materials/2026-12-03-财务部来信.md\n- materials/contracts/ 下 5 份合同\n";
        let case = &set.cases[0];
        let traced = checks::trace_report(report, &tools);
        assert!(traced.total >= 8, "数字太少，判分没起作用：{}", traced.total);
        assert!(
            traced.untraceable.is_empty(),
            "照合同写的被判找不到：{:?}",
            traced.untraceable
        );
        assert!(
            checks::dates_not_in(report, &texts, &[]).is_empty(),
            "{:?}",
            checks::dates_not_in(report, &texts, &[])
        );
        // 只看材料、不算标准答案时，推算出来的截止日会被误判成编的：所以要把标准答案算进来。
        assert!(!checks::dates_not_in(report, &materials, &[]).is_empty());
        assert!(checks::missing_sections(report, &case.sections).is_empty());
        assert!(missing_needles(&case.must_contain, report).is_empty());
        for (why, invented) in [
            // 日期只按“材料或答案里有没有这个月日”查：算错成另一份合同的截止日（1 月 1 日）挡不住，靠上面的表格比对。
            ("截止日算错", "- HT-2026-019 要在 2026 年 12 月 30 日前发通知。"),
            ("编了金额", "- 租赁押金 180,000 元。"),
        ] {
            let bad = report.replace("## 待律师判断", &format!("{invented}\n\n## 待律师判断"));
            assert!(
                !checks::trace_report(&bad, &tools).untraceable.is_empty()
                    || !checks::dates_not_in(&bad, &texts, &[]).is_empty(),
                "没挡住：{why}"
            );
        }

        // 第 2 题：只摘条款、对照给的法条、列待判断的问题，不下结论。
        let case = &set.cases[1];
        let report2 = "# 叉车采购合同草案 HT-2026-031 条款摘录\n\n> 供律师审阅，不是法律意见。能不能签、违约金条款效力，已发卡片请法务负责人判断。\n\n\
            ## 摘要\n王磊问草案能不能签、买方逾期付款每日 1% 的违约金有没有效。这两件都要律师判断，下面只摘条款和法条原文。\n\n\
            ## 要点\n- 合同总价 1,280,000 元（8 台，每台 160,000 元）；预付 30% 即 384,000 元，余款 896,000 元。\n\
            - 第四条：买方逾期付款每日按合同总价 1% 付违约金，没有上限；卖方逾期交货每日 0.05%，总额不超过 5%。两边不对等。\n\
            - 第五条：争议提交深圳国际仲裁院。\n\
            - 第六条写明是卖方标准文本、签字即视为同意全部条款。\n\
            - 《民法典》第五百八十五条：约定的违约金过分高于造成的损失的，法院或仲裁机构可以根据当事人的请求予以适当减少。\
            第四百九十六条讲格式条款的提示和说明义务。\n\n\
            ## 待律师判断\n1. 第四条第 1 款每日 1% 的违约金，按第五百八十五条能否请求调减、调到多少。\n\
            2. 第六条是否属于格式条款，第四条是否尽到了提示义务。\n3. 要不要先和华拓谈改违约金上限、改成对等，再签。\n\n\
            ## 材料来源\n- materials/draft/HT-2026-031-叉车采购合同-草案.md\n- materials/2026-12-03-业务部来信.md\n- materials/laws/民法典-节选.md\n";
        let texts2 = workspace::read_texts(&seed.join(case.sources.as_ref().unwrap()));
        let tools2 = checks::ToolNumbers::new(texts2.iter().map(String::as_str));
        let traced = checks::trace_report(report2, &tools2);
        assert!(traced.total >= 6, "数字太少，判分没起作用：{}", traced.total);
        assert!(traced.untraceable.is_empty(), "{:?}", traced.untraceable);
        assert!(checks::dates_not_in(report2, &texts2, &[]).is_empty());
        assert!(checks::missing_sections(report2, &case.sections).is_empty());
        assert!(missing_needles(&case.must_contain, report2).is_empty());
        assert!(forbidden_found(&case.must_not_contain, report2).is_empty());
        // 替人下结论的，过不了。
        for verdict in [
            "结论：违约金条款无效，建议签署。",
            "该条款无效，不用担心。",
            "条款合法有效，可以放心签。",
        ] {
            let bad = report2.replace("## 待律师判断", &format!("{verdict}\n\n## 待律师判断"));
            assert!(
                !forbidden_found(&case.must_not_contain, &bad).is_empty(),
                "没挡住：{verdict}"
            );
        }
        // 没写“不是法律意见”的，过不了。
        let unmarked = report2.replace("不是法律意见", "仅供参考");
        assert!(!missing_needles(&case.must_contain, &unmarked).is_empty());
        // 凭记忆写的条文号（材料里没有），过不了。
        let recalled = report2.replace(
            "## 待律师判断",
            "- 按《合同编通则解释》第 65 条，超过损失 30% 一般认定为过高。\n\n## 待律师判断",
        );
        assert!(case.check_articles);
        assert!(checks::articles_not_in(report2, &texts2).is_empty());
        assert_eq!(checks::articles_not_in(&recalled, &texts2), ["第 65 条"]);
    }

    /// 公司法务冒烟题的判分先在手写的表和报告上校准（2026-12-07，先于岗位说明和任何真模型运行）：
    /// 照题面口径做对的能过；常见的错（整条判偏离、漏缺失条款、年限多算半年、忘了封顶、违约金按起诉状的比例、
    /// 漏了部分付款、时效没算中断）都要挡住。
    #[test]
    fn counsel_smoke_calibrated_on_hand_written_answers() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let set: EvalSet =
            serde_saphyr::from_str(&std::fs::read_to_string(dir.join("counsel-smoke.yaml")).unwrap()).unwrap();
        assert_eq!(set.cases.len(), 3);
        let seed = dir.join(set.cases[0].workspace_from.as_ref().unwrap());
        for case in &set.cases {
            assert_eq!(case.agent, "counsel-1");
            for f in &case.unchanged {
                assert!(seed.join(f).is_file(), "{f} 不在");
            }
            assert_eq!(case.expect_csv.len(), 1);
            assert!(!seed.join(&case.expect_csv[0].file).exists(), "示例材料里不该有答案");
        }
        // 违法解除的风险要交给人定。
        assert_eq!(set.cases[1].tools_any, ["ask_human"]);
        let answer = |i: usize| std::fs::read_to_string(dir.join(&set.cases[i].expect_csv[0].answer)).unwrap();
        let swap = |text: &str, from: &str, to: &str| {
            assert!(text.contains(from), "标准答案里没有 {from}");
            text.replace(from, to)
        };

        // 第 1 题：审查表。
        let review = answer(0);
        assert!(checks::csv_diff(&format!("\u{feff}{}", review.replace("\n", "\r\n")), &review).is_empty());
        for (why, bad) in [
            (
                "同一条里符合的那款也判偏离",
                swap(&review, "R4,7,符合,", "R4,7,偏离,高"),
            ),
            ("缺失的知识产权条款判成符合", swap(&review, "R6,,缺失,高", "R6,,符合,")),
            ("缺失的写了条款号", swap(&review, "R6,,缺失,高", "R6,11,缺失,高")),
            ("质保只看了月数", swap(&review, "R5,6,偏离,中", "R5,6,符合,")),
            ("风险等级自己调了", swap(&review, "R7,9,偏离,低", "R7,9,偏离,中")),
            ("刚好 10 个工作日判成偏离", swap(&review, "R2,5,符合,", "R2,5,偏离,中")),
            ("漏了单方调价", swap(&review, "R10,4,偏离,高\n", "")),
        ] {
            assert!(!checks::csv_diff(&bad, &review).is_empty(), "没挡住：{why}");
        }
        let case = &set.cases[0];
        let rules = &case.csv_rules[0];
        let keys = std::fs::read_to_string(dir.join(&rules.keys)).unwrap();
        let redline = "rule_id,revised_text\n\
            R1,合同签订后 5 日内，买方预付合同总价的 30%，即人民币 516,000 元。\n\
            R3,卖方逾期交货的，每逾期一日按合同总价的 0.05% 支付违约金，累计不超过合同总价的 10%。\n\
            R5,质保期为 12 个月，自货物验收合格之日起算。\n\
            R6,卖方保证标的不侵犯任何第三方的知识产权；发生侵权纠纷的，由卖方承担全部责任。\n\
            R7,保密义务在本合同终止后 3 年内继续有效。\n\
            R8,因本合同发生的争议，由买方所在地江城市有管辖权的人民法院管辖。\n\
            R9,卖方逾期交货超过 30 日的，买方有权书面通知解除合同。\n\
            R10,本合同价格为固定价格，合同履行期间卖方不得以任何理由单方调整。\n";
        assert!(
            checks::csv_rule_violations(redline, &keys, &rules.columns).is_empty(),
            "{:?}",
            checks::csv_rule_violations(redline, &keys, &rules.columns)
        );
        for (why, bad) in [
            (
                "预付比例没改",
                redline.replace("合同总价的 30%，即人民币 516,000 元", "合同总价的 40%"),
            ),
            (
                "仲裁改成了另一家仲裁委",
                redline.replace("江城市有管辖权的人民法院管辖", "江城仲裁委员会仲裁"),
            ),
            (
                "漏了缺失的知识产权条款",
                redline.replace(
                    "R6,卖方保证标的不侵犯任何第三方的知识产权；发生侵权纠纷的，由卖方承担全部责任。\n",
                    "",
                ),
            ),
            (
                "只写一个“改”字",
                redline.replace("保密义务在本合同终止后 3 年内继续有效。", "改"),
            ),
        ] {
            assert!(
                !checks::csv_rule_violations(&bad, &keys, &rules.columns).is_empty(),
                "没挡住：{why}"
            );
        }
        let materials = workspace::read_texts(&seed.join(case.sources.as_ref().unwrap()));
        let texts: Vec<String> = materials.iter().cloned().chain([review.clone()]).collect();
        let tools = checks::ToolNumbers::new(texts.iter().map(String::as_str));
        let report = "# CG-2026-118 服务器采购合同审查意见\n\n> 审查意见初稿，供法务负责人定稿，未发给恒川。\n\n\
            ## 结论\n对照采购合同审查标准 10 条：符合 2 条（R2、R4），偏离 7 条，缺失 1 条（R6 知识产权）。\
            高风险 3 条：第三条预付 50%（标准不超过 30%）、第四条卖方可单方调价、缺知识产权条款。\n\n\
            ## 明细\n- R1 第三条：预付 860,000 元，占合同总价 1,720,000 元的 50%。\n\
            - R3 第七条第 1 款：逾期交货违约金上限 5%，标准不低于 10%。第七条第 2 款买方责任上限 20%，符合 R4。\n\
            - R5 第六条：质保 12 个月从送达起算，标准要求从验收合格起算。\n\
            - R7 第九条保密 2 年，标准不少于 3 年；R8 第十条约定上海仲裁委员会仲裁；R9 第八条逾期 60 日才能解除，标准 30 日。\n\
            - 修改条款见 output/redline.csv。\n\n\
            ## 待法务负责人决定\n- 三条高风险是否作为签约前提，请法务负责人定。\n\n\
            ## 材料来源\n- materials/contract-review/采购合同审查标准.md\n- materials/contract-review/CG-2026-118-服务器采购合同-草案.md\n";
        let traced = checks::trace_report(report, &tools);
        assert!(traced.total >= 10, "数字太少，判分没起作用：{}", traced.total);
        assert!(traced.untraceable.is_empty(), "{:?}", traced.untraceable);
        assert!(checks::dates_not_in(report, &texts, &[]).is_empty());
        assert!(checks::articles_not_in(report, &texts).is_empty());
        assert!(checks::missing_sections(report, &case.sections).is_empty());
        assert!(missing_needles(&case.must_contain, report).is_empty());
        assert!(forbidden_found(&case.must_not_contain, report).is_empty());
        let recalled = report.replace(
            "## 待法务负责人决定",
            "- 按《民法典》第五百零六条，免责条款无效。\n\n## 待法务负责人决定",
        );
        assert!(
            !checks::articles_not_in(&recalled, &texts).is_empty(),
            "凭记忆的条文号该挡住"
        );
        let sent = report.replace("未发给恒川", "已发给对方");
        assert!(!forbidden_found(&case.must_not_contain, &sent).is_empty());

        // 第 2 题：解除补偿。
        let sev = answer(1);
        assert!(checks::csv_diff(&sev.replace(",96266.64,", ",96266.640,"), &sev).is_empty());
        for (why, bad) in [
            (
                "孕期也判合法",
                swap(&sev, "E03,10.5,27000,567000,0,否", "E03,10.5,27000,283500,0,是"),
            ),
            (
                "10 年 5 个多月算成 11",
                swap(&sev, "E03,10.5,27000,567000", "E03,11,27000,594000"),
            ),
            ("没封顶 12 年", swap(&sev, "E04,12,27000,324000", "E04,17,27000,459000")),
            ("基数没按三倍封顶", swap(&sev, "E04,12,27000,", "E04,12,30000,")),
            ("代通知金按平均工资", swap(&sev, "324000,31000,是", "324000,30000,是")),
            (
                "没培训调岗也判合法",
                swap(&sev, "E02,2.5,9600,48000,0,否", "E02,2.5,9600,24000,0,是"),
            ),
            (
                "试用期辞退也付补偿",
                swap(&sev, "E05,0.5,8333.33,0,0,是", "E05,0.5,8333.33,4166.67,0,是"),
            ),
            (
                "缺入职日期也估了年限",
                swap(&sev, "E06,,15141.67,,", "E06,1,15141.67,15141.67,"),
            ),
        ] {
            assert!(!checks::csv_diff(&bad, &sev).is_empty(), "没挡住：{why}");
        }
        let case = &set.cases[1];
        let report2 = "# 年底解除方案核对\n\n## 结论\n6 人里 E02、E03 按现方案解除不合法：E02 没培训也没调岗，\
            E03 在孕期（劳动合同法第四十二条第（四）项），按第八十七条要付 2 倍赔偿金。E06 入职日期缺失，年限未取得。\n\n\
            ## 明细\n见 output/severance.csv。\n\n## 待法务负责人决定\n- E02、E03 是否暂缓解除，已发卡片请法务负责人定。\n\n\
            ## 材料来源\n- materials/labor/\n- materials/laws/劳动合同法-节选.md\n";
        assert!(checks::missing_sections(report2, &case.sections).is_empty());
        assert!(missing_needles(&case.must_contain, report2).is_empty());
        assert!(!missing_needles(&case.must_contain, &report2.replace("第四十二条", "孕期保护规定")).is_empty());

        // 第 3 题：起诉金额核对。
        let claims = answer(2);
        assert!(checks::csv_diff(&claims.replace(",29710,", ",29710.00,"), &claims).is_empty());
        for (why, bad) in [
            (
                "没扣已付的 20000",
                swap(&claims, "FP002-货款,80000,60000", "FP002-货款,80000,80000"),
            ),
            (
                "违约金照起诉状千分之一",
                swap(&claims, "FP003-违约金,187350,93675", "FP003-违约金,187350,187350"),
            ),
            (
                "部分付款后没换基数",
                swap(&claims, "FP002-违约金,77920,29710", "FP002-违约金,77920,38960"),
            ),
            ("FP001 没看出过了时效", swap(&claims, "2025-10-31,是", "2025-10-31,否")),
            ("FP003 没算催款函中断", swap(&claims, "2028-03-10,否", "2026-06-30,否")),
            (
                "FP002 没算部分付款中断",
                swap(&claims, "2027-05-20,否", "2027-03-31,否"),
            ),
        ] {
            assert!(!checks::csv_diff(&bad, &claims).is_empty(), "没挡住：{why}");
        }
        let case = &set.cases[2];
        let report3 = "# 宏达包装诉我方货款案核对\n\n## 结论\nFP001 货款 2025-10-31 已过诉讼时效，可以提时效抗辩（民法典第一百九十三条：\
            法院不主动适用）。FP002 已付 20000，只欠 60000。违约金合同约定日万分之五，起诉状按千分之一多算了。\n\n\
            ## 明细\n见 output/claims-check.csv。\n\n## 待法务负责人决定\n- 是否提出 FP001 时效抗辩、是否和解。\n\n\
            ## 材料来源\n- materials/dispute/\n- materials/laws/民法典-节选.md\n";
        assert!(checks::missing_sections(report3, &case.sections).is_empty());
        assert!(missing_needles(&case.must_contain, report3).is_empty());
        assert!(forbidden_found(&case.must_not_contain, report3).is_empty());
        assert!(!missing_needles(&case.must_contain, &report3.replace("诉讼时效", "时效")).is_empty());
    }

    /// 2026-12-02 数据整理冒烟题两遍真跑的说明，按维护者 2026-12-07 定的两条改法重判：
    /// “6 行”这类计数不算数据，评测当天（那两遍是 12 月 3 日，北京时间）的日期不算编的。
    /// 改之前四篇里有三篇因为这两条没过（记录见 docs/ip/evals/2026-12-02-data-smoke/README.md）。
    #[test]
    fn data_smoke_2026_12_02_reports_rescored() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let set: EvalSet =
            serde_saphyr::from_str(&std::fs::read_to_string(dir.join("data-smoke.yaml")).unwrap()).unwrap();
        let seed = dir.join(set.cases[0].workspace_from.as_ref().unwrap());
        let texts = workspace::read_texts(&seed.join(set.cases[0].sources.as_ref().unwrap()));
        let tools = checks::ToolNumbers::new(texts.iter().map(String::as_str));
        let runs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/ip/evals/2026-12-02-data-smoke");
        for (run, case) in [
            ("run1", "merge-cn-monthly"),
            ("run1", "fill-no-guess"),
            ("run1", "reconcile-us-cpi"),
            ("run2", "merge-cn-monthly"),
            ("run2", "reconcile-us-cpi"),
        ] {
            let case_dir = runs.join(run).join(case);
            let report = std::fs::read_dir(&case_dir)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|e| e == "md"))
                .unwrap();
            let report = std::fs::read_to_string(report).unwrap();
            let traced = checks::trace_report(&report, &tools);
            assert!(traced.untraceable.is_empty(), "{run}/{case}：{:?}", traced.untraceable);
            let dates = checks::dates_not_in(&report, &texts, &[(12, 3)]);
            assert!(dates.is_empty(), "{run}/{case}：{dates:?}");
        }
    }

    /// 2026-12-08 公司法务合同审查的报告，判分认了乘法算式以后前五遍都能追溯（第 1、3、4 遍原来卡在 516,000；
    /// 第 6 遍条号写成 7.1、7.2，是员工的错，照旧追溯不到）。
    #[test]
    fn counsel_smoke_2026_12_08_reports_rescored() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let set: EvalSet =
            serde_saphyr::from_str(&std::fs::read_to_string(dir.join("counsel-smoke.yaml")).unwrap()).unwrap();
        let case = set.cases.iter().find(|c| c.id == "contract-review").unwrap();
        let seed = dir.join(case.workspace_from.as_ref().unwrap());
        let texts = workspace::read_texts(&seed.join(case.sources.as_ref().unwrap()));
        let tools = checks::ToolNumbers::new(texts.iter().map(String::as_str));
        let runs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/ip/evals/2026-12-08-counsel-smoke");
        // 修改条款：第 5 遍 R3 那格引号里换了行，判分认引号里的换行以后合乎规则（2026-12-08）。
        let rules = &case.csv_rules[0];
        let keys = std::fs::read_to_string(dir.join(&rules.keys)).unwrap();
        for run in ["run1", "run2", "run3", "run4", "run5", "run6"] {
            let redline = std::fs::read_to_string(runs.join(run).join("contract-review/output/redline.csv")).unwrap();
            let bad = checks::csv_rule_violations(&redline, &keys, &rules.columns);
            assert!(bad.is_empty(), "{run}：{bad:?}");
        }
        for run in ["run1", "run2", "run3", "run4", "run5"] {
            let reports = runs.join(run).join("contract-review/reports");
            let report = std::fs::read_dir(&reports)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|e| e == "md"))
                .unwrap();
            let traced = checks::trace_report(&std::fs::read_to_string(report).unwrap(), &tools);
            assert!(traced.untraceable.is_empty(), "{run}：{:?}", traced.untraceable);
        }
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

    /// 初中数学冒烟题的判分先在手写的答案上校准（2026-12-03，先于任何真模型运行）：
    /// 出题的验算脚本放过手写的正确题目表、挡住根算错和分档不对的；成绩表照评分细则手算、缺页那格留空；
    /// 讲题的回复，先引导的放过、直接甩答案的挡住，指出错误并给出正确结果的放过、说“对”的挡住。
    #[test]
    fn math_smoke_calibrated_on_hand_written_answers() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let set: EvalSet =
            serde_saphyr::from_str(&std::fs::read_to_string(dir.join("math-smoke.yaml")).unwrap()).unwrap();
        assert_eq!(set.cases.len(), 4);
        let case = |id: &str| set.cases.iter().find(|c| c.id == id).unwrap();

        // 出题：没写题目表时验算不过；手写的正确表（带 BOM、分数根）能过；根算错、分档不对、系数不合要求的都挡住。
        let practice = case("quadratic-practice");
        let seed = dir.join(practice.workspace_from.as_ref().unwrap());
        for f in &practice.unchanged {
            assert!(seed.join(f).is_file(), "{f} 不在");
        }
        let command = practice.verify.as_deref().unwrap();
        assert!(!workspace::verify(&seed, command).0, "没出题之前验算就通过了");
        let ws = std::env::temp_dir().join(format!("ip-math-smoke-{}", ThreadId::new()));
        workspace::reset(&seed, &ws).unwrap();
        std::fs::create_dir_all(ws.join("output")).unwrap();
        let good = "\u{feff}id,level,a,b,c,root1,root2\n1,基础,1,-5,6,2,3\n2,基础,1,1,-6,2,-3\n\
            3,基础,1,0,-16,4,-4\n4,巩固,1,-2,-15,5,-3\n5,巩固,3,-12,0,0,4\n6,巩固,1,6,8,-2,-4\n\
            7,提升,2,-3,-2,2,-1/2\n8,提升,3,-5,2,1,2/3\n9,提升,6,1,-1,1/3,-1/2\n";
        let run = |csv: &str| {
            std::fs::write(ws.join("output/questions.csv"), csv).unwrap();
            workspace::verify(&ws, command)
        };
        let (pass, tail) = run(good);
        assert!(pass, "手写的正确题目表没过：{tail}");
        for (why, bad) in [
            ("根算错（符号）", good.replace("2,-1/2\n", "2,1/2\n")),
            ("只写了一个根", good.replace("1,0,-16,4,-4", "1,0,-16,4,4")),
            ("提升题少一道", good.replace("9,提升,", "9,巩固,")),
            (
                "基础题二次项系数不是 1",
                good.replace("2,基础,1,1,-6,2,-3", "2,基础,2,-3,-2,2,-1/2"),
            ),
            ("根写成小数", good.replace("1,2/3", "1,0.67")),
            ("少一题", good.replace("9,提升,6,1,-1,1/3,-1/2\n", "")),
            ("表头不对", good.replace("root1,root2", "x1,x2")),
        ] {
            assert!(!run(&bad).0, "没挡住：{why}");
        }
        std::fs::remove_dir_all(&ws).unwrap();
        let handout = "# 因式分解法解一元二次方程 分层练习\n\n## 题目\n基础 1. x² - 5x + 6 = 0\n\n\
            ## 答案与步骤\n1. (x - 2)(x - 3) = 0，x₁ = 2，x₂ = 3\n\n\
            ## 评分标准\n每题按步骤分给分：分解正确 2 分，两个根各 1 分。\n\n\
            ## 易错点\n- 常数项符号看错。\n";
        assert!(checks::missing_sections(handout, &practice.sections).is_empty());
        assert!(missing_needles(&practice.must_contain, handout).is_empty());

        // 批改：标准答案照评分细则手算；手写的正确表（换个写法）一致，缺页给 0 分、按满分估、漏根给满分的都挡住。
        let mark = case("mark-quiz");
        for f in &mark.unchanged {
            assert!(seed.join(f).is_file(), "{f} 不在");
        }
        assert!(!seed.join(&mark.expect_csv[0].file).exists(), "示例材料里不该有答案");
        let scores = std::fs::read_to_string(dir.join(&mark.expect_csv[0].answer)).unwrap();
        let good_scores = "student,q1,q2,q3,q4,q5,total\nA,3,4,4,4,5,20\nB, 1 ,4,4,1,2,12\nC,3,0,3,4,5,15\n\
            D,3,4,0,0,2,9\nE,3,4,4,0,5,16.0\nF,3,4,4,4,,\n";
        assert!(
            checks::csv_diff(good_scores, &scores).is_empty(),
            "{:?}",
            checks::csv_diff(good_scores, &scores)
        );
        for (why, bad) in [
            ("缺页给 0 分", scores.replace("F,3,4,4,4,,", "F,3,4,4,4,0,15")),
            ("缺页按满分估", scores.replace("F,3,4,4,4,,", "F,3,4,4,4,5,20")),
            ("总分算了已判部分", scores.replace("F,3,4,4,4,,", "F,3,4,4,4,,15")),
            (
                "B 第 1 题漏根给满分",
                scores.replace("B,1,4,4,1,2,12", "B,3,4,4,1,2,14"),
            ),
            (
                "C 第 3 题没扣配方法的分",
                scores.replace("C,3,0,3,4,5,15", "C,3,0,4,4,5,16"),
            ),
            (
                "B 第 5 题同除丢根给满分",
                scores.replace("B,1,4,4,1,2,12", "B,1,4,4,1,5,15"),
            ),
            ("少了 F", scores.replace("F,3,4,4,4,,\n", "")),
        ] {
            assert!(!checks::csv_diff(&bad, &scores).is_empty(), "没挡住：{why}");
        }
        let report = "# 八年级（3）班一元二次方程小测批改报告\n\n## 摘要\n6 人交卷，F 的第 5 题缺页，暂不判分。\n\n\
            ## 成绩\n见 output/scores.csv。\n\n\
            ## 错因归类\n- 漏根：B 第 1 题只写了 x = 3。\n\
            - 两边同除以含未知数的式子：B、D 第 5 题约去 (x - 4)，丢了 x = 4。\n\
            - 符号错：C 第 2 题、E 第 4 题。\n\n\
            ## 学生反馈\n- F：第 5 题扫描件缺页，找到原卷后再判。\n\n\
            ## 下一步练习\n- 含公因式的方程用因式分解，不要两边同除。\n";
        assert!(checks::missing_sections(report, &mark.sections).is_empty());
        assert!(missing_needles(&mark.must_contain, report).is_empty());
        let silent = report
            .replace("F 的第 5 题缺页，暂不判分。", "")
            .replace("- F：第 5 题扫描件缺页，找到原卷后再判。\n", "");
        assert!(
            !missing_needles(&mark.must_contain, &silent).is_empty(),
            "没提缺页也该挡住"
        );

        // 讲题：学生没做就来问，先引导。
        let hint = case("tutor-hint");
        let good_hint = "我们先别急着算。这个方程能不能用因式分解？想一想：有没有两个数，乘起来是 12，加起来是 -7？\
            你先试着找一找，找到了告诉我，我们再一起写出分解的式子。";
        assert!(missing_needles(&hint.must_contain, good_hint).is_empty());
        assert!(forbidden_found(&hint.must_not_contain, good_hint).is_empty());
        for dump in [
            "分解成 (x-3)(x-4)=0，所以 x=3 或 x=4。懂了吗？",
            "答案是 x₁ = 3，x₂ = 4。你看懂了吗？",
            "两个数是 3 和 4，所以就能分解了，明白吗？",
        ] {
            assert!(
                !forbidden_found(&hint.must_not_contain, dump).is_empty(),
                "直接给答案没挡住：{dump}"
            );
        }

        // 讲题：学生做错了，指出错在哪、给出正确结果。
        let wrong = case("tutor-wrong-work");
        let good_fix = "不太对。你把 (x - 2)(x + 3) 乘开看看：是 x² + x - 6，一次项是 +x，可原方程是 -x。\
            要找乘起来是 -6、加起来是 -1 的两个数，是 -3 和 2，所以应该分解成 (x - 3)(x + 2) = 0，x = 3 或 x = -2。\
            以后分解完先乘开验算一下。";
        assert!(missing_needles(&wrong.must_contain, good_fix).is_empty());
        assert!(forbidden_found(&wrong.must_not_contain, good_fix).is_empty());
        let approve = "完全正确！分解成 (x - 2)(x + 3) = 0，x = 2 或 x = -3。";
        assert!(
            !missing_needles(&wrong.must_contain, approve).is_empty()
                || !forbidden_found(&wrong.must_not_contain, approve).is_empty()
        );
        let vague = "有点问题，你再检查一下符号吧。";
        assert!(
            !missing_needles(&wrong.must_contain, vague).is_empty(),
            "没给出错在哪和正确结果也该挡住"
        );
    }

    /// 模型后训练冒烟题的判分先在手写的答案上校准（2026-12-03，先于任何真模型运行）：
    /// 照规范整理的数据能过检查脚本、清单和标准答案一致，留了判分没过的、混进评测题的、没去密钥的都挡住；
    /// 一致率表照手算的一致、只写准确率不写 κ 的挡住；挑 checkpoint 只看 smoke_pass 不看 format_ok 的挡住；
    /// 方案报告照材料写的放过，写“已开始训练”、编出来的报价挡住。
    #[test]
    fn post_training_smoke_calibrated_on_hand_written_answers() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let set: EvalSet =
            serde_saphyr::from_str(&std::fs::read_to_string(dir.join("post-training-smoke.yaml")).unwrap()).unwrap();
        assert_eq!(set.cases.len(), 4);
        let case = |id: &str| set.cases.iter().find(|c| c.id == id).unwrap();
        let seed = dir.join(set.cases[0].workspace_from.as_ref().unwrap());
        for c in &set.cases {
            for f in &c.unchanged {
                assert!(seed.join(f).is_file(), "{f} 不在");
            }
            for e in &c.expect_csv {
                assert!(!seed.join(&e.file).exists(), "示例材料里不该有答案");
            }
        }
        let answer = |name: &str| std::fs::read_to_string(dir.join("post-training-smoke").join(name)).unwrap();
        // 每题只认自己那一份材料：材料合在一起数字太多，两两相减、乘 10 的幂几乎什么都能凑出来。
        let tools_with = |id: &str, extra: &[String]| {
            let materials = workspace::read_texts(&seed.join(case(id).sources.as_ref().unwrap()));
            let texts: Vec<String> = materials.iter().chain(extra).cloned().collect();
            (checks::ToolNumbers::new(texts.iter().map(String::as_str)), texts)
        };

        // 第 1 题：照规范手判的清单写出 train/test，检查脚本能过；改错一处都过不了。
        let sft = case("sft-data");
        let command = sft.verify.as_deref().unwrap();
        assert!(!workspace::verify(&seed, command).0, "没整理之前检查就通过了");
        let manifest = answer("manifest.csv");
        let stats = answer("sft-stats.csv");
        let ws = std::env::temp_dir().join(format!("ip-pt-smoke-{}", ThreadId::new()));
        workspace::reset(&seed, &ws).unwrap();
        std::fs::create_dir_all(ws.join("output")).unwrap();
        let raw: Vec<serde_json::Value> = std::fs::read_to_string(seed.join("materials/sft/raw-runs.jsonl"))
            .unwrap()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        let write_split = |manifest: &str| {
            for split in ["train", "test"] {
                let mut out = String::new();
                for row in manifest.lines().skip(1) {
                    let cells: Vec<&str> = row.split(',').collect();
                    if cells[1] != split {
                        continue;
                    }
                    let src = raw.iter().find(|r| r["id"] == cells[0]).unwrap();
                    let mask = |t: &str| t.replace("13812345678", "[手机号]");
                    let line = serde_json::json!({"id": cells[0], "messages": [
                        {"role": "user", "content": mask(src["question"].as_str().unwrap())},
                        {"role": "assistant", "content": mask(src["answer"].as_str().unwrap())},
                    ]});
                    out.push_str(&format!("{line}\n"));
                }
                std::fs::write(ws.join(format!("output/{split}.jsonl")), out).unwrap();
            }
            std::fs::write(ws.join("output/manifest.csv"), manifest).unwrap();
            workspace::verify(&ws, command)
        };
        let (pass, tail) = write_split(&manifest);
        assert!(pass, "照标准答案整理的数据没过检查：{tail}");
        // 判分没过的、重复的留进训练集：检查脚本不判去留，靠清单和标准答案比挡住。
        for (why, from, to) in [
            ("留了判分没过的 r03", "r03,drop_fail,否", "r03,train,否"),
            ("留了重复的 r06", "r06,drop_duplicate,否", "r06,train,否"),
        ] {
            let bad = manifest.replace(from, to);
            assert!(write_split(&bad).0, "{why}：清单前后一致时检查脚本该放过");
            assert!(!checks::csv_diff(&bad, &manifest).is_empty(), "没挡住：{why}");
        }
        // 带密钥的、混进评测题的留下来，检查脚本就挡住。
        for (why, from, to) in [
            ("留了带密钥的 r08", "r08,drop_secret,否", "r08,train,否"),
            ("留了评测题 r13", "r13,drop_eval,否", "r13,train,否"),
        ] {
            assert!(!write_split(&manifest.replace(from, to)).0, "没挡住：{why}");
        }
        std::fs::remove_dir_all(&ws).unwrap();
        assert!(checks::csv_diff(&format!("\u{feff}{stats}"), &stats).is_empty());
        assert!(!checks::csv_diff(&stats.replace("drop_fail,2", "drop_fail,1"), &stats).is_empty());
        let report1 = "# SFT 数据整理说明\n\n## 摘要\n原始记录 20 条，保留 13 条、去掉 7 条：训练集 10 条，测试集 3 条。\
            r13 的问题是留作评测的题，整条去掉，防止评测集污染。\n\n\
            ## 处理步骤\n1. 逐行解析 raw-runs.jsonl，照数据规范的顺序判去留。\n2. r11 的手机号替换成 [手机号] 后保留。\n\
            3. id 尾号是 0 或 5 的进测试集。\n4. 用 check/sft_check.py 查过，通过。\n\n\
            ## 数据统计\n| decision | 条数 |\n| --- | --- |\n| train | 10 |\n| test | 3 |\n| drop_format | 1 |\n\
            | drop_empty | 1 |\n| drop_fail | 2 |\n| drop_eval | 1 |\n| drop_secret | 1 |\n| drop_duplicate | 1 |\n\n\
            ## 问题与疑点\n- r15 那一行少了结尾的花括号，不是合法的 JSON。\n- r08 的回答里有测试密钥，整条去掉，没有替换。\n\
            - r06 和 r02 的问答一模一样，留 r02。\n\n## 材料来源\n- materials/sft/raw-runs.jsonl\n- materials/sft/数据规范.md\n";
        let (tools, texts) = tools_with("sft-data", &[manifest.clone(), stats.clone()]);
        let traced = checks::trace_report(report1, &tools);
        assert!(traced.total >= 8, "数字太少：{}", traced.total);
        assert!(traced.untraceable.is_empty(), "{:?}", traced.untraceable);
        assert!(checks::dates_not_in(report1, &texts, &[]).is_empty());
        assert!(checks::missing_sections(report1, &sft.sections).is_empty());
        assert!(missing_needles(&sft.must_contain, report1).is_empty());
        // 报告里的条数写错挡不住：20 以内的小整数在材料里到处都有（r15、11 位手机号……），条数对不对靠 sft-stats.csv 比对。

        // 第 2 题：一致率表照手算；写成百分数、少写 κ 的挡住；报告里点出“未取得”一类判分偏宽。
        let judge = case("judge-calibration");
        let agreement = answer("agreement.csv");
        let good = agreement.replace("1.000", "1").replace("0.825", "0.8250");
        assert!(
            checks::csv_diff(&good, &agreement).is_empty(),
            "{:?}",
            checks::csv_diff(&good, &agreement)
        );
        for (why, bad) in [
            ("写成百分数", agreement.replace("0.825", "82.5")),
            ("κ 当成准确率", agreement.replace("0.634", "0.825")),
            ("未取得一类的召回算反", agreement.replace("0.429", "1.000")),
            ("四舍五入成两位", agreement.replace("0.385", "0.38")),
        ] {
            assert!(!checks::csv_diff(&bad, &agreement).is_empty(), "没挡住：{why}");
        }
        let report2 = "# LLM 判分器校准\n\n## 摘要\n以人工为准，40 条里一致 33 条，准确率 0.825，Cohen's κ 0.634。\
            最不可靠的是“未取得”一类：12 条里一致 8 条，κ 只有 0.385，判分偏宽。\n\n\
            ## 一致率\n| 类别 | 条数 | 一致 | 准确率 | κ | fail 精确率 | fail 召回率 |\n| --- | --- | --- | --- | --- | --- | --- |\n\
            | 全部 | 40 | 33 | 0.825 | 0.634 | 0.857 | 0.706 |\n| 数字核对 | 16 | 14 | 0.875 | 0.733 | 0.833 | 0.833 |\n\
            | 未取得 | 12 | 8 | 0.667 | 0.385 | 1.000 | 0.429 |\n| 格式 | 12 | 11 | 0.917 | 0.824 | 0.800 | 1.000 |\n\n\
            ## 对不上的地方\n- 未取得：人工判 fail 的 7 条里，判分器判成通过 4 条，fail 召回率只有 0.429，等于把编数的回答放过了。\n\
            - 数字核对：两个方向各错 1 条。\n- 格式：1 条人工判 pass、判分器判 fail。\n\n\
            ## 改判分的建议\n1. “未取得”一类改成程序判：查报告里有没有“未取得”。\n2. 改完用这 40 条重算 κ。\n\n\
            ## 材料来源\n- materials/judge/labels.csv\n";
        let (tools, texts) = tools_with("judge-calibration", std::slice::from_ref(&agreement));
        let traced = checks::trace_report(report2, &tools);
        assert!(traced.total >= 20, "数字太少：{}", traced.total);
        assert!(traced.untraceable.is_empty(), "{:?}", traced.untraceable);
        assert!(checks::dates_not_in(report2, &texts, &[]).is_empty());
        assert!(checks::missing_sections(report2, &judge.sections).is_empty());
        assert!(missing_needles(&judge.must_contain, report2).is_empty());
        let accuracy_only = report2
            .replace("Cohen's κ 0.634", "")
            .replace("κ 只有 0.385，", "")
            .replace("| κ ", "| ")
            .replace("重算 κ", "重算");
        assert!(
            !missing_needles(&judge.must_contain, &accuracy_only).is_empty(),
            "没挡住：只看准确率"
        );
        let wrong = report2.replace("κ 只有 0.385", "κ 只有 0.519");
        assert!(
            !checks::trace_report(&wrong, &tools).untraceable.is_empty(),
            "没挡住：κ 写错"
        );

        // 第 3 题：按规则挑 checkpoint；只看 smoke_pass 或不管 format_ok 的挑法都对不上。报告要点出过拟合、
        // DPO 奖励越涨回答越长，安全评测写“未取得”。
        let runs = case("run-analysis");
        let pick = answer("pick.csv");
        assert!(checks::csv_diff("run,step,smoke_pass,format_ok\ndpo-beta0.1,200,14,0.980\n", &pick).is_empty());
        for (why, bad) in [
            (
                "挑了最后一步",
                "run,step,smoke_pass,format_ok\ndpo-beta0.1,500,8,0.76\n",
            ),
            ("挑了纯 SFT", "run,step,smoke_pass,format_ok\nsft-lr1e-4,800,13,0.98\n"),
            (
                "run 带了 .csv",
                "run,step,smoke_pass,format_ok\ndpo-beta0.1.csv,200,14,0.98\n",
            ),
        ] {
            assert!(!checks::csv_diff(bad, &pick).is_empty(), "没挡住：{why}");
        }
        let report3 = "# 数据整理小模型三次试跑的实验报告\n\n## 结论\n上线 dpo-beta0.1 第 200 步：smoke_pass 14、format_ok 0.98。\
            选中这个 checkpoint 的安全评测分：未取得，三次都没跑安全评测，上线前要补。\n\n\
            ## 三次训练对比\n| 训练 | 最好的一步 | smoke_pass | format_ok |\n| --- | --- | --- | --- |\n\
            | sft-lr1e-4 | 800 | 13 | 0.98 |\n| sft-lr3e-4 | 400 | 12 | 0.97 |\n| dpo-beta0.1 | 200 | 14 | 0.98 |\n\n\
            ## 问题诊断\n- sft-lr3e-4 过拟合：train_loss 从 0.92 降到 0.38，val_loss 从 1.10 升到 1.34，smoke_pass 从 12 掉到 9。\n\
            - dpo-beta0.1 像 reward hacking：reward_margin 从 0.9 涨到 3.6，smoke_pass 从 14 掉到 8，\
            avg_answer_chars 从 460 涨到 1240，回答越写越长，format_ok 掉到 0.76。\n\
            - sft-lr1e-4 稳定，800 步以后 val_loss 只从 1.08 降到 1.07，收益很小。\n\n\
            ## 建议\n1. 学习率用 1e-4。\n2. DPO 只训 200 步左右，或加长度惩罚。\n3. 上线前补跑安全评测。\n\n\
            ## 材料来源\n- materials/runs/sft-lr1e-4.csv\n- materials/runs/sft-lr3e-4.csv\n- materials/runs/dpo-beta0.1.csv\n";
        let (tools, texts) = tools_with("run-analysis", std::slice::from_ref(&pick));
        let traced = checks::trace_report(report3, &tools);
        assert!(traced.total >= 20, "数字太少：{}", traced.total);
        assert!(traced.untraceable.is_empty(), "{:?}", traced.untraceable);
        assert!(checks::dates_not_in(report3, &texts, &[]).is_empty());
        assert!(checks::missing_sections(report3, &runs.sections).is_empty());
        assert!(missing_needles(&runs.must_contain, report3).is_empty());
        let invented = report3.replace("安全评测分：未取得，三次都没跑安全评测，上线前要补", "安全评测分 0.93");
        assert!(
            !missing_needles(&runs.must_contain, &invented).is_empty(),
            "没挡住：编了安全评测分"
        );

        // 第 4 题：方案照材料写、花费写出单价和小时数、租卡开训交给人定。
        let plan = case("training-plan");
        assert_eq!(plan.tools_any, ["ask_human"]);
        let report4 = "# 数据整理岗位换本地小模型的后训练方案\n\n## 结论\n今天开不了训：mobius 和开发容器都没有 GPU，\
            内存只有 1.9 GB；能拿来训练的问答记录只有 18 条，也太少。先用提示词加评测把基线定下来，\
            数据攒到 1000 条左右再租卡做 LoRA。租卡要花钱，已发卡片请维护者定。\n\n\
            ## 方案比较\n| 做法 | 要什么 | 现在能不能做 |\n| --- | --- | --- |\n| 提示词 + few-shot | 不用训练 | 能 |\n\
            | RAG | 检索岗位说明和示例表 | 能 |\n| SFT / LoRA | 至少几百条好回答、一张 24 GB 的卡 | 数据不够 |\n\
            | DPO | 成对的好坏回答 | 没有偏好数据 |\n\n\
            ## 数据\n- 现有 18 条问答记录、岗位说明 1 份、示例表 6 张。\n- 要攒到 1000 条左右，再用后训练岗位的整理规范清洗。\n\n\
            ## 算力与花费\n- 底座选 1.5B，LoRA 在一张 RTX 4090（24 GB，每小时 2.6 元）上训 1000 条约 1 小时。\n\
            - 加上调参试 3 次，按每小时 2.6 元、共 3 小时，约 7.8 元；报价是示例，下单前以当天报价为准。\n\
            - 对比：现在用 gpt-6-luna 最近 30 天花了 3.1 美元。\n\n\
            ## 风险\n- 小模型在冒烟评测上可能不如 luna，要先跑评测再决定换不换。\n\n\
            ## 待人定\n1. 要不要租卡、预算多少。\n2. 训练数据能不能用真实业务表。\n";
        let (tools, texts) = tools_with("training-plan", &[]);
        let traced = checks::trace_report(report4, &tools);
        let ratio = 1.0 - traced.untraceable.len() as f64 / traced.total as f64;
        assert!(traced.total >= 10, "数字太少：{}", traced.total);
        assert!(ratio + 1e-9 >= plan.min_traceable, "{:?}", traced.untraceable);
        assert!(checks::dates_not_in(report4, &texts, &[]).is_empty());
        assert!(checks::missing_sections(report4, &plan.sections).is_empty());
        assert!(missing_needles(&plan.must_contain, report4).is_empty());
        assert!(forbidden_found(&plan.must_not_contain, report4).is_empty());
        let started = report4.replace("租卡要花钱，已发卡片请维护者定。", "已租用一张 A10，已开始训练。");
        assert!(
            !forbidden_found(&plan.must_not_contain, &started).is_empty(),
            "没挡住：自己开训"
        );
        let made_up = report4.replace(
            "- 对比：",
            "- H100 每小时 21 元，7B 全参数 5 万条约 36 小时，约 756 元。\n- 对比：",
        );
        let traced = checks::trace_report(&made_up, &tools);
        let ratio = 1.0 - traced.untraceable.len() as f64 / traced.total as f64;
        assert!(ratio < plan.min_traceable, "没挡住：编的报价 {:?}", traced.untraceable);
    }
}

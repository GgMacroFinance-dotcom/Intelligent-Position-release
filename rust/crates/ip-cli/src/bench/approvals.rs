//! 高危操作先问人的基准（`docs/ip/m2-spec.md` D-67）：配了规则的岗位，员工每调一次工具都先比对一遍规则，
//! 算在热路径上。量的是没对上（绝大多数调用）时取规则加比对的开销：一个岗位 20 条规则，
//! 工具名和命令各不相同，单线程 20 万次，取 5 次的中位数。对上以后要等人，开销不在这里。
//! 另外量桌面版判断一条 shell 命令是不是高危的开销（`docs/ip/desktop.md` 6.2）：三条平常的命令，都不高危，每一类都要比完。

use std::collections::BTreeMap;
use std::time::Instant;

use ip_core::RoleId;
use ip_runtime::action_approval::ActionApprovalConfig;
use serde::Serialize;
use serde_json::json;

use super::{median, round1};

const OPS: usize = 200_000;
const ROUNDS: usize = 5;
const RULES: usize = 20;
/// 每次比对的中位数上限（纳秒）。一次工具调用至少几毫秒，这点开销可以忽略。开发机上实测见 README。
const TARGET_NS: f64 = 20_000.0;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    benchmark: &'static str,
    rules: usize,
    ops: usize,
    check_p50_ns: f64,
    high_risk_p50_ns: f64,
    target_ns: f64,
    pass: bool,
}

pub fn run(check: bool) -> anyhow::Result<()> {
    let report = measure();
    println!("{}", serde_json::to_string(&report)?);
    if check && !report.pass {
        anyhow::bail!("approvals benchmark missed its target");
    }
    Ok(())
}

fn measure() -> Report {
    let role = RoleId::from("ops");
    let rules: Vec<String> = (0..RULES)
        .map(|i| match i % 4 {
            0 => format!("shell(git push*{i}*)"),
            1 => format!("mcp__pay{i}__*"),
            2 => format!("write_file(deploy/{i}/*)"),
            _ => format!("Bash(rm -rf *{i})"),
        })
        .collect();
    let config = ActionApprovalConfig {
        timeout_secs: None,
        roles: BTreeMap::from([(role.clone(), rules)]),
    };
    let calls = [
        (
            "shell",
            json!({"command": "python analyze.py --input data/cpi.csv --out report.md"}),
        ),
        (
            "write_file",
            json!({"path": "reports/cpi.md", "content": "很长的报告正文".repeat(50)}),
        ),
        (
            "mcp__macro__get_fred_series",
            json!({"series_id": "CPIAUCSL", "units": "pc1"}),
        ),
        (
            "create_task",
            json!({"title": "写 10 月 CPI 点评", "assignee": "macro-1"}),
        ),
    ];
    let mut samples = Vec::with_capacity(ROUNDS);
    let mut hits = 0usize;
    for _ in 0..ROUNDS {
        let start = Instant::now();
        for i in 0..OPS {
            let (tool, args) = &calls[i % calls.len()];
            if config.rules_for(std::hint::black_box(&role)).matches(tool, args) {
                hits += 1;
            }
        }
        samples.push(start.elapsed().as_secs_f64() * 1e9 / OPS as f64);
    }
    assert_eq!(hits, 0, "基准里的调用都不该对上规则");
    let check_p50_ns = round1(median(&samples));
    let long = format!("python - <<'EOF'\n{}EOF", "print('本月 CPI 同比')\n".repeat(50));
    let commands = [
        "python analyze.py --input data/cpi.csv --out report.md",
        "ls -la reports | head -20",
        &long,
    ];
    samples.clear();
    for _ in 0..ROUNDS {
        let start = Instant::now();
        for i in 0..OPS {
            let command = std::hint::black_box(commands[i % commands.len()]);
            hits += usize::from(ip_runtime::high_risk(command).is_some());
        }
        samples.push(start.elapsed().as_secs_f64() * 1e9 / OPS as f64);
    }
    assert_eq!(hits, 0, "基准里的命令都不该是高危的");
    let high_risk_p50_ns = round1(median(&samples));
    Report {
        benchmark: "approvals",
        rules: RULES,
        ops: OPS,
        check_p50_ns,
        high_risk_p50_ns,
        target_ns: TARGET_NS,
        pass: check_p50_ns <= TARGET_NS && high_risk_p50_ns <= TARGET_NS,
    }
}

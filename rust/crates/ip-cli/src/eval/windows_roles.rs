//! G-12：只在 Windows 测试里跑固定脚本，走员工实际的 PowerShell 工具和评测集的 CSV 判分。
//! 脚本不交给模型，不能当成真模型通过率。每次只复制材料，算完才在工作目录外读标准答案。

use std::fs;
use std::path::Path;

use ip_tools::{Limits, Sandbox, Toolbox};

use super::{EvalSet, checks, workspace};

async fn run(set: &str, id: &str, script: &str) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let evals = root.join("evals");
    let text = fs::read_to_string(evals.join(format!("{set}-smoke.yaml"))).unwrap();
    let cases: EvalSet = serde_saphyr::from_str(&text).unwrap();
    let case = cases.cases.iter().find(|c| c.id == id).unwrap();
    let config = ip_server::Config::load(&root.join("ip.example.yaml")).unwrap();
    let agent = config.agents.iter().find(|a| a.id == case.agent).unwrap();
    let role = config.roles.iter().find(|r| r.id.as_str() == agent.role).unwrap();
    assert!(agent.tools && role.description.contains("PowerShell 5.1") && role.description.contains("python3"));

    let seed = evals.join(case.workspace_from.as_ref().unwrap());
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("岗位 计算");
    workspace::reset(&seed, &ws).unwrap();
    fs::create_dir(ws.join("output")).unwrap();
    let tb = Toolbox::new(&ws, Sandbox::None, Limits::default())
        .unwrap()
        .allow_unisolated_shell();
    // 只改本次子进程的 PATH。系统自带的 PowerShell 必须能独立算完，不能借用开发机的 Python 或 Git 工具。
    let command = format!(
        r#"$ErrorActionPreference = 'Stop'
$env:PATH = "$PSHOME;$env:SystemRoot\System32"
if ($PSVersionTable.PSVersion.Major -ne 5 -or $PSVersionTable.PSVersion.Minor -ne 1) {{ throw '需要 Windows PowerShell 5.1' }}
if (Get-Command python,python3,py,awk,sh -CommandType Application -ErrorAction SilentlyContinue) {{ throw 'PATH 未隔离' }}
[Threading.Thread]::CurrentThread.CurrentCulture = [Globalization.CultureInfo]::InvariantCulture
{}"#,
        script.trim_start_matches('\u{feff}')
    );
    let args = serde_json::json!({"command": command}).to_string();
    let result = tb.call("shell", &args).await;
    assert!(result.ok, "{id}: {}", result.output);
    assert!(workspace::changed(&seed, &ws, &case.unchanged).is_empty());
    assert!(!case.expect_csv.is_empty());
    for table in &case.expect_csv {
        let got = fs::read_to_string(ws.join(&table.file)).unwrap();
        let want = fs::read_to_string(evals.join(&table.answer)).unwrap();
        let diff = checks::csv_diff(&got, &want);
        assert!(diff.is_empty(), "{}: {diff:?}", table.file);
    }
}

#[tokio::test]
async fn post_training_without_python() {
    run(
        "post-training",
        "sft-data",
        include_str!("../../../../evals/windows-role-math/sft.ps1"),
    )
    .await;
}

#[tokio::test]
async fn counsel_without_python() {
    run(
        "counsel",
        "claims-check",
        include_str!("../../../../evals/windows-role-math/claims.ps1"),
    )
    .await;
}

#[tokio::test]
async fn infra_without_python() {
    run(
        "ai-infra",
        "gateway-cost",
        include_str!("../../../../evals/windows-role-math/gateway.ps1"),
    )
    .await;
}

#[tokio::test]
async fn finance_without_python() {
    run(
        "finance",
        "month-close",
        include_str!("../../../../evals/windows-role-math/close.ps1"),
    )
    .await;
}

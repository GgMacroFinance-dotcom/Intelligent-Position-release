//! `ip import`：将 `.ipctx` I.P. 包反向导入到 ToB 主机（`docs/ip/desktop.md` 5.4）。
//! 默认只预览差异，不写入数据库；传入 `--apply` 后写入 `org.console`、`router.spec` 与岗位记忆（可选同步团队上下文）。

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use anyhow::bail;
use ip_models::Price;
use ip_server::pack::{self, Choices, Host, LocalContext, State};

#[derive(clap::Args)]
pub struct ImportArgs {
    /// 组织配置文件（ip.yaml）。
    #[arg(long)]
    config: PathBuf,
    /// 要导入的 `.ipctx` 文件。
    #[arg(long)]
    pack: PathBuf,
    /// 真正写入数据库（默认仅预览差异，不改动任何数据）。
    #[arg(long)]
    apply: bool,
    /// 冲突或已删除项采用包里的版本，写成 `<类型>/<id>`（如 `role/macro`），可重复指定。
    #[arg(long = "take")]
    take: Vec<String>,
    /// 包里用到的端点不在本机 `ip.yaml` 时，改映射到这个 `<端点>/<模型>`。
    #[arg(long)]
    default_model: Option<String>,
    /// 补齐带每日预算岗位缺失的模型价格，写成 `<端点>/<模型>=<输入价>,<输出价>`（美元 / 百万 token），可重复指定。
    #[arg(long = "price", value_parser = parse_price)]
    prices: Vec<(String, Price)>,
    /// 可选：本地 TCMS SQLite 数据库路径，与 `--tcms-repo` 一起指定以同步导入包里的团队上下文。
    #[arg(long, requires = "tcms_repo")]
    tcms_db: Option<PathBuf>,
    /// 可选：本地 TCMS git 仓库路径，与 `--tcms-db` 一起指定。
    #[arg(long, requires = "tcms_db")]
    tcms_repo: Option<PathBuf>,
    /// 导入团队上下文时登记的审核人名字。
    #[arg(long, default_value = "ip-import")]
    reviewer: String,
}

fn parse_price(text: &str) -> Result<(String, Price), String> {
    let Some((slot, rates)) = text.split_once('=') else {
        return Err("价格要写成 <端点>/<模型>=<输入价>,<输出价>".into());
    };
    let Some((input, output)) = rates.split_once(',') else {
        return Err("价格要写成 <端点>/<模型>=<输入价>,<输出价>".into());
    };
    let input: f64 = input.trim().parse().map_err(|_| "输入价必须是数字".to_string())?;
    let output: f64 = output.trim().parse().map_err(|_| "输出价必须是数字".to_string())?;
    let price = Price {
        input,
        cached_input: None,
        cache_write: None,
        output,
    };
    if !price.valid() {
        return Err("价格必须是非负有限数字".into());
    }
    if slot.trim().is_empty() || !slot.contains('/') {
        return Err("模型名要写成 <端点>/<模型>".into());
    }
    Ok((slot.trim().to_string(), price))
}

pub async fn run(args: ImportArgs) -> anyhow::Result<()> {
    if !args.pack.extension().is_some_and(|e| e.eq_ignore_ascii_case("ipctx")) {
        bail!("--pack 的后缀要是 .ipctx");
    }
    let config = ip_server::Config::load(&args.config)?;
    let mut opened = pack::read_file(&args.pack).map_err(anyhow::Error::msg)?;
    let mut remap_notes = Vec::new();
    if let Some(default_model) = &args.default_model {
        remap_notes = pack::remap_missing_endpoints(&mut opened, &config, default_model).map_err(anyhow::Error::msg)?;
    }

    let store = crate::open_store(&config).await?;
    let local_tcms = match (args.tcms_db, args.tcms_repo) {
        (Some(db), Some(repo)) => Some(
            LocalContext::open(db, repo, &args.reviewer)
                .await
                .map_err(anyhow::Error::msg)?,
        ),
        _ => None,
    };
    let choices = Choices {
        take: args.take.into_iter().collect::<BTreeSet<_>>(),
        prices: args.prices.into_iter().collect::<BTreeMap<_, _>>(),
    };
    let host = Host {
        base: &config,
        store: &store,
        tcms: local_tcms.as_ref().map(LocalContext::reviewer),
        servers: &config.mcp_servers,
    };

    let report = if args.apply {
        pack::import(&host, &opened, &choices)
            .await
            .map_err(anyhow::Error::msg)?
    } else {
        pack::preview(&host, &opened, &choices)
            .await
            .map_err(anyhow::Error::msg)?
    };
    if let Some(tcms) = local_tcms {
        tcms.flush().await;
    }

    println!(
        "{}：{}（来源 {}）",
        if args.apply {
            "已导入 I.P. 包"
        } else {
            "预览 I.P. 包（未写入）"
        },
        report.name,
        report.source
    );
    for note in remap_notes.iter().chain(&report.notes) {
        println!("  提示：{note}");
    }
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut conflicts = Vec::new();
    for item in &report.items {
        match item.state {
            State::New => added += 1,
            State::Update => updated += 1,
            State::Conflict | State::Removed if !item.take => conflicts.push((&item.key, &item.title)),
            _ => {}
        }
    }
    println!(
        "  岗位 {} 个，定时任务 {} 个（导入后默认停用），变更项：新增 {}，更新 {}，待确认冲突 {}",
        report.roles.len(),
        report.schedules,
        added,
        updated,
        conflicts.len()
    );
    if !conflicts.is_empty() {
        println!("  默认保留主机版本的冲突/已删项（如需采用包里的版本，请加 --take <key>）：");
        for (key, title) in conflicts {
            println!("    - {key}（{title}）");
        }
    }
    if let Some(ctx) = &report.context {
        println!(
            "  团队上下文：新增 {}，更新 {}，保留 {}，冲突提议 {}，未变 {}",
            ctx.added.len(),
            ctx.updated.len(),
            ctx.kept.len(),
            ctx.conflicts.len(),
            ctx.unchanged
        );
    }
    if !report.missing_tools.is_empty() {
        let ids: Vec<&str> = report.missing_tools.iter().map(|t| t.id.as_str()).collect();
        println!(
            "  尚未配置的外部 MCP 工具：{}（请在 ip.yaml 的 mcp_servers 中配置）",
            ids.join("、")
        );
    }
    if !report.missing_prices.is_empty() {
        println!("  带预算岗位缺少价格的模型（可用 --price <端点>/<模型>=<入>,<出> 补齐或在 ip.yaml 配置）：");
        for mp in &report.missing_prices {
            println!("    - {}（岗位 {}）", mp.model, mp.role);
        }
    }
    if !report.skipped.is_empty() {
        println!("  已跳过 {} 项：", report.skipped.len());
        for s in &report.skipped {
            println!("    - {}：{}", s.what, s.why);
        }
    }
    if args.apply {
        println!("导入完成。请重启 ip serve 使新的岗位、员工和路由规则生效。");
    } else {
        println!("以上仅为预览，未写入数据库。确认无误后加 --apply 执行导入。");
    }
    Ok(())
}

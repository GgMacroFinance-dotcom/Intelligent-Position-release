//! `ip export`：把这台主机上能带走的设定装进一个 `.ipctx` 文件（`docs/ip/desktop.md` 5.2）。

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, bail};
use ip_server::pack::{self, ExportOptions, ToolNote};

#[derive(clap::Args)]
pub struct ExportArgs {
    /// 组织配置文件。
    #[arg(long)]
    config: PathBuf,
    /// 写到哪里，后缀用 .ipctx。已经有这个文件时换掉。
    #[arg(long)]
    out: PathBuf,
    /// 团队上下文仓库的目录（TCMS 的 TCMS_REPO）。不给就不带团队上下文。
    #[arg(long)]
    context: Option<PathBuf>,
    /// 包的名字，给导入的人看；省略时用文件名。
    #[arg(long)]
    name: Option<String>,
    /// 外部工具是干什么的，写成 `<服务器名>=<一句话>`，可以写多个。
    #[arg(long = "tool-purpose", value_parser = pair)]
    tool_purposes: Vec<(String, String)>,
    /// 外部工具的说明页，写成 `<服务器名>=https://…`，可以写多个。
    #[arg(long = "tool-homepage", value_parser = pair)]
    tool_homepages: Vec<(String, String)>,
    /// 查到像密钥的内容时，抹掉再导出。不给这一项就停下，列出在哪，由你先改掉原文。
    #[arg(long)]
    redact_secrets: bool,
    /// 只照配置文件打包，不连数据库，来源用这个固定的 id。做单独发布的 I.P. 包（packs/）时用：同一个包每次写一样的，
    /// 用户以后导入新版时才认得出是同一个来源。
    #[arg(long)]
    source_id: Option<uuid::Uuid>,
}

fn pair(text: &str) -> Result<(String, String), String> {
    match text.split_once('=') {
        Some((id, value)) if !id.trim().is_empty() && !value.trim().is_empty() => {
            Ok((id.trim().to_string(), value.trim().to_string()))
        }
        _ => Err("要写成 <服务器名>=<内容>".into()),
    }
}

/// 用完就删的目录。
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> std::io::Result<Self> {
        let dir = std::env::temp_dir().join(format!("ip-export-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub async fn run(args: ExportArgs) -> anyhow::Result<()> {
    if !args.out.extension().is_some_and(|e| e.eq_ignore_ascii_case("ipctx")) {
        bail!("--out 的后缀要是 .ipctx");
    }
    let config = ip_server::Config::load(&args.config)?;
    // 不连数据库时用一个空的临时库，导出的代码不用分两种情况。
    let scratch = args.source_id.map(|_| Scratch::new()).transpose()?;
    let store = match &scratch {
        Some(dir) => ip_store::Store::open_sqlite(dir.0.join("ip.db")).await?,
        None => crate::open_store(&config).await?,
    };

    let mut tool_notes: BTreeMap<String, ToolNote> = BTreeMap::new();
    for (id, purpose) in args.tool_purposes {
        tool_notes.entry(id).or_default().purpose = purpose;
    }
    for (id, homepage) in args.tool_homepages {
        tool_notes.entry(id).or_default().homepage = Some(homepage);
    }
    let name = args.name.unwrap_or_else(|| {
        let stem = args.out.file_stem().unwrap_or_default();
        stem.to_string_lossy().into_owned()
    });
    let options = ExportOptions {
        name,
        context: args.context.as_deref(),
        listed_tools: pack::connect_and_list_tools(&config).await,
        tool_notes,
        source: args.source_id.map(|id| id.to_string()),
        ..ExportOptions::default()
    };
    let exported = pack::export(&config, &store, options).await?;

    if !exported.findings.is_empty() {
        println!("查到像密钥的内容：");
        for f in &exported.findings {
            println!("  - {}（{} 处）", f.place, f.count);
        }
        if !args.redact_secrets {
            bail!("没有导出。把上面这些改掉再来，或者加 --redact-secrets 抹掉再导出");
        }
        println!("这些地方在包里都换成了“[已脱敏]”，原文没动。");
    }
    pack::write_file(&exported.pack, &args.out).context("写包")?;

    let p = &exported.pack;
    println!("写好了 {}：", args.out.display());
    let roles: Vec<&str> = p.org.roles.iter().map(|r| r.name.as_deref().unwrap_or(&r.id)).collect();
    println!("  岗位 {} 个：{}", roles.len(), roles.join("、"));
    println!(
        "  员工 {} 位，定时任务 {} 个，路由规则 {} 条，有记忆的岗位 {} 个，团队上下文 {} 条",
        p.org.agents.len(),
        p.org.schedules.len(),
        p.router.as_ref().map_or(0, |r| r.rules.len()),
        p.memory.len(),
        pack::count_entries(&p.context)
    );
    for left in &p.manifest.left_out {
        println!("  没带：{left}");
    }
    for note in &exported.notes {
        println!("  注意：{note}");
    }
    println!("包里有组织内部的提示词、记忆和团队资料，发给别人之前先看一遍。");
    Ok(())
}

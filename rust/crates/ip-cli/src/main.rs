//! 命令行入口 `ip`：`ip serve` 启动服务，`ip desktop` 是桌面版的内核（由 App 拉起），`ip check` 检查配置能不能用，`ip data pull` 拉取公开数据，
//! `ip context` 查看和修改岗位的决策者笔记和记忆摘要，`ip subscription` 用官方 CLI 登录部署主人的订阅，
//! `ip bench` 跑性能基准，`ip eval` 用真实模型跑评测集，`ip local` 把这台电脑变成完整的运行环境，
//! `ip node` 让多台主机接同一个控制台（生成加入码、加入总控、退出）。

mod bench;
mod desktop;
mod eval;
mod export;
mod import;
// 只有服务器用的子命令（多节点、看护 PostgreSQL 的本机运行环境）不在 Windows 上编译（docs/ip/desktop.md 6.1）。
#[cfg(unix)]
mod local;
#[cfg(unix)]
mod node;

use std::net::SocketAddr;
use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[derive(Parser)]
#[command(name = "ip", version, about = "intelligent-position harness")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 启动 harness 服务。
    Serve {
        /// 监听地址；端口给 0 由系统分配。
        #[arg(long, default_value = "127.0.0.1:7878")]
        addr: SocketAddr,
        /// 组织配置文件（见 ip.example.yaml）。省略时只提供健康检查。
        #[arg(long)]
        config: Option<PathBuf>,
        /// 允许管理设备导出团队上下文。指定本机可读的 TCMS 仓库根目录，只导出当前已提交的快照。
        #[arg(long, requires = "config")]
        export_context: Option<PathBuf>,
    },
    /// 桌面版的内核，由 App 拉起（docs/ip/desktop.md 第 4 节）：数据放 SQLite，只听本机的随机端口，就绪后往标准输出写一行
    /// JSON（端口和令牌），标准输入断开就退出。版本号是桌面版自己的，和 `ip --version` 不同。
    /// 也可使用 `ip desktop backup / inspect / restore` 离线备份、校验与迁移完整工作区。
    #[command(version = ip_server::desktop::VERSION)]
    Desktop {
        /// 数据目录，没有就建。同一个目录同时只能有一个内核。
        #[arg(long)]
        home: Option<PathBuf>,
        /// 离线工作区备份与恢复子命令；省略时启动本机内核。
        #[command(subcommand)]
        action: Option<desktop::DesktopAction>,
    },
    /// 逐项检查配置里的端点、密钥、数据源、MCP 服务器、外部引擎（Codex、Claude Code）和 Slack 能不能用。有失败时退出码为 1。
    Check {
        /// 组织配置文件。
        #[arg(long)]
        config: PathBuf,
    },
    /// 数据源相关操作。
    #[command(subcommand)]
    Data(DataCommand),
    /// 岗位的决策者笔记和记忆摘要：查看、写入、清空。服务在运行时也能用，下一轮对话生效。
    #[command(subcommand)]
    Context(ContextCommand),
    /// 把岗位、员工、路由规则、岗位记忆和团队上下文导出成一个 I.P. 包（.ipctx，docs/ip/desktop.md 第 5 节），
    /// 在桌面版里导入。不带密钥、对话和历史。服务在运行时也能用。
    Export(export::ExportArgs),
    /// 把 `.ipctx` I.P. 包导入到 ToB 主机（默认仅预览差异，加 `--apply` 后写入数据库，重启 `ip serve` 生效）。
    Import(import::ImportArgs),
    /// 存储相关操作。
    #[command(subcommand)]
    Store(StoreCommand),
    /// 部署主人的 Claude / ChatGPT 订阅（docs/ip/m2-spec.md D-64）：登录、查状态、登出都直接交给官方 CLI，
    /// ip 不经手凭据。订阅只为主人工作。
    #[command(subcommand)]
    Subscription(SubscriptionCommand),
    /// 配对手机、电脑（backlog F-7）。改名和吊销在控制台“设备”页做。
    #[command(subcommand)]
    Device(DeviceCommand),
    /// 多节点（docs/ip/multi-node.md）：总控上生成加入码、列节点；节点主机上加入总控、退出。
    #[cfg(unix)]
    #[command(subcommand)]
    Node(node::NodeCommand),
    /// 本机运行环境（docs/ip/local-runtime.md）：装了 ip 和 tcms 的电脑自己就是一个运行环境，
    /// 数据库、团队上下文系统、I.P. 都在这台电脑上，装成登录后自动起的后台服务。
    #[cfg(unix)]
    #[command(subcommand)]
    Local(local::LocalCommand),
    /// 跑性能基准，结果以一行 JSON 打印。
    Bench(bench::BenchArgs),
    /// 用真实模型跑评测集，按程序判定的检查项打分，输出通过率和花费。全部通过时退出码为 0。
    Eval(eval::EvalArgs),
    /// 主机内部用：从 stdin 读一个 PDF 或 Word（docx），把文字写到 stdout（D-56）。`ip serve` 在子进程里调它，
    /// 解析坏文件出错也不拖垮主机。
    #[command(hide = true)]
    AttachmentText {
        /// 文件类型，`application/pdf` 或 docx 的类型。
        mime: String,
    },
}

#[derive(Subcommand)]
enum DataCommand {
    /// 按 catalog.yaml 里的 fetch 拉取国家统计局、FRED 等公开数据，并入 CSV。适合放进定时任务。
    Pull {
        /// 组织配置文件，用其中的 data_sources。
        #[arg(long)]
        config: PathBuf,
        /// 只拉这个数据源（名字）或这个序列（<数据源>/<序列>）。
        #[arg(long)]
        only: Option<String>,
    },
}

#[derive(Subcommand)]
enum SubscriptionCommand {
    /// 在这个终端里运行官方的登录：Claude Code 是 `claude auth login --claudeai`（打开或给出浏览器链接），
    /// Codex 是 `codex login --device-auth`（给出链接和一次性码，要先在 ChatGPT 的安全设置里打开设备码登录），
    /// Antigravity 是打开交互式的 `agy`（它自己走登录，没浏览器时给链接、贴回授权码；登好后退出）。
    Login(SubscriptionArgs),
    /// 运行官方的查状态命令（`claude auth status --text`、`codex login status`）；Antigravity 没有这个命令，
    /// 经 ACP 开一个会话试试。
    Status(SubscriptionArgs),
    /// 运行官方的登出命令；Antigravity 打开交互式的 `agy`，在里面输入 `/logout`。
    Logout(SubscriptionArgs),
}

#[derive(clap::Args)]
struct SubscriptionArgs {
    /// 哪一种 CLI。
    cli: CliArg,
    /// 单独登录配置了 codex.shell 命令审批的订阅岗位。省略时只操作共享登录。
    #[arg(long)]
    role: Option<String>,
    /// 组织配置文件，用其中的 data_dir 和引擎的 command。
    #[arg(long)]
    config: PathBuf,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum CliArg {
    ClaudeCode,
    Codex,
    /// Google Antigravity 的 `agy`（经 ACP 调，D-65）。
    Antigravity,
}

#[derive(Subcommand)]
enum DeviceCommand {
    /// 生成一个 2 分钟内有效、只能用一次的 6 位配对码。服务在运行时也能用。
    Pair {
        #[arg(long)]
        config: PathBuf,
        /// 配对后这台设备叫什么，比如“张三的手机”。用它连上后发的消息署这个名字。
        #[arg(long)]
        name: String,
        /// 控制台对外的地址，比如 https://ip.example.com。给了就在终端里画出二维码，手机扫码即可。
        #[arg(long)]
        url: Option<String>,
    },
}

#[derive(Subcommand)]
enum StoreCommand {
    /// 把 SQLite 版的 ip.db 导进配置里的 PostgreSQL（docs/ip/postgres-migration-plan.md 第 6 节）。
    /// 目标 schema 里已经有数据时拒绝；全部在一个事务里，逐表核对行数，对不上就回滚。旧库只读，不改不删。
    /// 导入时先停服务。
    ImportSqlite {
        #[arg(long)]
        config: PathBuf,
        /// 旧库文件；省略时用 <data_dir>/ip.db。
        #[arg(long)]
        from: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum ContextCommand {
    /// 打印一个岗位的决策者笔记和记忆摘要。
    Show {
        #[arg(long)]
        config: PathBuf,
        #[arg(long)]
        role: String,
    },
    /// 用文件内容整体覆盖一层。
    Set {
        #[arg(long)]
        config: PathBuf,
        #[arg(long)]
        role: String,
        #[arg(value_enum)]
        layer: LayerArg,
        /// UTF-8 文本文件。
        #[arg(long)]
        file: PathBuf,
    },
    /// 清空一层。
    Clear {
        #[arg(long)]
        config: PathBuf,
        #[arg(long)]
        role: String,
        #[arg(value_enum)]
        layer: LayerArg,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum LayerArg {
    /// 决策者笔记。
    Notes,
    /// 岗位记忆摘要。
    Memory,
}

impl From<LayerArg> for ip_runtime::memory::Layer {
    fn from(layer: LayerArg) -> Self {
        match layer {
            LayerArg::Notes => Self::Notes,
            LayerArg::Memory => Self::Summary,
        }
    }
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Serve {
            addr,
            config,
            export_context,
        } => {
            // 人发的 PDF、Word 在子进程里转成文字（D-56）：就是这个程序的 `attachment-text` 子命令。
            if let Ok(exe) = std::env::current_exe() {
                ip_server::attachment_text::use_subprocess(exe);
            }
            tracing_subscriber::fmt()
                .with_env_filter(
                    tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
                )
                .with_writer(std::io::stderr)
                .init();
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?
                .block_on(async move {
                    let app = match config {
                        Some(path) => {
                            let config = ip_server::Config::load(&path)?;
                            let app = ip_server::App::from_config(&config).await?;
                            Some(match export_context {
                                Some(repo) => app.with_export_context(repo),
                                None => app,
                            })
                        }
                        None => None,
                    };
                    ip_server::serve(addr, app).await
                })
        }
        Command::Desktop { home, action } => match action {
            Some(action) => desktop::run_action(action),
            None => {
                let home = home.ok_or_else(|| anyhow::anyhow!("启动桌面内核必须提供 --home <数据目录>"))?;
                desktop::run(home)
            }
        },
        Command::Check { config } => {
            let ok = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?
                .block_on(check(config));
            if !ok {
                std::process::exit(1);
            }
            Ok(())
        }
        Command::Data(DataCommand::Pull { config, only }) => tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?
            .block_on(pull(config, only)),
        Command::Context(command) => tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?
            .block_on(context(command)),
        Command::Export(args) => tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?
            .block_on(export::run(args)),
        Command::Import(args) => tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?
            .block_on(import::run(args)),
        Command::Store(command) => tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?
            .block_on(store(command)),
        Command::Subscription(command) => subscription(command),
        Command::Device(command) => tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?
            .block_on(device(command)),
        #[cfg(unix)]
        Command::Node(command) => tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?
            .block_on(node::main(command)),
        #[cfg(unix)]
        Command::Local(command) => local::main(command),
        Command::Bench(args) => bench::run(args),
        Command::Eval(args) => {
            tracing_subscriber::fmt()
                .with_env_filter(
                    tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
                )
                .with_writer(std::io::stderr)
                .init();
            eval::run(args)
        }
        Command::AttachmentText { mime } => ip_server::attachment_text::run_child(&mime).map_err(anyhow::Error::msg),
    }
}

/// 把终端交给官方 CLI，退出码照传（D-64）。ip 只建好订阅目录、指好配置目录，不读、不存、不转发任何凭据。
fn subscription(command: SubscriptionCommand) -> anyhow::Result<()> {
    use ip_engines::subscription::{self, CliAction, CliKind};
    let (action, args) = match command {
        SubscriptionCommand::Login(a) => (CliAction::Login, a),
        SubscriptionCommand::Status(a) => (CliAction::Status, a),
        SubscriptionCommand::Logout(a) => (CliAction::Logout, a),
    };
    let config = ip_server::Config::load(&args.config)?;
    let kind = match args.cli {
        CliArg::ClaudeCode => CliKind::ClaudeCode,
        CliArg::Codex => CliKind::Codex,
        CliArg::Antigravity => CliKind::Antigravity,
    };
    // 可执行文件用配置里同种引擎的 command，和派活时跑的是同一个。
    let (dir, program) = if let Some(role) = &args.role {
        anyhow::ensure!(kind == CliKind::Codex, "--role 只用于 Codex 命令审批岗位");
        anyhow::ensure!(!role.trim().is_empty(), "--role 不能为空");
        let engine = config.engines.get(role).filter(|e| e.cli_kind() == kind);
        let dir = match config.codex_approval_home(role) {
            Some(dir) => dir,
            // 删掉岗位或规则以后仍能退出原来的独立登录，不回退到共享目录。
            None if action == CliAction::Logout => {
                let shared = subscription::dir(&config.data_dir, kind);
                let dir = subscription::codex_approval_dir(&shared, role);
                anyhow::ensure!(dir.is_dir(), "岗位 {role} 没有独立的 Codex 登录目录");
                dir
            }
            None => anyhow::bail!("岗位 {role} 没有同时配置 Codex 订阅和 codex.shell 命令审批"),
        };
        (dir, engine.map_or(kind.default_command(), |e| e.command()))
    } else {
        let engine = config.engines.values().find(|e| e.cli_kind() == kind);
        (
            subscription::dir(&config.data_dir, kind),
            engine.map_or(kind.default_command(), |e| e.command()),
        )
    };
    if !config
        .engines
        .values()
        .any(|e| e.cli_kind() == kind && e.auth() == ip_engines::AuthMode::Subscription)
    {
        eprintln!(
            "提示：配置里还没有岗位用 {} 订阅（engines 里写 auth: subscription）。",
            kind.label()
        );
    }
    subscription::prepare(&dir, kind)?;
    if kind == CliKind::Antigravity && action == CliAction::Status {
        let probe = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(ip_engines::antigravity::probe_login(program, &dir));
        match probe {
            Ok(()) => {
                println!("Antigravity 已登录（{}）", dir.display());
                return Ok(());
            }
            Err(e) => {
                println!("Antigravity：{e}");
                std::process::exit(1);
            }
        }
    }
    match (kind, action) {
        (CliKind::Antigravity, CliAction::Login) => eprintln!(
            "接下来打开官方的 agy，请用部署主人本人的 Google 账号登录（没浏览器时它给出链接，在自己的浏览器里登录后把授权码贴回来）。\
             登好后退出 agy。订阅只为你本人工作，不要替别人登录。"
        ),
        (CliKind::Antigravity, CliAction::Logout) => {
            eprintln!("接下来打开官方的 agy，在里面输入 /logout 登出，然后退出。");
        }
        (_, CliAction::Login) => eprintln!(
            "接下来是 {} 官方的登录流程，请用部署主人本人的账号。订阅只为你本人工作，不要替别人登录。",
            kind.label()
        ),
        _ => {}
    }
    let status = subscription::cli_command(program, kind, &dir, action)
        .status()
        .map_err(|e| anyhow::anyhow!("运行 {program} 失败：{e}"))?;
    if !status.success() {
        std::process::exit(status.code().unwrap_or(1));
    }
    Ok(())
}

/// 逐个序列打印结果；有失败时以非零状态退出，方便定时任务报警。
async fn pull(config: PathBuf, only: Option<String>) -> anyhow::Result<()> {
    let config = ip_server::Config::load(&config)?;
    if config.data_sources.is_empty() {
        anyhow::bail!("配置里没有 data_sources");
    }
    let fetcher = ip_data::fetch::Fetcher::new().map_err(anyhow::Error::msg)?;
    let reports = ip_data::pull(
        &config.data_sources,
        std::path::Path::new("."),
        &fetcher,
        only.as_deref(),
    )
    .await?;
    if reports.is_empty() {
        println!("没有写了 fetch 的序列");
        return Ok(());
    }
    let mut failed = 0;
    for r in &reports {
        match &r.outcome {
            Ok(ok) => {
                let upstream = ok
                    .upstream_name
                    .as_deref()
                    .map(|n| format!("，指标：{n}"))
                    .unwrap_or_default();
                println!(
                    "✓ {}：取到 {} 期，最新 {}，共 {} 期{upstream}",
                    r.series, ok.fetched, ok.latest, ok.total
                );
            }
            Err(e) => {
                failed += 1;
                println!("✗ {}：{e}", r.series);
            }
        }
    }
    if failed > 0 {
        anyhow::bail!("{failed} 个序列拉取失败");
    }
    Ok(())
}

/// `ip store import-sqlite`。
async fn store(command: StoreCommand) -> anyhow::Result<()> {
    let StoreCommand::ImportSqlite { config, from } = command;
    let config = ip_server::Config::load(&config)?;
    let from = from.unwrap_or_else(|| config.data_dir.join("ip.db"));
    let db = config
        .database
        .resolve(&|var| std::env::var(var).ok())
        .map_err(anyhow::Error::msg)?;
    let report = ip_store::Store::import_sqlite(&db, &from).await?;
    for (table, rows) in &report.tables {
        match rows {
            Some(n) => println!("{table}：{n} 行"),
            None => println!("{table}：旧库里没有这张表，跳过"),
        }
    }
    println!(
        "已导入 schema {}。{} 没有改动，确认服务正常后再自己挪走或删掉。",
        db.schema,
        from.display()
    );
    Ok(())
}

/// 连上配置里的数据库。和运行中的服务同时写同一个库没问题（事件序号由数据库里的锁排好）。
async fn open_store(config: &ip_server::Config) -> anyhow::Result<ip_store::Store> {
    let db = config
        .database
        .resolve(&|var| std::env::var(var).ok())
        .map_err(anyhow::Error::msg)?;
    Ok(ip_store::Store::connect(&db).await?)
}

/// `ip device pair`：直接把配对码写进数据库，运行中的服务换令牌时读得到。
async fn device(command: DeviceCommand) -> anyhow::Result<()> {
    let DeviceCommand::Pair { config, name, url } = command;
    let config = ip_server::Config::load(&config)?;
    let store = open_store(&config).await?;
    let pairing = ip_server::devices::create_pairing(&store, &name, url.as_deref(), ip_core::now_ms())
        .await
        .map_err(anyhow::Error::msg)?;
    if let Some(link) = &pairing.link {
        if let Some(qr) = ip_server::devices::qr_terminal(link) {
            println!("{qr}");
        }
        println!("用手机相机扫上面的二维码，或者打开 {link}");
    } else if url.is_some() {
        anyhow::bail!("--url 要以 https:// 或 http:// 开头");
    }
    println!("配对码：{}（{}，2 分钟内有效，只能用一次）", pairing.code, pairing.name);
    println!("在控制台点“令牌”，输入这 6 位数字也可以。");
    Ok(())
}

/// `ip context`：直接读写数据库里的设置。和运行中的服务用同一个库，写入后下一轮对话就会带上。
async fn context(command: ContextCommand) -> anyhow::Result<()> {
    use ip_runtime::memory::{self, Layer};

    let (path, role) = match &command {
        ContextCommand::Show { config, role }
        | ContextCommand::Set { config, role, .. }
        | ContextCommand::Clear { config, role, .. } => (config, role),
    };
    let config = ip_server::Config::load(path)?;
    let role = ip_core::RoleId::from(role.as_str());
    if !config.roles.iter().any(|r| r.id == role) {
        anyhow::bail!("配置里没有岗位 {role}");
    }
    // 服务还没启动过时库里还没有表，连上时会建好，这样可以在第一次启动前就把笔记写好。
    let store = open_store(&config).await?;
    match command {
        ContextCommand::Show { .. } => {
            for (layer, title, max) in [
                (Layer::Notes, "决策者笔记", config.memory.notes_max_chars),
                (Layer::Summary, "岗位记忆摘要", config.memory.summary_max_chars),
            ] {
                match memory::get(&store, layer, &role).await? {
                    Some(entry) => {
                        let chars = entry.text.chars().count();
                        let over = if chars > max {
                            format!("，超过上限 {max} 字，只有前面的部分会放进提示词")
                        } else {
                            String::new()
                        };
                        println!("# {title}（{chars} 字{over}）\n{}\n", entry.text);
                    }
                    None => println!("# {title}\n（空）\n"),
                }
            }
            let threads = store.thread_memories(&role, 50).await?;
            println!("# 从对话里提炼的摘要（最近 {} 份）", threads.len());
            for m in &threads {
                println!(
                    "\n## {}（对话 {}）\n{}",
                    m.slug.as_deref().unwrap_or("无标题"),
                    m.thread_id,
                    m.summary.as_deref().unwrap_or_default()
                );
            }
            println!();
            if !config.memory.enabled_for(&role) {
                println!(
                    "注意：这个岗位没有开记忆（memory.enabled），岗位记忆摘要不会放进提示词，也不会从对话里提炼；决策者笔记不受影响。"
                );
            }
        }
        ContextCommand::Set { layer, file, .. } => {
            let text = std::fs::read_to_string(&file)?;
            if text.trim().is_empty() {
                anyhow::bail!("{} 是空的；要清空请用 ip context clear", file.display());
            }
            memory::put(&store, layer.into(), &role, &text, ip_core::now_ms()).await?;
            println!("已写入 {} 字", text.trim().chars().count());
        }
        ContextCommand::Clear { layer, .. } => {
            memory::put(&store, layer.into(), &role, "", ip_core::now_ms()).await?;
            println!("已清空");
        }
    }
    Ok(())
}

/// `ip check`：打印每项检查的结果，返回是否全部没有失败。
async fn check(path: PathBuf) -> bool {
    let config = match ip_server::Config::load(&path) {
        Ok(c) => c,
        Err(e) => {
            println!("✗ 配置文件 {}：{e}", path.display());
            return false;
        }
    };
    println!("✓ 配置文件 {}：格式正确", path.display());
    let report = ip_server::check::check(&config, &|var| std::env::var(var).ok()).await;
    print!("{}", report.render());
    !report.failed()
}

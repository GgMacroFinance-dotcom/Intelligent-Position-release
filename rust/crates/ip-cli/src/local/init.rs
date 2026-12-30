//! `ip local init`：把这台电脑准备成一个运行环境（`docs/ip/local-runtime.md` 第 4 节）。
//!
//! 建目录 → initdb → 临时起 PostgreSQL 建 I.P. 和 TCMS 各自的角色和 schema → 建上下文仓库 →
//! 给每个岗位发 TCMS 令牌 → 写 secrets.env、ip.yaml、local.json → 停 PostgreSQL。
//! `local.json` 最后写：它在就说明初始化做完了。

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use nix::sys::signal::Signal;

use super::config_gen;
use super::home::{Home, STATE_VERSION, State, random_secret, tcms_token_env, write_atomic};
use super::procs;

/// 至少要这个版本的 PostgreSQL（`ip-store` 和 TCMS 的要求）。
const MIN_PG_MAJOR: u32 = 14;

#[derive(clap::Args)]
pub struct InitArgs {
    /// 运行环境放在哪。默认 IP_HOME，再默认 ~/.ip。
    #[arg(long)]
    pub home: Option<PathBuf>,
    /// PostgreSQL 的 bin 目录（要有 initdb、postgres、psql、pg_isready）。
    /// 默认依次找 <home>/pgsql/bin（安装脚本下载的）、pg_config --bindir、PATH 里的 initdb。
    #[arg(long)]
    pub pg_bin: Option<PathBuf>,
    /// tcms 可执行文件。默认找和 ip 放在一起的，再找 PATH 里的。
    #[arg(long)]
    pub tcms: Option<PathBuf>,
    /// 示例配置 ip.example.yaml 和示例数据所在的目录：发布包里是 share/，源码里是 rust/。
    /// 默认是 ip 所在目录旁边的 ../share。
    #[arg(long)]
    pub share: Option<PathBuf>,
    /// 控制台（ip serve）的监听地址。改成非本机地址前先读 docs/ip/local-runtime.md 第 6 节。
    #[arg(long, default_value = "127.0.0.1:7878")]
    pub addr: SocketAddr,
    /// tcms serve 监听 127.0.0.1 的哪个端口（审核页也在这里）。
    #[arg(long, default_value_t = 7341)]
    pub tcms_port: u16,
    /// PostgreSQL 监听 127.0.0.1 的哪个端口。默认从 54329 起找一个空的。
    #[arg(long)]
    pub pg_port: Option<u16>,
}

pub async fn run(args: InitArgs) -> Result<()> {
    let home = Home::resolve(args.home.clone())?;
    if home.state_path().exists() {
        bail!(
            "{} 已经初始化过。要重来，先停掉服务（ip local service uninstall），再删掉这个目录",
            home.root.display()
        );
    }
    if home.pg_data().exists() {
        bail!(
            "{} 里有上次没做完的初始化（数据库目录已经在了）。删掉这个目录再运行一次",
            home.root.display()
        );
    }
    if !args.addr.ip().is_loopback() {
        bail!(
            "--addr {} 不是本机地址。本机运行环境默认只给这台电脑自己用；要让手机连，先读 docs/ip/local-runtime.md 第 6 节，\
             初始化以后在 ip.yaml 里配好 auth_token_env，再改 local.json 的 ip_addr",
            args.addr
        );
    }

    // 先把要用的东西都找齐，缺了在动手之前就报。
    let pg_bin = find_pg_bin(&home, args.pg_bin.as_deref())?;
    let pg_version = procs::version(&pg_bin.join("postgres")).await?;
    match procs::pg_major(&pg_version) {
        Some(v) if v >= MIN_PG_MAJOR => {}
        _ => bail!(
            "{} 是 `{pg_version}`，要 PostgreSQL {MIN_PG_MAJOR} 以上",
            pg_bin.display()
        ),
    }
    for tool in ["initdb", "psql", "pg_isready"] {
        if !pg_bin.join(tool).is_file() {
            bail!("{} 里没有 {tool}", pg_bin.display());
        }
    }
    let tcms = find_tcms(args.tcms.as_deref())?;
    let tcms_version = procs::version(&tcms).await?;
    let git = which("git")
        .context("找不到 git：团队上下文仓库是一个 git 仓库。先装 git（macOS 上运行 xcode-select --install）")?;
    let share = find_share(args.share.as_deref())?;
    let example_path = share.join("ip.example.yaml");
    let example = std::fs::read_to_string(&example_path).with_context(|| format!("读 {}", example_path.display()))?;
    let example_config = ip_server::Config::from_yaml(&example).map_err(|e| anyhow::anyhow!("{e}"))?;
    let roles: Vec<String> = example_config.roles.iter().map(|r| r.id.to_string()).collect();
    let sandbox = config_gen::LocalSandbox::detect(which("bwrap").is_some());
    let pg_port = match args.pg_port {
        Some(p) => p,
        None => free_port(54329..54400).context("54329 到 54399 都被占了，用 --pg-port 指定一个空端口")?,
    };

    println!("本机运行环境：{}", home.root.display());
    println!("  PostgreSQL：{}（{pg_version}），端口 {pg_port}", pg_bin.display());
    println!(
        "  团队上下文：{}（{tcms_version}），端口 {}",
        tcms.display(),
        args.tcms_port
    );
    println!("  示例配置：{}", example_path.display());

    let state = State {
        version: STATE_VERSION,
        pg_bin,
        pg_port,
        tcms,
        tcms_port: args.tcms_port,
        ip_addr: args.addr,
    };

    for dir in [&home.root, &home.socket_dir(), &home.data_dir(), &home.logs_dir()] {
        create_private_dir(dir)?;
    }
    create_private_dir(&home.root.join("pg"))?;

    // 1. initdb。超级用户的密码经临时文件交给 initdb（只有本人可读），用完删掉。
    let su_password = random_secret();
    let pwfile = home.root.join("pg").join("initdb-password.tmp");
    write_atomic(&pwfile, su_password.as_bytes(), 0o600)?;
    let initdb = tokio::process::Command::new(state.pg_tool("initdb"))
        .arg("-D")
        .arg(home.pg_data())
        .args(["-U", "postgres", "-A", "scram-sha-256", "-E", "UTF8", "--no-locale"])
        .arg(format!("--pwfile={}", pwfile.display()))
        .stdout(std::process::Stdio::null())
        .status()
        .await;
    let _ = std::fs::remove_file(&pwfile);
    let initdb = initdb.context("运行 initdb")?;
    if !initdb.success() {
        bail!("initdb 失败（{initdb}）");
    }
    println!("✓ 建好数据库目录");

    // 2. 临时起 PostgreSQL，做完后面几步再停。
    let mut pg = procs::spawn_postgres(&home, &state)?;
    let result = with_postgres(&home, &mut pg, &state, &su_password, &git, &roles).await;
    procs::stop(&mut pg, Signal::SIGINT, Duration::from_secs(30), "PostgreSQL").await;
    let (ip_pw, tcms_pw, tokens, reviewer) = result?;

    // 3. 密钥：只有本人可读写。
    let url = |user: &str, pw: &str| format!("postgres://{user}:{pw}@127.0.0.1:{pg_port}/{}", procs::DB_NAME);
    let mut secrets = String::from(
        "# 本机运行环境的密钥（ip local init 生成）。只有你自己能读写这个文件；不要发给别人、不要放进 git。\n\
         # 改了以后重启服务生效：ip local service restart（没装成服务的，重新运行 ip local run）。\n\n\
         # 模型的 key：示例配置默认所有岗位用智谱 GLM。填好这一行再启动；换成别家的见 ip.yaml 里 endpoints 的注释。\n\
         # GLM_API_KEY=\n\
         # OPENAI_API_KEY=\n\
         # 宏观数据用自己的 FRED key 直连官方接口（可选）：\n\
         # FRED_API_KEY=\n\n\
         # 以下由 ip local init 生成，一般不用动。\n",
    );
    secrets.push_str(&format!("IP_DATABASE_URL={}\n", url("ip_app", &ip_pw)));
    secrets.push_str(&format!("TCMS_DATABASE_URL={}\n", url("tcms_app", &tcms_pw)));
    secrets.push_str(&format!("PG_SUPERUSER_PASSWORD={su_password}\n"));
    secrets.push_str("# 登录团队上下文审核页（http://127.0.0.1:<tcms 端口>/review）用的令牌：\n");
    secrets.push_str(&format!("TCMS_REVIEWER_TOKEN={reviewer}\n"));
    for (role, token) in &tokens {
        secrets.push_str(&format!("{}={token}\n", tcms_token_env(role)));
    }
    write_atomic(&home.secrets_path(), secrets.as_bytes(), 0o600)?;

    // 4. 组织配置。
    let macro_mcp = [share.join("macro-mcp"), share.join("..").join("macro-mcp")]
        .into_iter()
        .find(|d| d.join("bin").join("whichapi-macro.js").is_file())
        .map(|d| std::fs::canonicalize(&d).unwrap_or(d));
    let tcms_url = format!("http://{}/mcp", procs::tcms_addr(&state));
    let tcms_roles: Vec<(String, String)> = roles.iter().map(|r| (r.clone(), tcms_token_env(r))).collect();
    let config_text = config_gen::render(
        &example,
        &config_gen::Params {
            data_dir: &home.data_dir(),
            share: &share,
            macro_mcp: macro_mcp.as_deref(),
            sandbox,
            tcms_url: &tcms_url,
            tcms_roles: &tcms_roles,
        },
    )?;
    write_atomic(&home.config_path(), config_text.as_bytes(), 0o644)?;
    let config = ip_server::Config::load(&home.config_path()).map_err(|e| anyhow::anyhow!("{e}"))?;
    config
        .validate()
        .map_err(|e| anyhow::anyhow!("生成的 ip.yaml 没通过校验：{e}"))?;

    // 5. 最后写 local.json：它在就说明初始化做完了。
    home.save_state(&state)?;

    println!("✓ 初始化完成");
    if sandbox == config_gen::LocalSandbox::None {
        println!();
        println!(
            "警告：未找到可用的沙箱，本机配置为无隔离模式。员工的 shell 命令以你的权限运行，没有沙箱网络隔离和每条命令的资源上限。"
        );
        println!("仅限无敏感数据的一次性调试环境。正常使用前请先配置 bubblewrap 或 macOS seatbelt 并重新自检。");
        println!(
            "      Linux 上装 bubblewrap（如 sudo apt install bubblewrap）后，把 ip.yaml 里 sandbox.mode 改回 bubblewrap。"
        );
    }
    if macro_mcp.is_none() {
        println!();
        println!("注意：没找到 macro-mcp，宏观研报岗位的取数工具暂时用不了（其他照常）。");
    }
    println!();
    println!("下一步：");
    println!(
        "  1. 打开 {}，把模型的 key 填进去（默认是 GLM_API_KEY）",
        home.secrets_path().display()
    );
    println!(
        "  2. 装成开机自启的后台服务：ip local service install{}",
        home_flag(&args.home)
    );
    println!("     或者先在前台试一下：ip local run{}", home_flag(&args.home));
    println!("  3. 浏览器打开控制台 http://{}/", state.ip_addr);
    println!(
        "     团队上下文审核页 http://{}/review（令牌是 secrets.env 里的 TCMS_REVIEWER_TOKEN）",
        procs::tcms_addr(&state)
    );
    Ok(())
}

/// 数据库起着时做的几步，返回 I.P. 和 TCMS 的数据库密码、每个岗位的 TCMS 令牌、审核令牌。
async fn with_postgres(
    home: &Home,
    pg: &mut tokio::process::Child,
    state: &State,
    su_password: &str,
    git: &Path,
    roles: &[String],
) -> Result<(String, String, Vec<(String, String)>, String)> {
    procs::wait_postgres(state, pg, Duration::from_secs(60)).await?;

    let ip_pw = random_secret();
    let tcms_pw = random_secret();
    // 和 Docker 部署的 deploy/postgres-init/01-roles.sh 一样：两个应用角色各管自己的 schema，互不授权。
    // 密码是十六进制，直接写进 SQL 字面量是安全的。
    procs::psql(
        state,
        su_password,
        "postgres",
        &format!("CREATE DATABASE {};\n", procs::DB_NAME),
    )
    .await?;
    let db = procs::DB_NAME;
    let sql = format!(
        "REVOKE CREATE ON SCHEMA public FROM PUBLIC;\n\
         REVOKE ALL ON DATABASE {db} FROM PUBLIC;\n\
         CREATE ROLE ip_app LOGIN PASSWORD '{ip_pw}';\n\
         GRANT CONNECT ON DATABASE {db} TO ip_app;\n\
         CREATE SCHEMA ip AUTHORIZATION ip_app;\n\
         ALTER ROLE ip_app SET search_path = ip;\n\
         CREATE ROLE tcms_app LOGIN PASSWORD '{tcms_pw}';\n\
         GRANT CONNECT ON DATABASE {db} TO tcms_app;\n\
         CREATE SCHEMA tcms AUTHORIZATION tcms_app;\n\
         ALTER ROLE tcms_app SET search_path = tcms;\n"
    );
    procs::psql(state, su_password, db, &sql).await?;
    println!("✓ 建好 I.P. 和团队上下文各自的数据库角色");

    // 上下文仓库：空的 git 仓库，分支叫 main（和 TCMS 的 Docker 入口一样）。
    let repo = home.context_repo();
    let status = tokio::process::Command::new(git)
        .args(["init", "-q", "-b", "main"])
        .arg(&repo)
        .status()
        .await
        .context("运行 git init")?;
    if !status.success() {
        bail!("git init {} 失败（{status}）", repo.display());
    }

    let env = vec![(
        "TCMS_DATABASE_URL".to_string(),
        format!("postgres://tcms_app:{tcms_pw}@127.0.0.1:{}/{db}", state.pg_port),
    )];
    let mut tokens = Vec::new();
    for role in roles {
        let secret = tcms_token(
            home,
            state,
            &env,
            &[
                "token",
                "add",
                "--json",
                "--name",
                &format!("I.P. {role}"),
                "--role",
                role,
            ],
        )
        .await
        .with_context(|| format!("给岗位 {role} 发团队上下文令牌"))?;
        tokens.push((role.clone(), secret));
    }
    let reviewer = tcms_token(
        home,
        state,
        &env,
        &["token", "add", "--json", "--reviewer", "--name", "本机主人"],
    )
    .await
    .context("发审核令牌")?;
    println!("✓ 建好团队上下文仓库，给 {} 个岗位发了令牌", tokens.len());
    Ok((ip_pw, tcms_pw, tokens, reviewer))
}

/// 跑一次 `tcms token add --json ...`，取出明文。
async fn tcms_token(home: &Home, state: &State, env: &[(String, String)], args: &[&str]) -> Result<String> {
    let out = procs::tcms_command(home, state, env)
        .args(args)
        .stderr(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .output()
        .await?;
    if !out.status.success() {
        bail!(
            "tcms 失败（{}）：{}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).context("tcms token add 的输出不是 JSON")?;
    v.get("secret")
        .and_then(|s| s.as_str())
        .map(str::to_string)
        .context("tcms token add 的输出里没有 secret")
}

fn home_flag(arg: &Option<PathBuf>) -> String {
    arg.as_ref()
        .map(|p| format!(" --home {}", p.display()))
        .unwrap_or_default()
}

fn create_private_dir(dir: &Path) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .with_context(|| format!("建目录 {}", dir.display()))?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    Ok(())
}

fn find_pg_bin(home: &Home, arg: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = arg {
        return absolute(p);
    }
    let bundled = home.root.join("pgsql").join("bin");
    if bundled.join("postgres").is_file() {
        return Ok(bundled);
    }
    if let Ok(out) = std::process::Command::new("pg_config").arg("--bindir").output()
        && out.status.success()
    {
        let dir = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        if dir.join("postgres").is_file() && dir.join("initdb").is_file() {
            return Ok(dir);
        }
    }
    if let Some(initdb) = which("initdb")
        && let Some(dir) = initdb.parent()
        && dir.join("postgres").is_file()
    {
        return Ok(dir.to_path_buf());
    }
    bail!(
        "找不到 PostgreSQL（{MIN_PG_MAJOR} 以上）。用安装脚本安装会自动下载一份；也可以自己装好后用 --pg-bin 指向它的 bin 目录\
         （比如 /usr/lib/postgresql/17/bin、/opt/homebrew/opt/postgresql@17/bin）"
    )
}

fn find_tcms(arg: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = arg {
        return absolute(p);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && dir.join("tcms").is_file()
    {
        return Ok(dir.join("tcms"));
    }
    which("tcms").context("找不到 tcms（团队上下文系统）。发布包里它和 ip 放在一起；从源码装的用 --tcms 指定")
}

fn find_share(arg: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = arg {
        return absolute(p);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let share = dir.join("..").join("share");
        if share.join("ip.example.yaml").is_file() {
            return absolute(&share);
        }
    }
    bail!("找不到示例配置。发布包里在 share/ip.example.yaml；从源码运行时加 --share <仓库>/rust")
}

fn absolute(p: &Path) -> Result<PathBuf> {
    let p = if p.is_relative() {
        std::env::current_dir()?.join(p)
    } else {
        p.to_path_buf()
    };
    Ok(std::fs::canonicalize(&p).unwrap_or(p))
}

/// 在 PATH 里找一个可执行文件。
pub fn which(name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt as _;
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| {
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}

fn free_port(range: std::ops::Range<u16>) -> Option<u16> {
    range
        .into_iter()
        .find(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok())
}

//! 用户在“工具”页接的 MCP 服务器（`docs/ip/desktop.md` 7.3）。
//!
//! 怎么接由 App 存着（系统安全存储），每次启动经环境变量 [`TOOLS_ENV`] 交给内核，和模型 key 一样；内核不存、不写进
//! `ip.yaml`，导出时只剩声明。`ip.yaml` 里手写的 `mcp_servers` 照样能用，“工具”页只列出来，不能改。
//!
//! 命令和地址只从这两处来。I.P. 包里的 `tool_needs` 只拿来显示和比对，不会变成要执行的命令。
//!
//! 两个接口，规则和 `/pack/*` 一样（同源、令牌、“管理”权限）：`GET /tools` 看接了什么、哪些岗位还缺什么；
//! `POST /tools/test` 试连一次，列出工具，不留下连接。ToB 的 `GET /tools` 只列状态和授权，不返回连接细节。

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use ip_core::RoleId;
use ip_mcp::{ListedTool, McpError, ServerConfig};
use serde::{Deserialize, Serialize};

use super::StartError;
use crate::App;
use crate::pack::{Failure, Gap, admin_only, bad, declared, gaps, internal};

/// App 里接的工具放在这个环境变量里：一段 JSON，服务器名到 [`AppServer`]。
pub const TOOLS_ENV: &str = "OPENIP_TOOLS";

/// App 给的一个服务器。字段名和 `ip.yaml` 的 `mcp_servers` 一样，只收“工具”页上有的几项，多一项都报错。
/// 令牌和环境变量的值不在里面，只写放在内核的哪个环境变量里。
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct AppServer {
    command: String,
    args: Vec<String>,
    env_from: BTreeMap<String, String>,
    url: Option<String>,
    bearer_token_env: Option<String>,
    roles: Vec<RoleId>,
    tools: Vec<String>,
}

impl AppServer {
    fn into_config(self, machine: &Machine) -> ServerConfig {
        let mut config = ServerConfig {
            command: self.command,
            args: self.args,
            env_from: self.env_from,
            url: self.url,
            bearer_token_env: self.bearer_token_env,
            roles: self.roles,
            tools: self.tools,
            ..ServerConfig::default()
        };
        if config.url.is_none() {
            machine.prepare(&mut config);
        }
        config
    }
}

/// 接上的外部工具。
pub(crate) struct Tools {
    /// 用户在“工具”页接的。
    app: BTreeMap<String, ServerConfig>,
    /// 上面的，加上 `ip.yaml` 里的。
    all: BTreeMap<String, ServerConfig>,
}

impl Tools {
    /// `text` 是 [`TOOLS_ENV`] 的内容。
    pub fn load(text: Option<&str>, file: &BTreeMap<String, ServerConfig>) -> Result<Self, StartError> {
        let bad = |e: String| StartError::config(format!("App 给的工具（{TOOLS_ENV}）不对：{e}"));
        let given: BTreeMap<String, AppServer> = match text.filter(|t| !t.trim().is_empty()) {
            Some(text) => serde_json::from_str(text).map_err(|e| bad(e.to_string()))?,
            None => BTreeMap::new(),
        };
        let machine = Machine::here();
        let mut app = BTreeMap::new();
        for (id, server) in given {
            if file.contains_key(&id) {
                return Err(StartError::config(format!(
                    "工具 {id} 在“工具”页接过，ip.yaml 里又写了一遍，删掉 ip.yaml 里的那一个"
                )));
            }
            // `ip.yaml` 里空着表示全部；这里不沿用，免得岗位都删掉以后变成谁都能用。
            if server.roles.is_empty() || server.tools.is_empty() {
                return Err(bad(format!("{id} 没写给哪些岗位、哪些工具")));
            }
            let config = server.into_config(&machine);
            config.validate().map_err(|e| bad(format!("{id}：{e}")))?;
            app.insert(id, config);
        }
        let mut all = file.clone();
        all.extend(app.clone());
        Ok(Self { app, all })
    }

    pub fn app(&self) -> &BTreeMap<String, ServerConfig> {
        &self.app
    }

    pub fn all(&self) -> &BTreeMap<String, ServerConfig> {
        &self.all
    }
}

/// 去哪找本机程序。
///
/// 从访达、程序坞打开的 App 只有系统自带的几个 `PATH` 目录，用户在终端里能用的 `npx`、`uvx` 找不到，所以补上常见的安装位置；
/// Windows 上 `npx` 其实是 `npx.cmd`，不带扩展名也找不到。
struct Machine {
    path: Vec<PathBuf>,
    /// Windows 的 `PATHEXT`；别的系统为空。
    extensions: Vec<String>,
    home: Option<PathBuf>,
}

impl Machine {
    fn here() -> Self {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .filter(|h| !h.is_empty())
            .map(PathBuf::from);
        let mut path: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        let mut extensions = Vec::new();
        if cfg!(windows) {
            let given = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
            extensions.extend(given.split(';').filter(|e| !e.is_empty()).map(str::to_lowercase));
        } else {
            let in_home = [".local/bin", ".cargo/bin", ".volta/bin", ".bun/bin"];
            let more = ["/opt/homebrew/bin", "/usr/local/bin"]
                .into_iter()
                .map(PathBuf::from)
                .chain(home.iter().flat_map(|h| in_home.map(|d| h.join(d))));
            for dir in more {
                if !path.contains(&dir) {
                    path.push(dir);
                }
            }
        }
        Self { path, extensions, home }
    }

    /// 换成找到的完整路径；找不到时原样留着，连的时候会报找不到。
    fn prepare(&self, config: &mut ServerConfig) {
        let mut path = self.path.clone();
        if let Some(found) = self.find(&config.command) {
            // 用户填了 `~/.nvm/…/bin/npx` 这样的完整路径时，它自己还要找同一个目录里的 `node`。
            if let Some(dir) = found.parent()
                && !path.iter().any(|d| d == dir)
            {
                path.insert(0, dir.to_path_buf());
            }
            config.command = found.display().to_string();
        }
        let named = |var: &String| var.eq_ignore_ascii_case("PATH");
        if !config.env_from.keys().any(named)
            && let Ok(path) = std::env::join_paths(path)
            && let Ok(path) = OsString::into_string(path)
        {
            config.env.insert("PATH".into(), path);
        }
        // 和用户自己在终端里跑一样，从个人目录开始，不落在 App 的安装目录里。
        config.cwd = self.home.clone().filter(|h| h.is_dir());
    }

    fn find(&self, command: &str) -> Option<PathBuf> {
        let written = match (command.strip_prefix("~/"), &self.home) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => PathBuf::from(command),
        };
        // 分隔符统一成系统自己的：Windows 上 `npx.cmd` 交给 cmd.exe 跑，路径里的 `/` 会被当成开关。
        let written: PathBuf = written.components().collect();
        if written.is_absolute() {
            return self.with_extension(&written);
        }
        if command.is_empty() || written.components().count() != 1 {
            return None;
        }
        self.path.iter().find_map(|dir| self.with_extension(&dir.join(command)))
    }

    fn with_extension(&self, path: &Path) -> Option<PathBuf> {
        let has_one = path.extension().is_some_and(|e| {
            let e = format!(".{}", e.to_string_lossy().to_lowercase());
            self.extensions.contains(&e)
        });
        // 有 PATHEXT 时先认扩展名：npm 会在同一个目录里放一个不带扩展名、只给 Unix 用的 `npx`。
        if !has_one {
            for e in &self.extensions {
                let mut name = path.as_os_str().to_os_string();
                name.push(e);
                if runnable(Path::new(&name)) {
                    return Some(name.into());
                }
            }
        }
        runnable(path).then(|| path.to_path_buf())
    }
}

fn runnable(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    meta.is_file()
}

/// 主机和本机都可查看已配置的能力。只有本机能执行试连和改价。
pub(crate) fn routes(app: &App) -> Router {
    let routes = Router::new().route("/tools", get(list));
    let routes = if app.tools.is_some() {
        routes
            .route("/tools/test", post(test))
            .route("/pricing", post(super::pricing::pricing))
    } else {
        routes.route("/model-prices", get(super::pricing::host_prices))
    };
    routes
        .layer(axum::middleware::from_fn_with_state(app.clone(), admin_only))
        .with_state(app.clone())
}

#[derive(Serialize)]
struct View {
    servers: Vec<ServerView>,
    needs: Vec<NeedView>,
}

#[derive(Serialize)]
struct ServerView {
    id: String,
    /// 在“工具”页接的；false 是写在 `ip.yaml` 里的。
    app: bool,
    state: ServerState,
    /// 没连上的原因。
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// 为空表示所有岗位。
    roles: Vec<RoleId>,
    /// 交给员工的工具；为空表示服务器有什么给什么。
    tools: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ServerState {
    Connected,
    /// 启动以后第一次连，还没有结果。
    Connecting,
    /// 没连上，过一会儿自己再试。
    Retrying,
    /// 没连上，这次运行不再试。
    Failed,
}

/// 一个包声明的一项，和还缺什么。都是包里写的话，只给人看。
#[derive(Serialize)]
struct NeedView {
    id: String,
    /// 哪个 I.P. 包声明的。
    pack: String,
    purpose: String,
    homepage: Option<String>,
    roles: Vec<String>,
    tools: Vec<String>,
    gaps: Vec<Gap>,
}

async fn list(State(app): State<App>) -> Result<Json<View>, Failure> {
    let local = app.tools.as_ref();
    let configured = local
        .map(|tools| tools.all())
        .or_else(|| app.org_admin.as_ref().map(|admin| &admin.base.mcp_servers));
    let Some(configured) = configured else {
        return Ok(Json(View {
            servers: Vec::new(),
            needs: Vec::new(),
        }));
    };
    let down = app.mcp.as_ref().map(|hub| hub.unavailable()).unwrap_or_default();
    let servers = configured.iter().map(|(id, config)| {
        let down = down.iter().find(|u| &u.name == id);
        let state = match down {
            None => ServerState::Connected,
            Some(u) if matches!(u.error, McpError::Connecting { .. }) => ServerState::Connecting,
            Some(u) if u.reconnecting => ServerState::Retrying,
            Some(_) => ServerState::Failed,
        };
        ServerView {
            id: id.clone(),
            app: local.is_some_and(|tools| tools.app.contains_key(id)),
            state,
            error: match state {
                ServerState::Retrying | ServerState::Failed if local.is_some() => down.map(|u| reason(&u.error)),
                ServerState::Retrying | ServerState::Failed => None,
                ServerState::Connected | ServerState::Connecting => None,
            },
            roles: config.roles.clone(),
            tools: config.tools.clone(),
        }
    });
    let org = app.org();
    let needs = if local.is_some() {
        declared(app.runtime().store()).await.map_err(internal)?
    } else {
        Vec::new()
    };
    let needs = needs.into_iter().filter_map(|d| {
        let mut need = d.need;
        // 删掉了的岗位不用管。
        need.roles
            .retain(|r| org.roles.iter().any(|role| role.id.as_str() == r.as_str()));
        (!need.roles.is_empty()).then(|| NeedView {
            gaps: gaps(&need, configured),
            id: need.id,
            pack: d.pack,
            purpose: need.purpose,
            homepage: need.homepage,
            roles: need.roles,
            tools: need.tools,
        })
    });
    Ok(Json(View {
        servers: servers.collect(),
        needs: needs.collect(),
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TestBody {
    id: String,
    server: AppServer,
    /// `server` 里提到的环境变量的值。只用这一次，不存。
    #[serde(default)]
    secrets: BTreeMap<String, String>,
}

#[derive(Serialize)]
struct Tested {
    tools: Vec<ListedTool>,
}

/// 试连。本机程序会真的跑起来，所以 App 先让人确认再调。App 断开时跟着停，子进程不留下。
async fn test(State(_): State<App>, Json(body): Json<TestBody>) -> Result<Json<Tested>, Failure> {
    let TestBody { id, server, secrets } = body;
    let config = server.into_config(&Machine::here());
    // 除了这次给的，只有找程序、写缓存要用的那几个；内核自己的环境变量（模型 key）试连时也拿不到。
    let env = |var: &str| match secrets.get(var) {
        Some(value) => Some(value.clone()),
        None if ip_mcp::BASE_ENV.contains(&var) => std::env::var(var).ok(),
        None => None,
    };
    match ip_mcp::probe(&id, &config, &env).await {
        Ok(tools) => Ok(Json(Tested { tools })),
        Err(e) => {
            let mut text = reason(&e);
            // 程序把自己的 key 打在错误里时，不显示出来。
            for value in secrets.values().filter(|v| v.len() >= 4) {
                text = text.replace(value.as_str(), "***");
            }
            Err(bad(text))
        }
    }
}

/// 给用户看的原因：不提“MCP 服务器某某”，页面上本来就写着是哪一个。
fn reason(error: &McpError) -> String {
    match error {
        McpError::Spawn { error, .. } => error.clone(),
        McpError::Connect { error, .. } => match hint(error) {
            Some(hint) => format!("{hint}\n{error}"),
            None => error.clone(),
        },
        McpError::MissingEnv { .. } => "令牌或环境变量是空的，重新填一次".into(),
        McpError::BadConfig { reason, .. } => reason.clone(),
        e => e.to_string(),
    }
}

/// 几种常见的失败先说人话，原话跟在后面。
fn hint(error: &str) -> Option<&'static str> {
    let any = |words: &[&str]| words.iter().any(|w| error.contains(w));
    if any(&["HTTP 401", "HTTP 403", "Auth required"]) {
        Some("服务器不接受这个访问令牌，或者要先登录（现在只支持填访问令牌）")
    } else if any(&["HTTP 404", "HTTP 405"]) {
        Some("这个地址上没有 MCP 服务，看看是不是少了后面的路径（常见的是 /mcp）")
    } else if any(&["error sending request"]) {
        Some("连不上这个地址")
    } else if any(&["connection closed", "Connection closed"]) {
        Some("程序没按 MCP 的方式回话就退出了")
    } else {
        None
    }
}

#[cfg(test)]
mod tests;

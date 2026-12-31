//! 编在进程里的团队上下文（`docs/ip/desktop.md` 8.2、8.3）。
//!
//! 员工只经 [`TeamBackend`] 用它：身份由这里按员工的岗位给，模型改不了。批准提议只能在审核页上做，
//! 打开审核页的登录码只在人经 `/ws` 要的时候给（`open_context_review`，要“管理”权限），员工没有这条路。

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use ip_core::{Agent, RoleId};
use ip_mcp::server::BoxFuture;
use ip_models::ToolSpec;
use ip_runtime::team::{LocalTeam, TeamBackend};
use serde_json::{Map, Value};
use tcms_embed::{AgentIdentity, LocalLogins, Options, ReviewPage, Reviewer, Tcms};

use super::StartError;

/// 批准、拒绝提议时记谁：桌面版只有电脑的主人自己。
const REVIEWER: &str = "我";

pub(crate) struct Team {
    tcms: Arc<Tcms>,
    routes: axum::Router,
    logins: Arc<LocalLogins>,
    /// 内核自己的地址，开始监听后才有。
    address: OnceLock<SocketAddr>,
}

impl Team {
    pub async fn open(db: PathBuf, repo: PathBuf) -> Result<Self, StartError> {
        let failed = |e: tcms_embed::Error| StartError::db(format!("团队上下文打不开：{e}"));
        let tcms = Tcms::open(Options { db, repo }).await.map_err(failed)?;
        let ReviewPage { router, logins } = tcms.review_page(REVIEWER).map_err(failed)?;
        Ok(Self {
            tcms: Arc::new(tcms),
            routes: router,
            logins,
            address: OnceLock::new(),
        })
    }

    /// 给员工用的那一头。
    pub fn backend(self: &Arc<Self>) -> LocalTeam {
        LocalTeam(Arc::new(Embedded(self.tcms.clone())))
    }

    /// 审核页的路由：`/review`、`/api/...`、`/collab/...`，自己认登录。
    pub fn review_routes(&self) -> axum::Router {
        self.routes.clone()
    }

    pub fn set_address(&self, address: SocketAddr) {
        let _ = self.address.set(address);
    }

    /// 打开审核页的地址，带一次性登录码（60 秒作废）。只在人要的时候给，不能进日志。
    pub fn review_url(&self) -> Result<String, String> {
        let address = self.address.get().ok_or("内核还没就绪")?;
        Ok(format!("http://{address}{}", self.logins.link()?))
    }

    /// 人的那一头，导入 I.P. 包时用。
    pub fn reviewer(&self) -> Result<Reviewer, StartError> {
        self.tcms
            .reviewer(REVIEWER)
            .map_err(|e| StartError::db(format!("团队上下文打不开：{e}")))
    }

    /// 退出前把攒着的使用次数写进库。
    pub async fn flush(&self) {
        if let Err(e) = self.tcms.flush().await {
            tracing::warn!("团队上下文条目的使用次数没存上：{e}");
        }
    }
}

struct Embedded(Arc<Tcms>);

impl TeamBackend for Embedded {
    fn team_for_role(&self, role: &RoleId) -> Option<String> {
        self.0.team_of(role.as_str())
    }

    fn specs(&self) -> Vec<ToolSpec> {
        tcms_embed::tool_list()
            .into_iter()
            .map(|tool| ToolSpec {
                name: tool.name.into_owned(),
                description: tool.description.unwrap_or_default().into_owned(),
                parameters: Value::Object((*tool.input_schema).clone()),
            })
            .collect()
    }

    fn call<'a>(
        &'a self,
        me: &'a Agent,
        conversation: &'a str,
        tool: &'a str,
        args: Map<String, Value>,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let role = me.role.to_string();
            let agent = self
                .0
                .agent(AgentIdentity {
                    name: signature(me),
                    team: self.0.team_of(&role),
                    role,
                    projects: Vec::new(),
                })
                .map_err(|e| e.to_string())?;
            agent
                .call(Some(conversation), tool, args)
                .await
                .unwrap_or_else(|| Err(format!("团队上下文没有工具 {tool}")))
        })
    }
}

/// 写进提议的名字。员工的名字是人起的，可以有 TCMS 不收的字符（换行、尖括号），去掉；一个不剩时用 id。
fn signature(me: &Agent) -> String {
    let name: String = me
        .name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>'))
        .collect();
    match name.trim() {
        "" => me.id.to_string(),
        name => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ip_models::{ModelRegistry, ScriptedModel, ScriptedTurn};
    use ip_runtime::{
        Runtime, RuntimeConfig,
        memory::{self, Layer},
    };
    use serde_json::json;
    use tcms_embed::{
        AcceptOptions,
        pack::{Incoming, snapshot},
    };

    #[tokio::test]
    async fn local_role_memory_enters_the_review_queue_before_updating_context() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("context");
        let team = Arc::new(Team::open(dir.path().join("tcms.db"), repo.clone()).await.unwrap());
        let reviewer = team.reviewer().unwrap();
        reviewer
            .import(Incoming {
                files: [(
                    "teams.yaml".into(),
                    b"teams:\n  editorial:\n    roles: [editor, reader]\n".to_vec(),
                )]
                .into(),
                source: "memory-test".into(),
                label: "测试用团队".into(),
                ..Incoming::default()
            })
            .await
            .unwrap();
        let before = snapshot(&repo).unwrap();
        let store = ip_store::testing::TestDb::on(ip_store::testing::Backend::Sqlite)
            .open()
            .await;
        let yaml = r#"
roles:
  - { id: editor, description: 编辑, model: { default: fake/m } }
  - { id: reader, description: 阅读, model: { default: fake/m } }
  - { id: outside, description: 无团队, model: { default: fake/m } }
"#;
        let config: crate::Config = serde_saphyr::from_str(yaml).unwrap();
        let candidate = json!({"items":[{
            "kind":"procedure","title":"每页注明版本","body":"发布时在每页写清版本与发布日期。",
            "why":"团队里大家都读同一份记录。"
        }]});
        let model = Arc::new(ScriptedModel::new([ScriptedTurn::Text(candidate.to_string())]));
        let mut models = ModelRegistry::new();
        models.insert("fake", model.clone());
        let runtime = Runtime::new(
            store,
            models,
            RuntimeConfig {
                team_local: Some(team.backend()),
                memory: memory::MemoryConfig {
                    roles: vec!["editor".into(), "outside".into()],
                    ..memory::MemoryConfig::default()
                },
                ..RuntimeConfig::default()
            },
        );
        for role in config.roles {
            let id = role.id.clone();
            runtime.add_role(role);
            memory::put(runtime.store(), Layer::Summary, &id, "每页都注明版本和发布日期。", 1000)
                .await
                .unwrap();
        }

        let report = runtime.memory_share(None, 2000).await.unwrap();
        assert_eq!((report.checked, report.proposed, report.failed), (1, 1, 0));
        let pending = reviewer.open_proposals().await.unwrap();
        let [proposal] = pending.as_slice() else {
            panic!("预期待审核队列只有一条提议");
        };
        assert_eq!(
            (&*proposal.scope, &*proposal.proposer_role, &*proposal.status),
            ("team:editorial", "editor", "open")
        );
        let still = snapshot(&repo).unwrap();
        assert_eq!((still.commit, still.files), (before.commit, before.files));
        assert_eq!(runtime.memory_share(None, 3000).await.unwrap(), Default::default());
        assert_eq!(model.requests().len(), 1);

        reviewer.accept(&proposal.id, AcceptOptions::default()).await.unwrap();
        let done = snapshot(&repo).unwrap();
        assert!(done.files.iter().any(|(path, bytes)| {
            path.starts_with("team-editorial/") && String::from_utf8_lossy(bytes).contains("每页注明版本")
        }));
        assert!(reviewer.open_proposals().await.unwrap().is_empty());
        memory::put(
            runtime.store(),
            Layer::Summary,
            &"editor".into(),
            "仍然每页注明版本。",
            4000,
        )
        .await
        .unwrap();
        let again = runtime.memory_share(None, 5000).await.unwrap();
        assert_eq!((again.checked, again.proposed), (1, 0), "新一版记忆不重复提交同名提议");
        assert!(reviewer.open_proposals().await.unwrap().is_empty());
    }
}

//! 导出再导入，用真的 SQLite 文件和 git 仓库；导出那边的库按 `IP_TEST_BACKEND`（默认 PostgreSQL，和 ToB 一样）。
//! 不调模型：只看写进去的配置、记忆和员工取到的团队上下文。

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;

use ip_core::RoleId;
use ip_pack::{Opened, Pack};
use ip_runtime::memory::{self, Layer};
use ip_store::Store;
use ip_store::testing::{Backend, TestDb};
use serde_json::json;
use tcms_embed::{AgentIdentity, Options, PackRequest, Reviewer, Tcms};

use super::*;
use crate::Config;
use crate::org_admin::{self, Overlay};

const TOB: &str = r#"
utc_offset: "+08:00"
org_prompt: 结论先行；引用数据注明来源和日期。
sandbox: { mode: none }
endpoints:
  openai:
    base_url: https://api.openai.com/v1
    api_key_env: OPENAI_API_KEY_NAME
    prices: { gpt-6-luna: { input: 0.1, output: 0.5 } }
mcp_servers:
  macro:
    command: node
    args: [/srv/macro/server.js, --token-file, /srv/hidden-path]
    env_from: { FRED: FRED_KEY_NAME }
    roles: [macro-researcher]
    tools: [get_fred_series]
  tcms-macro:
    url: http://127.0.0.1:7341/mcp
    bearer_token_env: TCMS_TOKEN_NAME
    roles: [macro-researcher]
team_context:
  roles:
    macro-researcher: { server: tcms-macro, role: macro }
action_approvals:
  roles: { macro-researcher: [shell] }
roles:
  - id: coordinator
    name: 协调员
    description: 拆任务
    coordinator: true
    model: { default: openai/gpt-6-luna }
  - id: macro-researcher
    name: 宏观研究员
    description: 跟踪宏观数据
    model: { default: openai/gpt-6-luna }
    budget_per_day_usd: 2
    approve_completion: true
agents:
  - { id: lead-1, role: coordinator, name: 小协 }
  - { id: macro-1, role: macro-researcher, name: 小宏 }
  - { id: macro-2, role: macro-researcher, name: 小观, lead: macro-1, specialty: 只看 CPI }
router:
  rules:
    - { id: cpi, when: { any: [CPI] }, to: { role: macro-researcher } }
    - { id: gdp, when: { any: [GDP] }, to: { role: macro-researcher, agent: macro-1 } }
  fallback: { role: coordinator }
schedules:
  - { id: weekly, cron: "0 9 * * 1", utc_offset: "+08:00", to: { role: macro-researcher }, text: 写周报 }
"#;

/// 桌面版刚装好的样子：一个默认模型，没有岗位。
const DESKTOP: &str = r#"
sandbox: { mode: none }
endpoints:
  default: { base_url: https://example.com/v1 }
"#;

fn parse(yaml: &str) -> Config {
    let config: Config = serde_saphyr::from_str(yaml).unwrap();
    config.validate().unwrap();
    config
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .status()
        .unwrap();
    assert!(ok.success());
}

/// 评测用的那份造出来的团队上下文，提交成一个仓库。
fn context_repo(dir: &Path) -> PathBuf {
    let repo = dir.join("tob-context");
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals/team-context/context");
    copy(&from, &repo);
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "fixture"]);
    repo
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// 一台装了桌面版的电脑。
struct Desktop {
    config: Config,
    store: Store,
    tcms: Tcms,
    reviewer: Reviewer,
    dir: tempfile::TempDir,
    _db: TestDb,
}

impl Desktop {
    async fn new() -> Self {
        Self::with(DESKTOP).await
    }

    async fn with(yaml: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = TestDb::on(Backend::Sqlite);
        let tcms = Tcms::open(Options {
            db: dir.path().join("tcms.db"),
            repo: dir.path().join("context"),
        })
        .await
        .unwrap();
        let mut config = parse(yaml);
        config.default_model = Some("default/base".into());
        Self {
            config,
            store: db.open().await,
            reviewer: tcms.reviewer("我").unwrap(),
            tcms,
            dir,
            _db: db,
        }
    }

    fn host(&self) -> Host<'_> {
        Host {
            base: &self.config,
            store: &self.store,
            tcms: Some(&self.reviewer),
            servers: &self.config.mcp_servers,
        }
    }

    async fn preview(&self, opened: &Opened) -> Report {
        preview(&self.host(), opened, &Choices::default()).await.unwrap()
    }

    async fn import(&self, opened: &Opened) -> Report {
        self.import_with(opened, Choices::default()).await
    }

    async fn import_with(&self, opened: &Opened, choices: Choices) -> Report {
        import(&self.host(), opened, &choices).await.unwrap()
    }

    /// 重启以后生效的组织。
    async fn effective(&self) -> Config {
        let mut c = org_admin::read(&self.store).await.unwrap().apply(&self.config);
        c.fall_back_to_default_model();
        c.validate().unwrap();
        c
    }

    async fn edit(&self, change: impl FnOnce(&mut Overlay)) {
        let mut overlay = org_admin::read(&self.store).await.unwrap();
        change(&mut overlay);
        self.store
            .put_setting(org_admin::KEY, serde_json::to_value(overlay).unwrap())
            .await
            .unwrap();
    }

    async fn everything(&self) -> Vec<Option<serde_json::Value>> {
        let mut out = Vec::new();
        for key in [
            "org.console",
            "router.spec",
            "pack.sources",
            "context.notes.macro-researcher",
        ] {
            out.push(self.store.setting(key).await.unwrap());
        }
        out.push(Some(json!(self.context_files())));
        out
    }

    fn context_files(&self) -> std::collections::BTreeMap<String, Vec<u8>> {
        tcms_embed::pack::snapshot(&self.dir.path().join("context"))
            .unwrap()
            .files
    }
}

fn reopen(pack: &Pack) -> Opened {
    let bytes = pack.write(Cursor::new(Vec::new())).unwrap().into_inner();
    ip_pack::read(Cursor::new(bytes)).unwrap()
}

/// 从一台 ToB 主机导出。
async fn exported(dir: &Path) -> (Store, Exported) {
    let store = TestDb::new().open().await;
    let role = RoleId::from("macro-researcher");
    memory::put(&store, Layer::Notes, &role, "先看口径", 5).await.unwrap();
    memory::put(&store, Layer::Summary, &role, "用户要两位小数", 6)
        .await
        .unwrap();
    let repo = context_repo(dir);
    let out = export(
        &parse(TOB),
        &store,
        ExportOptions {
            name: "研究组".into(),
            context: Some(&repo),
            tool_notes: [(
                "macro".to_string(),
                ToolNote {
                    purpose: "取宏观数据".into(),
                    homepage: Some("https://example.com/docs".into()),
                },
            )]
            .into(),
            ..ExportOptions::default()
        },
    )
    .await
    .unwrap();
    (store, out)
}

fn state(report: &Report, key: &str) -> State {
    report
        .items
        .iter()
        .find(|i| i.key == key)
        .unwrap_or_else(|| panic!("没有 {key}：{:?}", report.items))
        .state
}

#[tokio::test]
async fn export_carries_only_what_the_spec_lists() {
    let dir = tempfile::tempdir().unwrap();
    let (store, Exported { pack, findings, notes }) = exported(dir.path()).await;
    assert_eq!(findings, []);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(pack.org.roles.len(), 2);
    assert_eq!(pack.org.agents.len(), 3);
    assert_eq!(pack.memory["macro-researcher"].notes.as_ref().unwrap().text, "先看口径");
    // TCMS 自己的服务器不算外部工具。
    assert_eq!(pack.org.tool_needs.len(), 1);
    assert_eq!(pack.org.tool_needs[0].tools, ["get_fred_series"]);
    // 团队上下文里的岗位名换成 I.P. 的岗位 id。
    assert!(
        pack.context.contains_key("role-macro-researcher/口径.md"),
        "{:?}",
        pack.context.keys()
    );
    assert!(String::from_utf8_lossy(&pack.context["teams.yaml"]).contains("macro-researcher"));

    // 命令、地址、环境变量名、审批规则都不在包里的任何一个文件里。
    let opened = reopen(&pack);
    assert_eq!(opened.ignored, []);
    let mut all = serde_json::to_string(&(&opened.pack.org, &opened.pack.manifest, &opened.pack.memory)).unwrap();
    all.push_str(&serde_json::to_string(&opened.pack.router).unwrap());
    for word in [
        "node",
        "server.js",
        "hidden-path",
        "FRED_KEY_NAME",
        "TCMS_TOKEN_NAME",
        "OPENAI_API_KEY_NAME",
        "7341",
        "api.openai.com",
        "action_approvals",
    ] {
        assert!(!all.contains(word), "{word} 不该在包里：{all}");
    }

    // 来源 id 每次都一样。
    let again = export(&parse(TOB), &store, ExportOptions::default()).await.unwrap();
    assert_eq!(again.pack.manifest.source, pack.manifest.source);
    assert!(again.notes.iter().any(|n| n.contains("没带团队上下文")));
}

#[tokio::test]
async fn export_finds_and_masks_secrets() {
    let store = TestDb::new().open().await;
    // 拼出来，免得仓库的密钥扫描把测试当真。
    let key = format!("sk-{}", "a1b2c3d4e5f6g7h8i9j0");
    let mut config = parse(TOB);
    config.roles[1].description = format!("取数用 {key}");
    memory::put(
        &store,
        Layer::Notes,
        &"macro-researcher".into(),
        &format!("备用 {key}"),
        1,
    )
    .await
    .unwrap();
    let out = export(&config, &store, ExportOptions::default()).await.unwrap();
    let places: Vec<&str> = out.findings.iter().map(|f| f.place.as_str()).collect();
    assert_eq!(
        places,
        [
            "org.json 的 roles `macro-researcher` 的 description",
            "岗位 macro-researcher 的记忆 的 notes 的 text"
        ]
    );
    let bytes = out.pack.write(Cursor::new(Vec::new())).unwrap().into_inner();
    let opened = ip_pack::read(Cursor::new(bytes)).unwrap();
    assert!(!serde_json::to_string(&opened.pack.org).unwrap().contains(&key));
}

#[tokio::test]
async fn write_file_replaces_and_leaves_no_partial() {
    let dir = tempfile::tempdir().unwrap();
    let (_store, out) = exported(dir.path()).await;
    let target = dir.path().join("研究组.ipctx");
    std::fs::write(&target, "旧的").unwrap();
    write_file(&out.pack, &target).unwrap();
    let opened = ip_pack::read(std::fs::File::open(&target).unwrap()).unwrap();
    assert_eq!(opened.pack.org, out.pack.org);
    // 写不出来时旧文件还在，临时文件清掉。
    let mut bad = out.pack.clone();
    bad.context.insert("../x".into(), vec![]);
    assert!(write_file(&bad, &target).is_err());
    assert!(ip_pack::read(std::fs::File::open(&target).unwrap()).is_ok());
    let left = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(left, 2, "只有上下文仓库和导出的文件");
}

#[tokio::test]
async fn import_into_an_empty_desktop() {
    let dir = tempfile::tempdir().unwrap();
    let (_store, out) = exported(dir.path()).await;
    let opened = reopen(&out.pack);
    let desktop = Desktop::new().await;

    // 预览什么都不写。
    let before = desktop.everything().await;
    let seen = desktop.preview(&opened).await;
    assert_eq!(desktop.everything().await, before);
    assert!(seen.items.iter().all(|i| i.state == State::New), "{:?}", seen.items);
    assert_eq!(seen.roles[1].uses, "default/base");
    assert_eq!(seen.roles[1].agents, 2);
    assert_eq!(seen.missing_tools[0].id, "macro");
    let context = seen.context.as_ref().unwrap();
    assert!(!context.added.is_empty());

    let done = desktop.import(&opened).await;
    assert_eq!(done.items, seen.items);
    let now = desktop.effective().await;
    assert_eq!(now.org_prompt, "结论先行；引用数据注明来源和日期。");
    assert_eq!(now.utc_offset.as_deref(), Some("+08:00"));
    assert_eq!(now.roles.len(), 2);
    assert_eq!(now.agents.len(), 3);
    assert_eq!(now.agents[2].lead.as_deref(), Some("macro-1"));
    // 换上的模型没有价格：预算不生效，并说明。
    assert_eq!(done.missing_prices.len(), 1);
    assert_eq!(done.missing_prices[0].model, "default/base");
    assert_eq!(now.roles[1].budget_per_day_usd, None);
    // 存下的还是包里写的模型和预算：以后配上这个端点、有了价格就用得上。
    let stored = org_admin::read(&desktop.store).await.unwrap();
    assert_eq!(stored.roles[1].model.default, "openai/gpt-6-luna");
    assert_eq!(stored.roles[1].budget_per_day_usd, Some(2.0));
    // 定时任务停着。
    assert_eq!(now.schedules.len(), 1);
    assert!(!now.schedules[0].enabled);
    // 没带进任何会执行程序或放宽权限的设置。
    assert!(now.mcp_servers.is_empty() && now.engines.is_empty() && now.action_approvals.roles.is_empty());
    let router: ip_router::RouterSpec =
        serde_json::from_value(desktop.store.setting("router.spec").await.unwrap().unwrap()).unwrap();
    assert_eq!(router.rules.len(), 2);
    let notes = memory::get(&desktop.store, Layer::Notes, &"macro-researcher".into())
        .await
        .unwrap();
    assert_eq!(notes.unwrap().text, "先看口径");

    // 员工取到的团队上下文里有评测题要的内容：全组的、团队的、岗位专属的。
    let role = "macro-researcher";
    let agent = desktop
        .tcms
        .agent(AgentIdentity {
            name: "小宏".into(),
            role: role.into(),
            team: desktop.tcms.team_of(role),
            projects: vec![],
        })
        .unwrap();
    for (task, words) in [
        ("SOFR 利差怎么算", vec!["EFFR"]),
        ("给北岸资管写美债简报要看哪几个期限", vec!["赵牧", "2 年"]),
        ("北极星项目谁负责", vec!["林雯", "2026-12-12"]),
        ("CPI 点评写完给谁审", vec!["周岚"]),
    ] {
        let got = agent
            .get(
                None,
                PackRequest {
                    task: task.into(),
                    budget_tokens: Some(4000),
                    ..PackRequest::default()
                },
            )
            .await
            .unwrap()
            .to_string();
        for word in words {
            assert!(got.contains(word), "问“{task}”时没有 {word}：{got}");
        }
    }

    // 从桌面版再导出：和原来的包一样，只有来源不同。
    let back = export(
        &desktop.config,
        &desktop.store,
        ExportOptions {
            context: Some(&desktop.dir.path().join("context")),
            ..ExportOptions::default()
        },
    )
    .await
    .unwrap();
    // 没接上的外部工具也还声明着。
    assert_eq!(back.pack.org, opened.pack.org);
    assert_eq!(back.pack.router, opened.pack.router);
    assert_eq!(
        back.pack.context.keys().collect::<Vec<_>>(),
        opened.pack.context.keys().collect::<Vec<_>>()
    );
    assert_ne!(back.pack.manifest.source, opened.pack.manifest.source);

    // 同一个包再导一次：什么都不变。
    let before = desktop.everything().await;
    let again = desktop.import(&opened).await;
    assert!(again.items.iter().all(|i| i.state == State::Same), "{:?}", again.items);
    assert!(again.previous_ms.is_some());
    let context = again.context.unwrap();
    assert!(context.added.is_empty() && context.updated.is_empty() && context.commit.is_none());
    let after = desktop.everything().await;
    assert_eq!((&before[0], &before[1], &before[4]), (&after[0], &after[1], &after[4]));
}

#[tokio::test]
async fn price_given_at_import_keeps_the_budget() {
    let dir = tempfile::tempdir().unwrap();
    let (_store, out) = exported(dir.path()).await;
    let desktop = Desktop::new().await;
    let price = ip_models::Price {
        input: 1.0,
        cached_input: None,
        cache_write: None,
        output: 2.0,
    };
    let done = desktop
        .import_with(
            &reopen(&out.pack),
            Choices {
                prices: [("default/base".to_string(), price)].into(),
                ..Choices::default()
            },
        )
        .await;
    assert_eq!(done.missing_prices, []);
    let now = desktop.effective().await;
    assert_eq!(now.roles[1].budget_per_day_usd, Some(2.0));
    assert_eq!(now.price("default/base"), Some(&price));
}

#[tokio::test]
async fn importing_again_asks_only_about_both_changed() {
    let dir = tempfile::tempdir().unwrap();
    let (_store, out) = exported(dir.path()).await;
    let mut pack = out.pack;
    let desktop = Desktop::new().await;
    desktop.import(&reopen(&pack)).await;

    // 本机：改了协调员的说明，删了 GDP 规则对应的小观，打开了定时任务。
    desktop
        .edit(|o| {
            o.roles[0].description = "本机改的".into();
            o.agents.retain(|a| a.id != "macro-2");
            o.schedules[0].enabled = true;
        })
        .await;
    // 包没变：都留着本机的，删掉的问一次。
    let seen = desktop.preview(&reopen(&pack)).await;
    assert_eq!(state(&seen, "role/coordinator"), State::Kept);
    assert_eq!(state(&seen, "agent/macro-2"), State::Removed);
    assert_eq!(state(&seen, "schedule/weekly"), State::Same, "开关不算改过");

    // 包也变了：没碰过的直接更新，都改过的问，默认留本机的。
    pack.org.roles[0].description = "包里改的".into();
    pack.org.roles[1].description = "包里改的".into();
    pack.org.schedules[0].text = "写新周报".into();
    pack.router.as_mut().unwrap().rules.remove(0);
    pack.org.agents.retain(|a| a.id != "lead-1");
    let opened = reopen(&pack);
    let done = desktop.import(&opened).await;
    assert_eq!(state(&done, "role/coordinator"), State::Conflict);
    assert_eq!(state(&done, "role/macro-researcher"), State::Update);
    assert_eq!(state(&done, "schedule/weekly"), State::Update);
    assert_eq!(state(&done, "agent/lead-1"), State::Gone);
    let now = desktop.effective().await;
    assert_eq!(
        now.roles
            .iter()
            .find(|r| r.id.as_str() == "coordinator")
            .unwrap()
            .description,
        "本机改的"
    );
    let macro_role = now.roles.iter().find(|r| r.id.as_str() == "macro-researcher").unwrap();
    assert_eq!(macro_role.description, "包里改的");
    assert!(!now.schedules[0].enabled, "内容换了的定时任务重新停着");
    assert!(now.agents.iter().any(|a| a.id == "lead-1"), "包里没有了的不删");
    assert!(!now.agents.iter().any(|a| a.id == "macro-2"));

    // 选过“留本机的”，同一版不再问。
    let seen = desktop.preview(&opened).await;
    assert_eq!(state(&seen, "role/coordinator"), State::Kept);
    assert_eq!(state(&seen, "agent/macro-2"), State::Kept);

    // 选“用包里的”。
    pack.org.roles[0].description = "包里又改".into();
    let done = desktop
        .import_with(
            &reopen(&pack),
            Choices {
                take: ["role/coordinator".to_string()].into(),
                ..Choices::default()
            },
        )
        .await;
    let item = done.items.iter().find(|i| i.key == "role/coordinator").unwrap();
    assert!(item.state == State::Conflict && item.take);
    let now = desktop.effective().await;
    assert!(now.roles.iter().any(|r| r.description == "包里又改"));
}

#[tokio::test]
async fn keeps_local_things_with_the_same_names() {
    let yaml = r#"
sandbox: { mode: none }
org_prompt: 本机的规矩
endpoints: { default: { base_url: https://example.com/v1 } }
roles:
  - { id: boss, name: 总管, description: 本机协调员, coordinator: true, model: { default: default/base } }
  - { id: macro-researcher, name: 我的宏观, description: 本机的, approve_completion: true, model: { default: default/base } }
router:
  rules: [{ id: mine, when: { any: [CPI] }, to: { role: boss } }]
"#;
    let dir = tempfile::tempdir().unwrap();
    let (_store, out) = exported(dir.path()).await;
    let mut pack = out.pack;
    pack.org.roles[1].approve_completion = false;
    let desktop = Desktop::with(yaml).await;
    let done = desktop.import(&reopen(&pack)).await;
    assert_eq!(state(&done, "org_prompt"), State::Conflict);
    assert_eq!(state(&done, "role/macro-researcher"), State::Conflict);
    let now = desktop.effective().await;
    assert_eq!(now.org_prompt, "本机的规矩");
    // 第二个协调员按普通岗位导入。
    let coordinators: Vec<&str> = now
        .roles
        .iter()
        .filter(|r| r.coordinator)
        .map(|r| r.id.as_str())
        .collect();
    assert_eq!(coordinators, ["boss"]);
    assert!(done.notes.iter().any(|n| n.contains("总管")), "{:?}", done.notes);
    // 本机的规则排在前面。
    let router: ip_router::RouterSpec =
        serde_json::from_value(desktop.store.setting("router.spec").await.unwrap().unwrap()).unwrap();
    let ids: Vec<&str> = router.rules.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["mine", "cpi", "gdp"]);

    // 选用包里的，也不能把“做完要人验收”关掉。
    pack.org.roles[1].description = "又改了".into();
    let choices = Choices {
        take: ["role/macro-researcher".to_string()].into(),
        ..Choices::default()
    };
    desktop.import_with(&reopen(&pack), choices).await;
    let now = desktop.effective().await;
    let role = now.roles.iter().find(|r| r.id.as_str() == "macro-researcher").unwrap();
    assert_eq!(role.description, "又改了");
    assert!(role.approve_completion);
}

/// 有几项不合法时只跳过它们和靠着它们的，别的照样导入。
#[tokio::test]
async fn invalid_entries_are_skipped_with_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    let (_store, out) = exported(dir.path()).await;
    let mut pack = out.pack;
    pack.org.roles[0].max_sub_agents = Some(9_999);
    pack.org.agents[2].charm_style = Some("nope".into());
    pack.org.schedules[0].cron = "每周一".into();
    let router = pack.router.as_mut().unwrap();
    router.rules[0].when.regex = Some("(".into());
    let desktop = Desktop::new().await;
    let done = desktop.import(&reopen(&pack)).await;
    for key in [
        "role/coordinator",
        "agent/lead-1",
        "agent/macro-2",
        "schedule/weekly",
        "rule/cpi",
        "router/fallback",
    ] {
        assert_eq!(state(&done, key), State::Skipped, "{key}");
    }
    assert_eq!(done.skipped.len(), 6, "{:?}", done.skipped);
    let now = desktop.effective().await;
    assert_eq!((now.roles.len(), now.agents.len(), now.schedules.len()), (1, 1, 0));
    // 修好以后再导，跳过的当新的加上。
    pack.org.roles[0].max_sub_agents = None;
    let done = desktop.import(&reopen(&pack)).await;
    assert_eq!(state(&done, "role/coordinator"), State::New);
    assert_eq!(state(&done, "agent/lead-1"), State::New);
}

/// 数据库那一半写不进去：团队上下文也退回，什么都没变。
#[tokio::test]
async fn database_failure_rolls_everything_back() {
    let dir = tempfile::tempdir().unwrap();
    let (_store, out) = exported(dir.path()).await;
    let opened = reopen(&out.pack);
    let desktop = Desktop::new().await;
    let before = desktop.everything().await;
    let db = rusqlite::Connection::open(desktop._db.sqlite_path()).unwrap();
    db.execute_batch(
        "CREATE TRIGGER refuse BEFORE INSERT ON settings WHEN NEW.key = 'router.spec'
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .unwrap();
    let failed = import(&desktop.host(), &opened, &Choices::default()).await;
    assert!(failed.unwrap_err().contains("什么都没改"));
    assert_eq!(desktop.everything().await, before);
    assert_eq!(desktop.tcms.team_of("macro-researcher"), None);

    // 排除故障以后能正常导入。
    db.execute_batch("DROP TRIGGER refuse").unwrap();
    let done = desktop.import(&opened).await;
    assert!(done.items.iter().all(|i| i.state == State::New));
    assert!(!done.context.unwrap().added.is_empty());
}

/// 团队上下文写完、数据库还没写时程序被杀：下次启动退回。
#[tokio::test]
async fn recovers_from_a_crash_in_the_middle() {
    let dir = tempfile::tempdir().unwrap();
    let (_store, out) = exported(dir.path()).await;
    let opened = reopen(&out.pack);
    let desktop = Desktop::new().await;
    assert_eq!(recover(&desktop.store, Some(&desktop.reviewer)).await, Ok(false));
    let head = desktop.reviewer.head().unwrap();
    desktop
        .store
        .put_setting("pack.pending", json!({ "previous": head }))
        .await
        .unwrap();
    // 只记了记号、还没写就断了：清掉记号就行。
    assert_eq!(recover(&desktop.store, Some(&desktop.reviewer)).await, Ok(false));

    desktop
        .store
        .put_setting("pack.pending", json!({ "previous": head }))
        .await
        .unwrap();
    let incoming = tcms_embed::pack::Incoming {
        files: opened.pack.context.clone(),
        source: opened.pack.manifest.source.clone(),
        label: "研究组".into(),
        ..Default::default()
    };
    desktop.reviewer.import(incoming).await.unwrap();
    assert!(!desktop.context_files().is_empty());
    assert_eq!(recover(&desktop.store, Some(&desktop.reviewer)).await, Ok(true));
    assert!(desktop.context_files().is_empty());
    assert_eq!(recover(&desktop.store, Some(&desktop.reviewer)).await, Ok(false));
    // 之后照常导入。
    let done = desktop.import(&opened).await;
    assert!(!done.context.unwrap().added.is_empty());
}

/// 和主机一样走 HTTP 的导出接口，不启动任何岗位工具或外部服务。
async fn export_server(
    dir: &Path,
    token: Option<&str>,
    repo: Option<PathBuf>,
) -> (crate::App, String, tokio::task::JoinHandle<()>) {
    let mut config = parse(TOB);
    config.data_dir = dir.join("data");
    let store = TestDb::new().open().await;
    memory::put(&store, Layer::Notes, &"macro-researcher".into(), "仅用已确认来源", 10)
        .await
        .unwrap();
    let mut app = crate::App::new(
        ip_runtime::Runtime::new(store, ip_models::ModelRegistry::new(), Default::default()),
        config.org(),
        token.map(String::from),
    );
    app.org_admin = Some(std::sync::Arc::new(org_admin::OrgAdmin {
        factory: org_admin::AgentFactory {
            data_dir: config.data_dir.clone(),
            sandbox: ip_tools::Sandbox::None,
            unisolated_shell: false,
            mcp: None,
            data: None,
            engines: Default::default(),
        },
        base: config,
        overlay: Default::default(),
    }));
    if let Some(repo) = repo {
        app = app.with_export_context(repo);
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/pack/export", listener.local_addr().unwrap());
    let router = crate::router(Some(app.clone()));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (app, url, server)
}

#[tokio::test]
async fn server_export_roundtrips_only_the_reviewed_commit() {
    let dir = tempfile::tempdir().unwrap();
    let repo = context_repo(dir.path());
    std::fs::create_dir_all(repo.join("assets")).unwrap();
    let asset = repo.join("assets/current.txt");
    std::fs::write(&asset, "discarded-version").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "old-only-message"]);

    let (app, url, server) = export_server(dir.path(), Some("admin"), Some(repo.clone())).await;
    let http = reqwest::Client::new();
    let get = || http.get(&url).bearer_auth("admin");
    let post = |body: serde_json::Value| http.post(&url).bearer_auth("admin").json(&body);
    let first: serde_json::Value = get().send().await.unwrap().json().await.unwrap();
    assert!(first["context"].as_u64().unwrap() > 0);
    assert_eq!(first["context_missing"], false);
    assert!(first["context_snapshot"].is_string());

    std::fs::write(&asset, "present-version").unwrap();
    git(&repo, &["commit", "-qam", "latest"]);
    std::fs::write(&asset, "uncommitted-edit").unwrap();
    assert_eq!(
        post(json!({"name":"stale","context_snapshot":first["context_snapshot"]}))
            .send()
            .await
            .unwrap()
            .status(),
        409
    );
    let seen: serde_json::Value = get().send().await.unwrap().json().await.unwrap();
    let body = json!({"name":"team","context_snapshot":seen["context_snapshot"]});
    let response = post(body).send().await.unwrap();
    assert_eq!(response.status(), 200);
    let bytes = response.bytes().await.unwrap();
    let opened = ip_pack::read(Cursor::new(&bytes)).unwrap();
    let p = &opened.pack;
    assert_eq!(p.manifest.context_commit.as_deref(), seen["context_snapshot"].as_str());
    assert_eq!(p.context["assets/current.txt"], b"present-version");
    assert!(p.context.contains_key("role-macro-researcher/口径.md"));
    assert_eq!(
        p.memory["macro-researcher"].notes.as_ref().unwrap().text,
        "仅用已确认来源"
    );
    assert_eq!(p.org.schedules.len(), 1);
    assert_eq!(p.router.as_ref().unwrap().rules.len(), 2);
    assert!(opened.ignored.is_empty());
    // 检查原始 zip 的每个成员，防止读包时被忽略的文件掩盖历史泄漏。
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap();
        assert!(!name.contains(".git") && !name.ends_with(".bundle"));
        let mut data = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut data).unwrap();
        for forbidden in [
            "discarded-version",
            "old-only-message",
            "uncommitted-edit",
            "TCMS_TOKEN_NAME",
            "server.js",
        ] {
            assert!(!String::from_utf8_lossy(&data).contains(forbidden));
        }
    }
    let desktop = Desktop::new().await;
    let done = desktop.import(&opened).await;
    assert!(!done.context.unwrap().added.is_empty());
    assert_eq!(desktop.effective().await.roles.len(), 2);
    assert_eq!(std::fs::read_to_string(asset).unwrap(), "uncommitted-edit");

    // 不带预览版本的旧客户端只拿组织；拒绝客户端指定路径和通过导出入口启用导入。
    let old = post(json!({"name":"legacy"}))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert!(ip_pack::read(Cursor::new(old)).unwrap().pack.context.is_empty());
    assert_eq!(
        post(json!({"name":"bad","context":"other"}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    assert_eq!(
        http.post(url.replace("/export", "/import"))
            .bearer_auth("admin")
            .send()
            .await
            .unwrap()
            .status(),
        404
    );

    std::fs::write(
        repo.join("role-macro/口径.md"),
        format!("sk-{}", "a1b2c3d4e5f6g7h8i9j0"),
    )
    .unwrap();
    git(&repo, &["commit", "-qam", "sensitive"]);
    let preview: serde_json::Value = get().send().await.unwrap().json().await.unwrap();
    assert!(!preview["findings"].as_array().unwrap().is_empty());
    let mut request = json!({"name":"redact","context_snapshot":preview["context_snapshot"]});
    assert_eq!(post(request.clone()).send().await.unwrap().status(), 422);
    request["redact"] = json!(true);
    let data = post(request).send().await.unwrap().bytes().await.unwrap();
    let masked = ip_pack::read(Cursor::new(data)).unwrap();
    assert!(
        !String::from_utf8_lossy(&masked.pack.context["role-macro-researcher/口径.md"])
            .contains("a1b2c3d4e5f6g7h8i9j0")
    );
    app.shutdown().await;
    server.abort();
}

#[tokio::test]
async fn server_context_requires_authenticated_admin_and_fixed_readable_source() {
    use crate::devices::Scope;
    let dir = tempfile::tempdir().unwrap();
    let repo = context_repo(dir.path());
    let http = reqwest::Client::new();
    let (app, url, server) = export_server(dir.path(), None, Some(repo)).await;
    let view: serde_json::Value = http.get(&url).send().await.unwrap().json().await.unwrap();
    assert_eq!(view["context_missing"], true);
    assert_eq!(view["context"], 0);
    assert_eq!(
        http.post(&url)
            .json(&json!({"name":"x","context_snapshot":"empty"}))
            .send()
            .await
            .unwrap()
            .status(),
        409
    );
    let now = ip_core::now_ms();
    let pair = app.devices.create_pairing("picker", None, now).await.unwrap();
    let device = app.devices.claim(&pair.code, now).await.unwrap();
    let get = || http.get(&url).bearer_auth(&device.token);
    app.devices.set_scope(&device.device.id, Scope::Daily).await.unwrap();
    assert_eq!(get().send().await.unwrap().status(), 403);
    app.devices.set_scope(&device.device.id, Scope::Admin).await.unwrap();
    assert_eq!(
        get()
            .header("Origin", "https://example.org")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    let view: serde_json::Value = get().send().await.unwrap().json().await.unwrap();
    assert!(view["context_snapshot"].is_string());
    app.shutdown().await;
    server.abort();

    let (app, url, server) = export_server(dir.path(), Some("admin"), None).await;
    let view: serde_json::Value = http
        .get(&url)
        .bearer_auth("admin")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(view["context_missing"], true);
    assert_eq!(view["context"], 0);
    app.shutdown().await;
    server.abort();

    let (app, url, server) = export_server(dir.path(), Some("admin"), Some(dir.path().join("private-missing"))).await;
    assert_eq!(http.get(&url).send().await.unwrap().status(), 401);
    let response = http.get(&url).bearer_auth("admin").send().await.unwrap();
    assert_eq!(response.status(), 409);
    assert!(!response.text().await.unwrap().contains("private-missing"));
    app.shutdown().await;
    server.abort();
}

/// 起一个真的 HTTP 服务，走 App 那条路：预览、确认、重启以后生效。
#[tokio::test]
async fn app_flow_over_http() {
    use crate::devices::Scope;

    let dir = tempfile::tempdir().unwrap();
    let (_store, out) = exported(dir.path()).await;
    let bytes = out.pack.write(Cursor::new(Vec::new())).unwrap().into_inner();
    let place = tempfile::tempdir().unwrap();
    std::fs::write(
        place.path().join("ip.yaml"),
        "roles: [{ id: old, description: 原来的, model: { default: glm/glm-5.4 } }]\n",
    )
    .unwrap();
    // 真的桌面版内核，只是不起后台任务；模型地址连不上，这里不调模型。
    let start = async || {
        let home = crate::desktop::Home::open(place.path()).unwrap();
        let model =
            r#"{"endpoint":"glm","base_url":"http://127.0.0.1:9/v4","api":"chat_completions","model":"glm-5.4"}"#;
        let given = crate::desktop::Given {
            model: Some(model.into()),
            ..Default::default()
        };
        let kernel = crate::desktop::start(&home, &given).await.unwrap();
        let base = format!("http://127.0.0.1:{}", kernel.ready.port);
        let app = kernel.app;
        let router = crate::router(Some(app.clone()));
        let server = tokio::spawn(async move { axum::serve(kernel.listener, router).await.unwrap() });
        (home, app, base, kernel.ready.token, server)
    };
    let (home, app, base, token, server) = start().await;
    let http = reqwest::Client::new();
    let anyone = |path: &str| http.post(format!("{base}{path}"));
    let post = |path: &str| anyone(path).bearer_auth(&token);

    // 没有令牌的、“日常”权限的设备、别的网页都不行。
    let now = ip_core::now_ms();
    let pairing = app.devices.create_pairing("手机", None, now).await.unwrap();
    let claimed = app.devices.claim(&pairing.code, now).await.unwrap();
    app.devices.set_scope(&claimed.device.id, Scope::Daily).await.unwrap();
    for path in ["/pack/preview", "/pack/import", "/pack/export"] {
        let req = anyone(path).json(&json!({"id": "x", "name": "x"}));
        assert_eq!(req.send().await.unwrap().status(), 401, "{path}");
        let req = anyone(path)
            .bearer_auth(&claimed.token)
            .json(&json!({"id": "x", "name": "x"}));
        assert_eq!(req.send().await.unwrap().status(), 403, "{path}");
        let req = post(path)
            .header("Origin", "https://evil.example")
            .json(&json!({"id": "x", "name": "x"}));
        assert_eq!(req.send().await.unwrap().status(), 403, "{path}");
    }

    let get = http.get(format!("{base}/pack/export")).bearer_auth(&claimed.token);
    assert_eq!(get.send().await.unwrap().status(), 403);

    // 坏文件。
    let bad = post("/pack/preview").body("不是包").send().await.unwrap();
    assert_eq!(bad.status(), 400);
    let bad: serde_json::Value = bad.json().await.unwrap();
    assert!(bad["error"].as_str().unwrap().contains("不是 I.P. 包"), "{bad}");

    let seen: serde_json::Value = post("/pack/preview")
        .body(bytes)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(seen["report"]["roles"].as_array().unwrap().len(), 2, "{seen}");
    let wrong = post("/pack/import").json(&json!({"id": "别的"})).send().await.unwrap();
    assert_eq!(wrong.status(), 409);
    assert!(!place.path().join("backups").exists());

    let done = post("/pack/import")
        .json(&json!({"id": seen["id"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(done.status(), 200);
    let done: serde_json::Value = done.json().await.unwrap();
    let backup = Path::new(done["backup"].as_str().unwrap());
    assert!(backup.join("ip.db").is_file() && backup.join("context/.git").is_dir());

    // 重启以前：运行中的不变，也不能改组织、改规则、再导一次。
    assert_eq!(app.org().roles.len(), 1);
    let role = ip_core::Role {
        description: "改".into(),
        ..app.org().roles[0].clone()
    };
    assert!(org_admin::update_role(&app, role).await.unwrap_err().contains("重启"));
    let rules = crate::rules::save(&app, ip_router::RouterSpec::default(), None).await;
    assert!(rules.unwrap_err().contains("重启"));
    let again = post("/pack/import")
        .json(&json!({"id": seen["id"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(again.status(), 409);

    // 重启以后生效，岗位用默认模型。
    let restart = async |home, app: crate::App, server: tokio::task::JoinHandle<()>| {
        app.close();
        app.shutdown().await;
        server.abort();
        drop((home, app));
    };
    restart(home, app, server).await;
    let (home, app, base, token, server) = start().await;
    assert!(app.org().roles.iter().all(|r| r.model.default == "glm/glm-5.4"));
    assert_eq!(app.org().roles.len(), 3);
    assert_eq!(app.router().spec().rules.len(), 2);

    // 从桌面版再导出：先看会有什么，团队上下文也在里面。
    let get = http.get(format!("{base}/pack/export")).bearer_auth(&token);
    let what: serde_json::Value = get.send().await.unwrap().json().await.unwrap();
    assert_eq!(what["roles"].as_array().unwrap().len(), 3, "{what}");
    assert_eq!(what["findings"], json!([]));
    assert!(what["context"].as_u64().unwrap() > 0, "{what}");
    let resp = http
        .post(format!("{base}/pack/export"))
        .bearer_auth(&token)
        .json(&json!({"name": "我的"}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let opened = ip_pack::read(Cursor::new(resp.bytes().await.unwrap())).unwrap();
    assert_eq!(opened.pack.org.roles.len(), 3);
    assert!(opened.pack.context.contains_key("role-macro-researcher/口径.md"));
    restart(home, app, server).await;
}

/// 导出 `packs/` 下的一个官方包，和 `packs/build.sh` 用同一套上下文目录和配置。
async fn export_published_pack(name: &str, source: &str) -> Exported {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../packs");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("context");
    copy(&root.join(name).join("context"), &repo);
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "x"]);
    let config = parse(&std::fs::read_to_string(root.join(name).join("ip.yaml")).unwrap());
    let db = TestDb::on(Backend::Sqlite);
    let options = ExportOptions {
        name: name.into(),
        context: Some(&repo),
        source: Some(source.into()),
        ..ExportOptions::default()
    };
    export(&config, &db.open().await, options).await.unwrap()
}

/// 单独发布的那几个包（`packs/`）都能打、能导入；几个包按任意顺序都导入时，一样的岗位和规则不问人用哪边的，
/// 且所有岗位都归入同一个 `default` 团队，老工作区重新导入时也能无冲突补齐团队归属。
#[tokio::test]
async fn published_packs_import_side_by_side() {
    let specs: [(&str, usize, &[&str]); 10] = [
        ("office", 3, &["coordinator", "doc-writer", "data-organizer"]),
        (
            "macro",
            6,
            &["coordinator", "macro-researcher", "doc-writer", "data-organizer"],
        ),
        ("math", 5, &["coordinator", "math-teacher"]),
        ("seo", 5, &["coordinator", "seo-specialist"]),
        ("legal", 5, &["coordinator", "legal-assistant"]),
        ("counsel", 5, &["coordinator", "corporate-counsel"]),
        ("post-training", 5, &["coordinator", "post-training-engineer"]),
        ("ai-infra", 5, &["coordinator", "ai-infra"]),
        ("finance", 5, &["coordinator", "finance"]),
        ("ops", 5, &["coordinator", "ops-tester"]),
    ];
    let forward: Vec<usize> = (0..specs.len()).collect();
    let reverse: Vec<usize> = (0..specs.len()).rev().collect();
    for order in [forward, reverse] {
        let desktop = Desktop::new().await;
        let mut expected_roles = std::collections::BTreeSet::new();
        for &idx in &order {
            let (name, entries, pack_roles) = specs[idx];
            let source = uuid::Uuid::from_u128((idx + 1) as u128).to_string();
            let out = export_published_pack(name, &source).await;
            assert_eq!(out.findings, []);
            assert_eq!(super::count_entries(&out.pack.context), entries, "{name}");
            assert!(out.pack.context.contains_key("teams.yaml"), "{name} 缺少 teams.yaml");

            let report = desktop.import(&reopen(&out.pack)).await;
            let odd = |i: &&super::Item| !matches!(i.state, State::New | State::Same);
            assert_eq!(
                report.items.iter().filter(odd).collect::<Vec<_>>(),
                [] as [&super::Item; 0],
                "{name}"
            );
            assert_eq!(report.skipped, [], "{name}");
            let context = report.context.unwrap();
            assert!(
                context.conflicts.is_empty() && context.skipped.is_empty(),
                "{name}：{context:?}"
            );
            let now = desktop.effective().await;
            for role in pack_roles {
                expected_roles.insert(*role);
                assert_eq!(
                    desktop.tcms.team_of(role).as_deref(),
                    Some("default"),
                    "{name} 导入后岗位 {role} 应归属 default 团队"
                );
            }
            assert_eq!(now.roles.len(), expected_roles.len(), "{name}");
            assert!(now.schedules.iter().all(|s| !s.enabled));
        }
        assert_eq!(expected_roles.len(), 12);
        // 核对官方包集合覆盖 rust/ip.example.yaml 中的全部岗位。
        let example_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ip.example.yaml");
        let example = parse(&std::fs::read_to_string(example_path).unwrap());
        let example_roles: std::collections::BTreeSet<&str> = example.roles.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(expected_roles, example_roles, "官方 I.P. 包应覆盖示例配置全部岗位");

        let teams_yaml = String::from_utf8_lossy(&desktop.context_files()["teams.yaml"]).into_owned();
        let parsed: serde_json::Value = serde_saphyr::from_str(&teams_yaml).unwrap();
        let teams = parsed["teams"].as_object().unwrap();
        assert_eq!(teams.len(), 1, "只应合并到同一个 default 团队：{teams_yaml}");

        // 重复导入同一个包不应再产生上下文提交。
        let first_name = specs[order[0]].0;
        let first_source = uuid::Uuid::from_u128((order[0] + 1) as u128).to_string();
        let again = desktop
            .import(&reopen(&export_published_pack(first_name, &first_source).await.pack))
            .await;
        let again_ctx = again.context.unwrap();
        assert!(!again_ctx.teams && again_ctx.commit.is_none());
    }

    // 之前导入过不含 teams.yaml 的旧版官方包，重新导入新版后无冲突补齐团队归属。
    let source = uuid::Uuid::from_u128(99).to_string();
    let updated = export_published_pack("office", &source).await;
    let mut legacy = updated.pack.clone();
    legacy.context.remove("teams.yaml");
    let desktop = Desktop::new().await;
    desktop.import(&reopen(&legacy)).await;
    assert_eq!(desktop.tcms.team_of("doc-writer"), None);
    let upgrade = desktop.import(&reopen(&updated.pack)).await;
    let ctx = upgrade.context.unwrap();
    assert!(ctx.teams && ctx.conflicts.is_empty() && ctx.skipped.is_empty());
    for role in ["coordinator", "doc-writer", "data-organizer"] {
        assert_eq!(desktop.tcms.team_of(role).as_deref(), Some("default"));
    }
}

/// 官方包导入空工作区后，默认记忆配置即可触发团队记忆自动提议，并验证人工批准写入团队与拒绝不写入的完整流程。
#[tokio::test]
async fn published_pack_memory_share_approves_and_rejects() {
    use ip_models::{ModelRegistry, ScriptedModel, ScriptedTurn};
    use ip_runtime::{Runtime, RuntimeConfig};
    use tcms_embed::{AcceptOptions, pack::snapshot};

    let out = export_published_pack("office", "7a0f8f0e-6b1f-4a53-9c0d-2f6f3c1c5a01").await;
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("context");
    let team = std::sync::Arc::new(
        crate::desktop::Team::open(dir.path().join("tcms.db"), repo.clone())
            .await
            .unwrap(),
    );
    let reviewer = team.reviewer().unwrap();
    let db = TestDb::on(Backend::Sqlite);
    let store = db.open().await;
    let mut base = parse(DESKTOP);
    base.default_model = Some("default/base".into());
    let host = Host {
        base: &base,
        store: &store,
        tcms: Some(&reviewer),
        servers: &base.mcp_servers,
    };
    import(&host, &reopen(&out.pack), &Choices::default()).await.unwrap();

    let mut effective = org_admin::read(&store).await.unwrap().apply(&base);
    effective.fall_back_to_default_model();
    effective.validate().unwrap();
    let before = snapshot(&repo).unwrap();

    let first_pick = json!({"items": [
        {
            "kind": "procedure",
            "title": "对外报告统一写明材料来源",
            "body": "交付文档末尾逐一列出用到的原始文件名和日期。",
            "why": "团队里文档与协调岗位都遵循同一套来源规范。"
        },
        {
            "kind": "memory",
            "title": "周二早会前先发草稿",
            "body": "单次会议的临时时间安排。",
            "why": "验证人工拒绝分支。"
        }
    ]});
    let repeat_rejected = json!({"items": [
        {
            "kind": "memory",
            "title": "周二早会前先发草稿",
            "body": "再次尝试提同一条已被拒绝的标题。",
            "why": "验证已提过标题不重复提交。"
        }
    ]});
    let model = std::sync::Arc::new(ScriptedModel::new([
        ScriptedTurn::Text(first_pick.to_string()),
        ScriptedTurn::Text(repeat_rejected.to_string()),
    ]));
    let mut models = ModelRegistry::new();
    models.insert("default", model.clone());
    let runtime = Runtime::new(
        store,
        models,
        RuntimeConfig {
            team_local: Some(team.backend()),
            memory: effective.memory.clone(),
            ..RuntimeConfig::default()
        },
    );
    for role in effective.roles {
        runtime.add_role(role);
    }
    memory::put(
        runtime.store(),
        Layer::Summary,
        &"doc-writer".into(),
        "惯例：所有对外报告末尾都写明原始材料文件名和日期；上次周二早会前先发过一次草稿。",
        1_000,
    )
    .await
    .unwrap();

    let report = runtime.memory_share(None, 2_000).await.unwrap();
    assert_eq!((report.checked, report.proposed, report.failed), (1, 2, 0));
    let pending = reviewer.open_proposals().await.unwrap();
    assert_eq!(pending.len(), 2);
    assert!(
        pending
            .iter()
            .all(|p| p.scope == "team:default" && p.proposer_role == "doc-writer")
    );

    // 审核前：仓库快照未变，同队其他岗位读不到未批准提议。
    let still = snapshot(&repo).unwrap();
    assert_eq!((still.commit, still.files), (before.commit, before.files));
    let coordinator_context = async |query: &str| {
        let coord = ip_core::Agent {
            id: "coord-1".into(),
            role: "coordinator".into(),
            name: "小协".into(),
            ..ip_core::Agent::default()
        };
        let mut args = serde_json::Map::new();
        args.insert("query".into(), json!(query));
        team.backend()
            .0
            .call(&coord, "", "context_search", args)
            .await
            .unwrap()
            .to_string()
    };
    assert!(
        !coordinator_context("对外报告统一写明材料来源")
            .await
            .contains("对外报告统一写明材料来源")
    );
    assert!(
        !coordinator_context("周二早会前先发草稿")
            .await
            .contains("周二早会前先发草稿")
    );

    let approve = pending.iter().find(|p| p.title == "对外报告统一写明材料来源").unwrap();
    let reject = pending.iter().find(|p| p.title == "周二早会前先发草稿").unwrap();

    // 人工批准第一条：写入 team-default/，同队岗位立即可搜到。
    reviewer.accept(&approve.id, AcceptOptions::default()).await.unwrap();
    let after_accept = snapshot(&repo).unwrap();
    assert!(after_accept.files.iter().any(|(path, bytes)| {
        path.starts_with("team-default/") && String::from_utf8_lossy(bytes).contains("对外报告统一写明材料来源")
    }));
    assert!(
        coordinator_context("对外报告统一写明材料来源")
            .await
            .contains("对外报告统一写明材料来源")
    );

    // 人工拒绝第二条：状态变 rejected、移出待审核队列、不写入仓库、同队岗位读不到。
    let rejected = reviewer
        .reject(&reject.id, Some("仅单次临时要求，不作为团队规则"))
        .await
        .unwrap();
    assert_eq!(rejected["proposal"]["status"], "rejected");
    assert_eq!(rejected["proposal"]["decision_note"], "仅单次临时要求，不作为团队规则");
    assert!(reviewer.open_proposals().await.unwrap().is_empty());
    let after_reject = snapshot(&repo).unwrap();
    assert_eq!(
        (after_reject.commit, after_reject.files),
        (after_accept.commit, after_accept.files)
    );
    assert!(
        !coordinator_context("周二早会前先发草稿")
            .await
            .contains("周二早会前先发草稿")
    );

    // 同一版摘要不再重调模型；新一版摘要遇到已提过的被拒标题也不重复入队。
    assert_eq!(runtime.memory_share(None, 3_000).await.unwrap(), Default::default());
    assert_eq!(model.requests().len(), 1);
    memory::put(
        runtime.store(),
        Layer::Summary,
        &"doc-writer".into(),
        "新增一条说明：保留对外报告来源规范，仍记录过周二早会前先发草稿。",
        4_000,
    )
    .await
    .unwrap();
    let again = runtime.memory_share(None, 5_000).await.unwrap();
    assert_eq!((again.checked, again.proposed, again.failed), (1, 0, 0));
    assert!(reviewer.open_proposals().await.unwrap().is_empty());
}

/// 双向流转：Partner 导出的 `.ipctx` 可反向导入 ToB 主机，按 `--default-model` 映射缺失端点并同步导入团队上下文。
#[tokio::test]
async fn tob_host_imports_partner_pack_with_endpoint_remapping() {
    let dir = tempfile::tempdir().unwrap();
    let repo = context_repo(dir.path());
    let src_config = parse(
        r#"
endpoints:
  glm: { base_url: "https://glm.example/v4", prices: { glm-5.4: { input: 1, output: 2 } } }
roles:
  - { id: macro-researcher, name: 宏观研究员, description: 跟踪宏观数据, model: { default: glm/glm-5.4 }, budget_per_day_usd: 3 }
agents:
  - { id: macro-1, role: macro-researcher, name: 小宏 }
schedules:
  - { id: daily, description: 早报, cron: "0 9 * * *", to: { role: macro-researcher }, text: 写早报 }
"#,
    );
    let src_db = TestDb::on(Backend::Sqlite);
    let src_store = src_db.open().await;
    ip_runtime::memory::put(
        &src_store,
        ip_runtime::memory::Layer::Notes,
        &"macro-researcher".into(),
        "口径先核对",
        1,
    )
    .await
    .unwrap();
    let exported = export(
        &src_config,
        &src_store,
        ExportOptions {
            name: "partner-pack".into(),
            context: Some(&repo),
            ..ExportOptions::default()
        },
    )
    .await
    .unwrap();
    let pack_file = dir.path().join("partner.ipctx");
    super::write_file(&exported.pack, &pack_file).unwrap();

    // ToB 主机只有 deepseek 端点，没有 glm，也没有 default_model。
    let tob_config = parse(
        r#"
endpoints:
  deepseek: { base_url: "https://deepseek.example/v1", prices: { deepseek-chat: { input: 0.5, output: 1 } } }
"#,
    );
    let mut opened = super::read_file(&pack_file).unwrap();
    assert!(super::remap_missing_endpoints(&mut opened, &tob_config, "missing/m").is_err());
    let notes = super::remap_missing_endpoints(&mut opened, &tob_config, "deepseek/deepseek-chat").unwrap();
    assert_eq!(notes.len(), 1);

    let tob_db = TestDb::on(Backend::Sqlite);
    let tob_store = tob_db.open().await;
    let tob_ctx = super::LocalContext::open(
        dir.path().join("tob-tcms.db"),
        dir.path().join("tob-target-context"),
        "ops",
    )
    .await
    .unwrap();
    let host = Host {
        base: &tob_config,
        store: &tob_store,
        tcms: Some(tob_ctx.reviewer()),
        servers: &tob_config.mcp_servers,
    };
    let previewed = preview(&host, &opened, &Choices::default()).await.unwrap();
    assert_eq!(previewed.roles.len(), 1);
    assert_eq!(previewed.roles[0].uses, "deepseek/deepseek-chat");
    assert!(previewed.missing_prices.is_empty());

    let done = import(&host, &opened, &Choices::default()).await.unwrap();
    assert!(done.skipped.is_empty());
    assert!(!done.context.unwrap().added.is_empty());
    tob_ctx.flush().await;

    let (effective, _) = crate::org_admin::merge_strictly(&tob_config, &tob_store).await.unwrap();
    effective.validate().unwrap();
    assert_eq!(effective.roles.len(), 1);
    assert_eq!(effective.roles[0].model.default, "deepseek/deepseek-chat");
    assert_eq!(effective.roles[0].budget_per_day_usd, Some(3.0));
    assert_eq!(effective.agents.len(), 1);
    assert_eq!(effective.schedules.len(), 1);
    assert!(!effective.schedules[0].enabled);
    let note = ip_runtime::memory::get(&tob_store, ip_runtime::memory::Layer::Notes, &"macro-researcher".into())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(note.text, "口径先核对");
}

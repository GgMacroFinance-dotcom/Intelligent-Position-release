//! Partner 本机的价格和岗位预算。预览只在内存中重算，不试连，不收模型密钥。
use std::collections::{BTreeMap, BTreeSet};

use axum::{Json, extract::State};
use ip_models::Price;
use serde::{Deserialize, Serialize};

use crate::{
    App, Config, org_admin,
    pack::{Failure, bad, internal},
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Candidate {
    endpoint: String,
    model: String,
    base_url: String,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Request {
    candidate: Option<Candidate>,
    additional: Vec<Candidate>,
    // null 表示撤销这条本机价格，恢复文件中的价格（若有）。
    edits: BTreeMap<String, Option<Price>>,
    save: bool,
}

#[derive(Default, Serialize)]
pub(super) struct View {
    selected: Option<String>,
    prices: BTreeMap<String, Option<Price>>,
    editable: BTreeSet<String>,
    budgets: BTreeMap<String, f64>,
    missing: BTreeMap<String, BTreeSet<String>>,
}

pub(super) async fn host_prices(State(app): State<App>) -> Json<View> {
    let mut result = View::default();
    let models = app.runtime().models();
    for slot in models.priced_models() {
        result.prices.insert(slot.to_string(), models.price(slot).copied());
    }
    for role in &app.org().roles {
        if let Some(limit) = role.budget_per_day_usd {
            result.budgets.insert(role.id.to_string(), limit);
        }
    }
    Json(result)
}

fn view(base: &Config, overlay: &org_admin::Overlay) -> View {
    let mut config = overlay.apply(base);
    let mut result = View {
        selected: config.default_model.clone(),
        ..View::default()
    };
    for r in &config.roles {
        if let Some(limit) = r.budget_per_day_usd {
            result.budgets.insert(r.id.to_string(), limit);
        }
    }
    // 和启动时共用模型回退规则。用回退前保存的限额检查所有实际模型，包括升级和员工覆盖。
    config.fall_back_to_default_model();
    for (id, ep) in &config.endpoints {
        for (name, price) in &ep.prices {
            result.prices.insert(format!("{id}/{name}"), Some(*price));
        }
    }
    for slot in config.local_model_slots.iter().chain(&config.default_model) {
        result.prices.entry(slot.clone()).or_default();
    }
    for r in &config.roles {
        let agents = config.agents.iter().filter(|a| a.role == r.id.as_str());
        for slot in std::iter::once(&r.model.default)
            .chain(&r.model.escalate)
            .chain(agents.filter_map(|a| a.model.as_ref()))
        {
            if result.prices.entry(slot.clone()).or_default().is_none() && result.budgets.contains_key(r.id.as_str()) {
                result.missing.entry(slot.clone()).or_default().insert(r.id.to_string());
            }
        }
    }
    for slot in result.prices.keys() {
        if overlay.has_local_price(base, slot) {
            result.editable.insert(slot.clone());
        }
    }
    result
}

pub(super) async fn pricing(State(app): State<App>, Json(request): Json<Request>) -> Result<Json<View>, Failure> {
    let admin = app.org_admin.as_ref().ok_or_else(|| bad("没有本机组织"))?;
    let mut overlay = admin.overlay.lock().await;
    crate::pack::check_restarted(&app).map_err(bad)?;
    let switching = request.candidate.is_some();
    let proposed;
    let base = if let Some(c) = request.candidate {
        // 从原始配置重新选择端点，避免把即将换掉的旧端点也算进去。
        let home = admin
            .base
            .data_dir
            .parent()
            .ok_or_else(|| bad("没有本机目录"))?
            .to_owned();
        let descriptors: Vec<_> = std::iter::once(c).chain(request.additional).collect();
        let descriptor = serde_json::to_string(&descriptors).map_err(internal)?;
        proposed = tokio::task::spawn_blocking(move || super::settings::load(&home, Some(&descriptor)))
            .await
            .map_err(internal)?
            .map_err(bad)?;
        &proposed
    } else {
        &admin.base
    };
    let before = view(base, &overlay);
    if request.edits.is_empty() {
        return Ok(Json(before));
    }
    let mut next = overlay.clone();
    for (slot, price) in request.edits {
        if switching && (!before.missing.contains_key(&slot) || price.is_none()) {
            return Err(bad("切换模型时只能补齐缺少的价格"));
        }
        if !before.prices.contains_key(&slot) {
            return Err(bad("请先选择一个本机模型"));
        }
        match price {
            Some(p) if p.valid() => next.set_price(base, slot, p),
            Some(_) => return Err(bad("模型价格必须是非负有限数")),
            None => {
                next.remove_price(base, &slot);
            }
        }
    }
    let after = view(base, &next);
    if request.save {
        if !after.missing.is_empty() {
            return Err(bad("请先补齐有每日预算的岗位所需的价格"));
        }
        // 运行中的模型表不可热换。与导入共用重启屏障，防止旧的生效配置覆盖刚保存的改动。
        if !app.runtime().busy_agents().is_empty() {
            return Err(bad("请等员工做完或停下再修改价格"));
        }
        let importer = app.pack.as_ref().ok_or_else(|| bad("只能在本机管理价格"))?;
        let value = serde_json::to_value(&next).map_err(internal)?;
        app.runtime()
            .store()
            .put_setting(org_admin::KEY, value)
            .await
            .map_err(internal)?;
        // 如果只补了新服务的价格，当前内核无需重启即可继续使用（例如系统钥匙串拒绝保存新 key）。
        let changed = view(&admin.base, &overlay).prices != view(&admin.base, &next).prices;
        *overlay = next;
        if changed {
            importer.require_restart();
        }
    }
    Ok(Json(after))
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn host_management_reads_configured_rates_and_grants() {
        let (_db, database) = crate::config::test_database();
        let dir = tempfile::tempdir().unwrap();
        let mut config = crate::Config::from_yaml(
            r#"
sandbox: { mode: none }
endpoints:
  local:
    base_url: http://127.0.0.1:9/v1
    prices: { small: { input: 1, output: 2 } }
roles:
  - { id: worker, description: Test, model: { default: local/small }, budget_per_day_usd: 3 }
mcp_servers:
  sample:
    url: http://127.0.0.1:9/private-mcp
    roles: [worker]
    tools: [lookup]
"#,
        )
        .unwrap();
        config.database = database;
        config.data_dir = dir.path().to_owned();
        let app = crate::App::from_config(&config).await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let router = crate::router(Some(app.clone()));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let get = |path: &str| reqwest::get(format!("{base}{path}"));
        let prices: serde_json::Value = get("/model-prices").await.unwrap().json().await.unwrap();
        assert_eq!(prices["prices"]["local/small"]["output"], 2.0);
        assert_eq!(prices["budgets"]["worker"], 3.0);
        let tools: serde_json::Value = get("/tools").await.unwrap().json().await.unwrap();
        assert_eq!(tools["servers"][0]["roles"], serde_json::json!(["worker"]));
        assert_eq!(tools["servers"][0]["tools"], serde_json::json!(["lookup"]));
        assert_eq!(tools["servers"][0]["app"], false);
        assert_eq!(tools["servers"][0]["state"], "retrying");
        assert!(!tools.to_string().contains("private-mcp"));
        app.shutdown().await;
        server.abort();
    }

    #[tokio::test]
    async fn server_mode_has_no_local_pricing_api() {
        let server = crate::ws_tests::start(Some("admin")).await;
        let response = reqwest::Client::new()
            .post(format!("http://{}/pricing", server.addr))
            .bearer_auth("admin")
            .json(&serde_json::json!({}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 404);
        let http = reqwest::Client::new();
        for route in ["/model-prices", "/tools"] {
            let url = format!("http://{}{route}", server.addr);
            assert_eq!(http.get(&url).send().await.unwrap().status(), 401);
            assert_eq!(http.get(&url).bearer_auth("admin").send().await.unwrap().status(), 200);
        }
        let resp = http
            .post(format!("http://{}/tools/test", server.addr))
            .bearer_auth("admin")
            .json(&serde_json::json!({}))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 404);
    }
}

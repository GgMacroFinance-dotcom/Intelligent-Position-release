//! 只读的模型槽列表（`docs/ip/m2-spec.md` D-53，桌面外壳后端适配清单第 14 项）：新建 Bot、在线改岗位的表单
//! 从这里挑 `<端点>/<模型>`，不用手填、拼错了再被校验拒掉。
//!
//! 只列端点名、模型名、配没配价格、能不能看图、同时几个请求，和哪些岗位、小兵在用。端点地址可能带着
//! 内网主机名或写进地址里的凭据，读 API key 的环境变量名也不往外给，key 本身更不会出现在这里。

use std::collections::BTreeMap;

use ip_models::ModelRegistry;

use crate::App;
use crate::protocol::{ModelEndpoint, ModelSlotInfo};

/// 端点名 → 完整模型名 → 说明。
type Slots = BTreeMap<String, BTreeMap<String, ModelSlotInfo>>;

/// 列出现在的模型端点。模型取配了价格的和岗位、小兵现在用着的，按端点归好、按名字排。
pub fn list(app: &App) -> Vec<ModelEndpoint> {
    let models = app.runtime.models();
    let mut slots = Slots::new();
    for model in models.priced_models() {
        slot(&mut slots, models, model);
    }
    if let Some(admin) = &app.org_admin {
        for model in &admin.base.local_model_slots {
            slot(&mut slots, models, model);
        }
    }
    for role in &app.org().roles {
        for model in std::iter::once(&role.model.default).chain(role.model.escalate.as_ref()) {
            if let Some(s) = slot(&mut slots, models, model)
                && !s.roles.contains(&role.id)
            {
                s.roles.push(role.id.clone());
            }
        }
    }
    for agent in app.runtime.agents() {
        if let Some(model) = &agent.model
            && let Some(s) = slot(&mut slots, models, model)
        {
            s.agents.push(agent.id.clone());
        }
    }
    models
        .endpoints()
        .into_iter()
        .map(|(name, client)| {
            let mut list: Vec<ModelSlotInfo> = slots.remove(name).unwrap_or_default().into_values().collect();
            for s in &mut list {
                s.roles.sort();
                s.agents.sort();
            }
            ModelEndpoint {
                name: name.to_string(),
                images: client.accepts_images(),
                max_concurrency: client.max_concurrency().and_then(|n| u32::try_from(n).ok()),
                models: list,
            }
        })
        .collect()
}

/// 这个模型的那一项，没有就加上；端点没登记（或没写 `<端点>/`）时不列。
fn slot<'a>(slots: &'a mut Slots, models: &ModelRegistry, model: &str) -> Option<&'a mut ModelSlotInfo> {
    let (endpoint, _) = model.split_once('/')?;
    models.resolve(model).ok()?;
    Some(
        slots
            .entry(endpoint.to_string())
            .or_default()
            .entry(model.to_string())
            .or_insert_with(|| ModelSlotInfo {
                model: model.to_string(),
                priced: models.price(model).is_some(),
                roles: Vec::new(),
                agents: Vec::new(),
            }),
    )
}

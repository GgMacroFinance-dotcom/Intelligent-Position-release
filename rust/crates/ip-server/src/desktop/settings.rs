//! 桌面版的配置：数据目录里的 `ip.yaml`（可以没有），加上 App 选的模型。
//!
//! 内核自己管的那些（数据库、令牌、隔离、团队上下文）和桌面版没有的（渠道、外部引擎、多节点）写了就报错，
//! 不悄悄忽略：导入的包或者手改的文件不能拿它们关掉每条命令先问人这类规则（`docs/ip/desktop.md` 6.2）。

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use super::{MODEL_ENV, StartError};
use crate::Config;
use crate::config::EndpointConfig;

/// 桌面版的 `ip.yaml` 里不能写的项。
const REFUSED: &[&str] = &[
    "data_dir",
    "database",
    "auth_token_env",
    "allowed_origins",
    "sandbox",
    "team_context",
    "channels",
    "engines",
    "subscriptions",
    "hub",
    "node",
];

/// App 选的模型。字段名和 `ip.yaml` 的端点一样，多两项：端点叫什么、用哪个模型。
#[derive(Deserialize)]
struct ChosenModel {
    endpoint: String,
    model: String,
    #[serde(flatten)]
    config: EndpointConfig,
}

/// 检查桌面版的 `ip.yaml` 文本：不含内核自己管或桌面版没有的项，且格式合法。
pub(super) fn validate_yaml(text: &str) -> Result<Config, String> {
    let keys: Option<BTreeMap<String, serde::de::IgnoredAny>> =
        serde_saphyr::from_str(text).map_err(|e| e.to_string())?;
    let keys = keys.unwrap_or_default();
    if let Some(key) = REFUSED.iter().find(|k| keys.contains_key(**k)) {
        return Err(format!("桌面版不能写 `{key}`，删掉这一项"));
    }
    // 空文件、只有注释时没有任何项。
    let text = if keys.is_empty() { "{}" } else { text };
    Config::parse(text).map_err(|e| e.to_string())
}

/// 读配置，不校验岗位（控制台改过的还没合上，见 [`check`]）。`model` 是 [`MODEL_ENV`] 的内容。
pub(super) fn load(home: &Path, model: Option<&str>) -> Result<Config, StartError> {
    let path = home.join("ip.yaml");
    let bad = |e: String| StartError::config(format!("{}：{e}", path.display()));
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(bad(e.to_string())),
    };
    let mut config = validate_yaml(&text).map_err(bad)?;
    config.resolve_paths(home);
    config.data_dir = home.join("data");
    if let Some(model) = model.filter(|m| !m.trim().is_empty()) {
        choose(&mut config, model)?;
    }
    Ok(config)
}

/// 把 App 选的模型登记成端点和默认模型。
fn choose(config: &mut Config, text: &str) -> Result<(), StartError> {
    let bad = |e: String| StartError::config(format!("App 给的模型（{MODEL_ENV}）不对：{e}"));
    // 旧客户端发单个端点，新客户端把默认端点放在列表第一项。
    let chosen = if text.trim_start().starts_with('[') {
        serde_json::from_str::<Vec<ChosenModel>>(text).map_err(|e| bad(e.to_string()))?
    } else {
        vec![serde_json::from_str::<ChosenModel>(text).map_err(|e| bad(e.to_string()))?]
    };
    let mut seen = std::collections::BTreeSet::new();
    for (index, model) in chosen.into_iter().enumerate() {
        if !seen.insert(model.endpoint.clone()) {
            return Err(bad("同一个端点只能登记一次".into()));
        }
        install_model(config, model, index == 0)?;
    }
    Ok(())
}

fn install_model(config: &mut Config, chosen: ChosenModel, selected: bool) -> Result<(), StartError> {
    if chosen.endpoint.is_empty() || chosen.endpoint.contains('/') || chosen.model.is_empty() {
        return Err(StartError::config("要有 endpoint（不能带 /）和 model"));
    }
    if let Some(var) = &chosen.config.api_key_env
        && !has_env(var)
    {
        return Err(StartError::model_key(format!(
            "没有填 {} 的 API key，在“设置 → 模型”里填上",
            chosen.endpoint
        )));
    }
    let slot = format!("{}/{}", chosen.endpoint, chosen.model);
    if selected {
        config.default_model = Some(slot.clone());
    }
    config.local_model_slots.push(slot);
    let mut endpoint = chosen.config;
    // 同名且地址一致才沿用文件中的价格。
    if let Some(old) = config.endpoints.remove(&chosen.endpoint)
        && old.base_url.trim_end_matches('/') == endpoint.base_url.trim_end_matches('/')
    {
        for (model, price) in old.prices {
            endpoint.prices.entry(model).or_insert(price);
        }
    }
    config.endpoints.insert(chosen.endpoint, endpoint);
    Ok(())
}

/// 合上控制台改过的岗位以后，整份校验一遍，看用到的 key 在不在。
pub(super) fn check(effective: &Config) -> Result<(), StartError> {
    let known = |model: &str| {
        model
            .split_once('/')
            .is_some_and(|(ep, _)| effective.endpoints.contains_key(ep))
    };
    if effective.default_model.is_none() && effective.roles.iter().any(|r| !known(&r.model.default)) {
        return Err(StartError::model_key("还没有选模型，先选一个并填上 API key"));
    }
    effective.validate().map_err(|e| StartError::config(e.to_string()))?;
    if let Some(var) = effective.required_env().into_iter().find(|v| !has_env(v)) {
        return Err(StartError::model_key(format!(
            "模型的 API key 没有填（环境变量 {var}）"
        )));
    }
    Ok(())
}

fn has_env(var: &str) -> bool {
    std::env::var_os(var).is_some_and(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GLM: &str =
        r#"{"endpoint":"glm","base_url":"http://127.0.0.1:9/v4","api":"chat_completions","model":"glm-5.4"}"#;

    fn write(yaml: &str) -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join("ip.yaml"), yaml).unwrap();
        home
    }

    #[test]
    fn configured_endpoints_coexist_and_keep_the_selected_default() {
        let extra = r#"{"endpoint":"lab","base_url":"http://127.0.0.1:9/v1","model":"small"}"#;
        let home = tempfile::tempdir().unwrap();
        let text = format!("[{GLM},{extra}]");
        let config = load(home.path(), Some(&text)).unwrap();
        assert_eq!(config.default_model.as_deref(), Some("glm/glm-5.4"));
        assert_eq!(config.local_model_slots, ["glm/glm-5.4", "lab/small"]);
        assert_eq!(config.endpoints.len(), 2);
        assert!(load(home.path(), Some(&format!("[{GLM},{GLM}]"))).is_err());
    }

    #[test]
    fn same_provider_multiple_endpoints_keep_distinct_slots_and_urls() {
        let glm_work =
            r#"{"endpoint":"glm-work","base_url":"http://127.0.0.1:9/v4","api":"chat_completions","model":"glm-fast"}"#;
        let custom_a = r#"{"endpoint":"deepseek","base_url":"http://127.0.0.1:10/v1","model":"deepseek-chat"}"#;
        let custom_b =
            r#"{"endpoint":"proxy","base_url":"http://127.0.0.1:11/v1","api":"responses","model":"o3-mini"}"#;
        let home = tempfile::tempdir().unwrap();
        let text = format!("[{GLM},{glm_work},{custom_a},{custom_b}]");
        let config = load(home.path(), Some(&text)).unwrap();
        assert_eq!(config.default_model.as_deref(), Some("glm/glm-5.4"));
        assert_eq!(
            config.local_model_slots,
            [
                "glm/glm-5.4",
                "glm-work/glm-fast",
                "deepseek/deepseek-chat",
                "proxy/o3-mini"
            ]
        );
        assert_eq!(config.endpoints.len(), 4);
        assert_eq!(config.endpoints["glm"].base_url, config.endpoints["glm-work"].base_url);
        assert_eq!(config.endpoints["proxy"].api, ip_models::WireApi::Responses);
    }

    #[test]
    fn an_empty_home_is_a_valid_config() {
        let home = tempfile::tempdir().unwrap();
        for yaml in [None, Some(""), Some("# 只有注释\n")] {
            if let Some(yaml) = yaml {
                std::fs::write(home.path().join("ip.yaml"), yaml).unwrap();
            }
            let config = load(home.path(), None).unwrap();
            check(&config).unwrap();
            assert!(config.roles.is_empty());
            assert_eq!(config.data_dir, home.path().join("data"));
        }
    }

    #[test]
    fn settings_the_kernel_owns_are_refused() {
        for key in REFUSED {
            let home = write(&format!("{key}: {{}}\n"));
            let error = load(home.path(), None).err().unwrap();
            assert_eq!(error.code, "config_invalid");
            assert!(error.message.contains(key), "{}", error.message);
        }
    }

    #[test]
    fn a_missing_key_is_reported() {
        let home = tempfile::tempdir().unwrap();
        let model = GLM.replace("}", r#","api_key_env":"IP_TEST_KEY_THAT_IS_NOT_SET"}"#);
        assert_eq!(load(home.path(), Some(&model)).err().unwrap().code, "model_key_missing");
        assert_eq!(load(home.path(), Some("{}")).err().unwrap().code, "config_invalid");
    }

    /// 岗位写的端点不在：没选过模型时让人去选，选了就用它；没有价格时预算不生效，别的岗位不受影响。
    #[test]
    fn missing_endpoints_fall_back_to_the_chosen_model() {
        let home = write(
            r#"
endpoints: { own: { base_url: "http://127.0.0.1:9/v1", prices: { m: { input: 1, output: 2 } } } }
memory: { extract_model: gone/small }
roles:
  - { id: a, description: 甲, model: { default: gone/big, escalate: gone/huge }, budget_per_day_usd: 5 }
  - { id: b, description: 乙, model: { default: own/m }, budget_per_day_usd: 5 }
agents: [{ id: a1, role: a, name: 小甲 }, { id: b1, role: b, name: 小乙 }]
"#,
        );
        let config = load(home.path(), None).unwrap();
        assert_eq!(check(&config).unwrap_err().code, "model_key_missing");

        let mut config = load(home.path(), Some(GLM)).unwrap();
        assert_eq!(config.fall_back_to_default_model(), ["a".into()]);
        check(&config).unwrap();
        let [a, b] = &config.roles[..] else { panic!() };
        assert_eq!((a.model.default.as_str(), &a.model.escalate), ("glm/glm-5.4", &None));
        assert_eq!((b.model.default.as_str(), b.budget_per_day_usd), ("own/m", Some(5.0)));
        assert_eq!(config.memory.extract_model, None);
    }
}

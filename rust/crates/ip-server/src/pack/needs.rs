//! 岗位还缺哪些外部工具（`docs/ip/desktop.md` 7.3）：拿导入过的包里声明的，和这台电脑接上的比。
//! 导入时的提示、“工具”页、再导出都用这一份。

use std::collections::BTreeMap;

use ip_core::RoleId;
use ip_mcp::ServerConfig;
use ip_pack::ToolNeed;
use ip_store::Store;
use serde::Serialize;

/// 一个岗位还用不了的。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Gap {
    pub role: String,
    /// 声明了、但这个岗位拿不到的工具。整个没接、包里又没写有哪些工具时为空。
    pub tools: Vec<String>,
}

/// 一个包声明的一项。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Declared {
    /// 包的名字。
    pub pack: String,
    pub need: ToolNeed,
}

/// 导入过的包声明的全部外部工具。
pub(crate) async fn declared(store: &Store) -> Result<Vec<Declared>, String> {
    let sources = super::import::sources(store).await?;
    Ok(sources
        .into_values()
        .flat_map(|s| {
            let pack = s.name;
            s.tool_needs.into_iter().map(move |need| Declared {
                pack: pack.clone(),
                need,
            })
        })
        .collect())
}

/// 声明了要用它的岗位里，哪些还用不了。只看配置怎么写，不看现在连没连上。
pub(crate) fn gaps(need: &ToolNeed, servers: &BTreeMap<String, ServerConfig>) -> Vec<Gap> {
    let server = servers.get(&need.id);
    need.roles
        .iter()
        .filter_map(|role| {
            let id = RoleId::from(role.as_str());
            let given = server.filter(|s| s.roles.is_empty() || s.roles.contains(&id));
            let tools = match given {
                None => need.tools.clone(),
                // 没写白名单：服务器有什么就给什么，不算缺。
                Some(s) if s.tools.is_empty() => return None,
                Some(s) => {
                    let missing: Vec<String> = need.tools.iter().filter(|t| !s.tools.contains(t)).cloned().collect();
                    if missing.is_empty() {
                        return None;
                    }
                    missing
                }
            };
            Some(Gap {
                role: role.clone(),
                tools,
            })
        })
        .collect()
}

/// 这一项还要不要人去接。
pub(crate) fn missing(need: &ToolNeed, servers: &BTreeMap<String, ServerConfig>) -> bool {
    !servers.contains_key(&need.id) || !gaps(need, servers).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn need(roles: &[&str], tools: &[&str]) -> ToolNeed {
        ToolNeed {
            id: "macro".into(),
            roles: roles.iter().map(ToString::to_string).collect(),
            tools: tools.iter().map(ToString::to_string).collect(),
            ..ToolNeed::default()
        }
    }

    fn server(roles: &[&str], tools: &[&str]) -> BTreeMap<String, ServerConfig> {
        let config = ServerConfig {
            command: "x".into(),
            roles: roles.iter().map(|r| RoleId::from(*r)).collect(),
            tools: tools.iter().map(ToString::to_string).collect(),
            ..ServerConfig::default()
        };
        BTreeMap::from([("macro".into(), config)])
    }

    #[test]
    fn a_role_lacks_what_it_declared_and_was_not_given() {
        let need = need(&["a", "b"], &["x", "y"]);
        let found = |servers| {
            gaps(&need, &servers)
                .into_iter()
                .map(|g| (g.role, g.tools.join(",")))
                .collect::<Vec<_>>()
        };
        let pair = |role: &str, tools: &str| (role.to_string(), tools.to_string());
        assert_eq!(found(BTreeMap::new()), [pair("a", "x,y"), pair("b", "x,y")]);
        assert_eq!(found(server(&["a"], &["x", "y", "z"])), [pair("b", "x,y")]);
        assert_eq!(found(server(&["a", "b"], &["x"])), [pair("a", "y"), pair("b", "y")]);
        assert_eq!(found(server(&[], &[])), []);
        assert!(missing(&need, &server(&["a"], &[])));
        assert!(!missing(&need, &server(&["a", "b"], &["y", "x"])));
    }
}

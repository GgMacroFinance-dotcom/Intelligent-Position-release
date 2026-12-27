//! 读一个包：只解析，不写盘。

use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Seek, SeekFrom};

use ip_router::{Fallback, RouterSpec, Rule};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use sha2::{Digest, Sha256};
use zip::ZipArchive;
use zip::result::ZipError;

use crate::path::{check_all, show};
use crate::{
    CONTEXT, FORMAT, FileSum, Ignored, MANIFEST, MAX_ENTRIES, MAX_FILE_BYTES, MAX_FILES, MAX_ORG_BYTES,
    MAX_TOTAL_BYTES, MEMORY, Manifest, Memory, ORG, Org, Pack, PackError, ROUTER, ToolNeed, id_ok,
};

/// 最多列多少条没导入的东西，免得一个坏包塞满结果页。
const MAX_IGNORED: usize = 200;
/// `tool_needs` 里给人看的那句话最多多少字。
const MAX_PURPOSE: usize = 200;

/// 读出来的包，和里面没有采用的东西。
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    pub pack: Pack,
    pub ignored: Vec<Ignored>,
}

/// 大小上限。正式用的就是 [`LIMITS`]，测试里换小的，不用真的压几百 MB。
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub file: u64,
    pub total: u64,
    pub files: usize,
}

pub(crate) const LIMITS: Limits = Limits {
    file: MAX_FILE_BYTES,
    total: MAX_TOTAL_BYTES,
    files: MAX_FILES,
};

/// 读一个包并查完全部规则；有一条不过就整个不要。
pub fn read<R: Read + Seek>(reader: R) -> Result<Opened, PackError> {
    read_with(reader, LIMITS)
}

pub(crate) fn read_with<R: Read + Seek>(mut reader: R, limits: Limits) -> Result<Opened, PackError> {
    let len = reader.seek(SeekFrom::End(0)).map_err(io)?;
    if len > limits.total {
        return Err(PackError::TooBig);
    }
    reader.seek(SeekFrom::Start(0)).map_err(io)?;
    let mut zip = ZipArchive::new(reader).map_err(|e| PackError::NotAPack(e.to_string()))?;
    // zip 库按名字存，同名的后一个会盖掉前一个，所以要单独问它。
    if zip.has_duplicate_names() {
        return Err(PackError::DuplicatePath("（同名文件）".into()));
    }
    if zip.len() > limits.files {
        return Err(PackError::TooManyFiles);
    }

    // 清单最先看：格式比程序新时，别的规则可能已经变了，要提示升级，不能报成坏包。
    let index = zip
        .index_for_name(MANIFEST)
        .ok_or_else(|| PackError::NotAPack(format!("里面没有 {MANIFEST}")))?;
    let mut budget = limits.total;
    let raw = read_entry(&mut zip, index, MANIFEST, limits.file, &mut budget)?;
    let mut ignored = List::default();
    let manifest = manifest(&raw, &mut ignored)?;

    let mut names = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i).map_err(|e| PackError::NotAPack(e.to_string()))?;
        let name = String::from_utf8(entry.name_raw().to_vec())
            .map_err(|e| PackError::BadPath(show(&String::from_utf8_lossy(e.as_bytes())), "文件名不是 UTF-8"))?;
        // 文件夹自己占的那一条没有内容，路径照样查。
        if entry.is_dir() {
            let dir = name.trim_end_matches('/');
            crate::check_path(dir).map_err(|why| PackError::BadPath(show(dir), why))?;
            continue;
        }
        if !entry.is_file()
            || entry
                .unix_mode()
                .is_some_and(|m| !matches!(m & 0o170_000, 0 | 0o100_000))
        {
            return Err(PackError::NotAFile(show(&name)));
        }
        if entry.size() > limits.file {
            return Err(PackError::FileTooBig(show(&name)));
        }
        names.push((i, name));
    }
    check_all(names.iter().map(|(_, n)| n.as_str()))?;
    names.retain(|(_, n)| n != MANIFEST);
    if let Some((_, name)) = names.iter().find(|(_, n)| !manifest.files.contains_key(n)) {
        return Err(PackError::Checksum(show(name)));
    }
    if names.len() != manifest.files.len() {
        let have: HashSet<&str> = names.iter().map(|(_, n)| n.as_str()).collect();
        let missing = manifest.files.keys().find(|n| !have.contains(n.as_str()));
        return Err(PackError::Checksum(missing.map(|n| show(n)).unwrap_or_default()));
    }

    let mut pack = Pack::default();
    let mut org = None;
    for (i, name) in names {
        let bytes = read_entry(&mut zip, i, &name, limits.file, &mut budget)?;
        if manifest.files.get(&name) != Some(&sum(&bytes)) {
            return Err(PackError::Checksum(show(&name)));
        }
        if name == ORG {
            org = Some(parse_org(&bytes, &mut ignored)?);
        } else if name == ROUTER {
            pack.router = Some(parse_router(&bytes, &mut ignored)?);
        } else if let Some(path) = name.strip_prefix(CONTEXT) {
            pack.context.insert(path.to_string(), bytes);
        } else if let Some(role) = name.strip_prefix(MEMORY).and_then(|n| n.strip_suffix(".json"))
            && id_ok(role)
        {
            let memory: Memory = parse(&name, &json(&name, &bytes)?, &mut ignored)?;
            pack.memory.insert(role.to_string(), memory);
        } else {
            ignored.add(&name, "这个程序不认识这个文件");
        }
    }
    pack.org = org.ok_or_else(|| PackError::NotAPack(format!("里面没有 {ORG}")))?;
    pack.manifest = manifest;
    check_ids(&pack.org)?;
    clean_needs(&mut pack.org, &mut ignored);
    let roles: HashSet<&str> = pack.org.roles.iter().map(|r| r.id.as_str()).collect();
    pack.memory.retain(|role, _| {
        let known = roles.contains(role.as_str());
        if !known {
            ignored.add(&format!("{MEMORY}{role}.json"), "包里没有这个岗位");
        }
        known
    });
    Ok(Opened {
        pack,
        ignored: ignored.items,
    })
}

pub(crate) fn sum(bytes: &[u8]) -> FileSum {
    FileSum {
        sha256: Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect(),
        size: bytes.len() as u64,
    }
}

fn io(e: std::io::Error) -> PackError {
    PackError::Io(e.to_string())
}

/// 解开一个文件。包里写的大小不可信，按真正解出来的字节数算，超了就停。
fn read_entry<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    index: usize,
    name: &str,
    max: u64,
    budget: &mut u64,
) -> Result<Vec<u8>, PackError> {
    let broken = |e: String| PackError::Broken(show(name), e);
    let entry = zip.by_index(index).map_err(|e| match e {
        ZipError::UnsupportedArchive(_) | ZipError::InvalidPassword => broken("加了密，或用了不支持的压缩方式".into()),
        e => broken(e.to_string()),
    })?;
    let limit = max.min(*budget);
    let mut out = Vec::new();
    entry
        .take(limit + 1)
        .read_to_end(&mut out)
        .map_err(|e| broken(e.to_string()))?;
    let size = out.len() as u64;
    if size > max {
        return Err(PackError::FileTooBig(show(name)));
    }
    if size > *budget {
        return Err(PackError::TooBig);
    }
    *budget -= size;
    Ok(out)
}

/// 没采用的东西，条数有上限。
#[derive(Default)]
struct List {
    items: Vec<Ignored>,
}

impl List {
    fn add(&mut self, what: &str, why: &str) {
        match self.items.len() {
            n if n < MAX_IGNORED => self.items.push(Ignored {
                what: show(what),
                why: why.into(),
            }),
            MAX_IGNORED => self.items.push(Ignored {
                what: "……".into(),
                why: "还有更多，没有全列".into(),
            }),
            _ => {}
        }
    }
}

fn json(name: &str, bytes: &[u8]) -> Result<Value, PackError> {
    serde_json::from_slice(bytes).map_err(|e| PackError::Broken(show(name), format!("不是合法的 JSON（{e}）")))
}

fn manifest(bytes: &[u8], ignored: &mut List) -> Result<Manifest, PackError> {
    let value = json(MANIFEST, bytes)?;
    match value.get("format").and_then(Value::as_u64) {
        Some(n) if n > u64::from(FORMAT) => return Err(PackError::TooNew(n)),
        Some(n) if n > 0 => {}
        _ => return Err(PackError::Broken(MANIFEST.into(), "没有写格式版本".into())),
    }
    let manifest: Manifest = parse(MANIFEST, &value, ignored)?;
    if uuid::Uuid::parse_str(&manifest.source).is_err() {
        return Err(PackError::Broken(MANIFEST.into(), "来源 id 不对".into()));
    }
    Ok(manifest)
}

/// 按类型读，再和原文比出多余的字段。包里的类型每个字段都会写出来，所以原文里有、写回去没有的就是不认识的。
fn parse<T: Serialize + DeserializeOwned>(name: &str, value: &Value, ignored: &mut List) -> Result<T, PackError> {
    let broken = |e: serde_json::Error| PackError::Broken(show(name), show(&e.to_string()));
    let parsed = T::deserialize(value).map_err(broken)?;
    extra(name, value, &serde_json::to_value(&parsed).map_err(broken)?, ignored);
    Ok(parsed)
}

fn extra(at: &str, given: &Value, kept: &Value, ignored: &mut List) {
    match (given, kept) {
        (Value::Object(given), Value::Object(kept)) => {
            for (key, value) in given {
                match kept.get(key) {
                    Some(k) => extra(&format!("{at} 的 {key}"), value, k, ignored),
                    None => ignored.add(&format!("{at} 的 {key}"), why(key)),
                }
            }
        }
        (Value::Array(given), Value::Array(kept)) => {
            for (i, (g, k)) in given.iter().zip(kept).enumerate() {
                let label = match g.get("id").and_then(Value::as_str) {
                    Some(id) => format!("{at} `{id}`"),
                    None => format!("{at} 第 {} 项", i + 1),
                };
                extra(&label, g, k, ignored);
            }
        }
        _ => {}
    }
}

/// 不认识的字段为什么不要。会执行程序或放宽权限的单独说清楚（5.4 第 4 条）。
fn why(key: &str) -> &'static str {
    match key {
        "mcp_servers" | "engines" | "command" | "args" | "env" | "env_from" | "env_inherit" | "url" | "cwd" => {
            "包不能带会执行程序或连到别处的设置，要用的工具请自己接"
        }
        "sandbox" | "action_approvals" | "approvals" | "unisolated_shell" | "workspace" => {
            "包不能改沙箱、审批和工作目录"
        }
        "channels" | "data_sources" | "endpoints" | "hub" | "node" | "database" | "push" | "subscriptions"
        | "auth_token_env" | "allowed_origins" => "包不能改这台主机的连接和密钥设置",
        "enabled" => "定时任务导入后都是停着的",
        _ => "这个程序不认识这一项",
    }
}

fn parse_org(bytes: &[u8], ignored: &mut List) -> Result<Org, PackError> {
    check_size(bytes)?;
    parse(ORG, &json(ORG, bytes)?, ignored)
}

/// 路由规则逐条读：有一条看不懂就只跳过那一条。不认识的条件不能丢掉再用，那样规则会比原来管得宽。
fn parse_router(bytes: &[u8], ignored: &mut List) -> Result<RouterSpec, PackError> {
    let value = json(ROUTER, bytes)?;
    let Value::Object(map) = &value else {
        return Err(PackError::Broken(ROUTER.into(), "不是一个对象".into()));
    };
    let mut spec = RouterSpec::default();
    for (key, value) in map {
        let ok = match key.as_str() {
            "rules" => {
                let Value::Array(rules) = value else {
                    return Err(PackError::Broken(ROUTER.into(), "rules 不是列表".into()));
                };
                check_count("路由规则", rules.len())?;
                let mut seen = HashSet::new();
                for (i, rule) in rules.iter().enumerate() {
                    match serde_json::from_value::<Rule>(rule.clone()) {
                        Ok(r) if seen.insert(r.id.trim().to_string()) => spec.rules.push(r),
                        Ok(r) => ignored.add(&format!("路由规则 `{}`", r.id), "id 重复"),
                        Err(_) => {
                            let label = rule
                                .get("id")
                                .and_then(Value::as_str)
                                .map_or_else(|| format!("第 {} 条路由规则", i + 1), |id| format!("路由规则 `{id}`"));
                            ignored.add(&label, "这个程序看不懂这条规则");
                        }
                    }
                }
                true
            }
            "fallback" => serde_json::from_value::<Fallback>(value.clone())
                .map(|f| spec.fallback = f)
                .is_ok(),
            "semantic" if value.is_null() => true,
            "semantic" => serde_json::from_value(value.clone())
                .map(|s| spec.semantic = Some(s))
                .is_ok(),
            _ => false,
        };
        if !ok {
            ignored.add(&format!("{ROUTER} 的 {key}"), why(key));
        }
    }
    Ok(spec)
}

pub(crate) fn check_size(org: &[u8]) -> Result<(), PackError> {
    if org.len() > MAX_ORG_BYTES {
        let why = format!("太大了，最大 {} MB", MAX_ORG_BYTES / 1024 / 1024);
        return Err(PackError::Broken(ORG.into(), why));
    }
    Ok(())
}

fn check_count(what: &str, count: usize) -> Result<(), PackError> {
    if count > MAX_ENTRIES {
        return Err(PackError::Broken(what.into(), format!("太多了，最多 {MAX_ENTRIES} 个")));
    }
    Ok(())
}

/// id 只能用安全的字符、不能重复，个数有上限。写包时也查。
pub(crate) fn check_ids(org: &Org) -> Result<(), PackError> {
    let groups: [(&str, Vec<&str>); 3] = [
        ("岗位", org.roles.iter().map(|r| r.id.as_str()).collect()),
        ("员工", org.agents.iter().map(|a| a.id.as_str()).collect()),
        ("定时任务", org.schedules.iter().map(|s| s.id.as_str()).collect()),
    ];
    check_count("外部工具", org.tool_needs.len())?;
    for (kind, ids) in groups {
        check_count(kind, ids.len())?;
        let mut seen = HashSet::new();
        for id in ids {
            // 定时任务的 id 内核只要求不为空，不进文件名，放宽一点。
            let ok = if kind == "定时任务" {
                !id.trim().is_empty()
            } else {
                id_ok(id)
            };
            if !ok {
                let why = format!("{kind} id `{}` 只能包含字母、数字、`-` 和 `_`", show(id));
                return Err(PackError::Broken(ORG.into(), why));
            }
            if !seen.insert(id) {
                return Err(PackError::Broken(ORG.into(), format!("{kind} `{}` 重复了", show(id))));
            }
        }
    }
    Ok(())
}

/// `tool_needs` 是给人看的说明，里面的链接会被点开，所以逐项查；不合格的那一项去掉，不影响别的。
fn clean_needs(org: &mut Org, ignored: &mut List) {
    let roles: HashSet<String> = org.roles.iter().map(|r| r.id.clone()).collect();
    let mut needs: BTreeMap<String, ToolNeed> = BTreeMap::new();
    for mut need in std::mem::take(&mut org.tool_needs) {
        let label = format!("外部工具 `{}`", need.id);
        // 和 MCP 服务器名的规则一样：它要拼进 `mcp__<id>__<工具>`。
        let ok = id_ok(&need.id) && need.id.len() <= 24 && !need.id.contains("__");
        if !ok || needs.contains_key(&need.id) {
            ignored.add(&label, if ok { "重复了" } else { "名字不对" });
            continue;
        }
        need.roles.retain(|r| roles.contains(r));
        need.tools.retain(|t| {
            let ok = !t.is_empty() && t.len() <= 128 && !t.chars().any(|c| c.is_whitespace() || c.is_control());
            if !ok {
                ignored.add(&format!("{label} 的工具 {t}"), "名字不对");
            }
            ok
        });
        if let Some(url) = &need.homepage
            && !homepage_ok(url)
        {
            ignored.add(&format!("{label} 的 homepage"), "只能是 https 链接");
            need.homepage = None;
        }
        need.purpose = show(&need.purpose.chars().take(MAX_PURPOSE).collect::<String>());
        needs.insert(need.id.clone(), need);
    }
    org.tool_needs = needs.into_values().collect();
}

/// 只要 https、有主机名、不带用户名密码（`https://真网站@假网站/` 会骗人）。
pub(crate) fn homepage_ok(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    url.len() <= 500
        && !host.is_empty()
        && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c))
        && url.chars().all(|c| c.is_ascii_graphic() && !"\"'<>\\`".contains(c))
}

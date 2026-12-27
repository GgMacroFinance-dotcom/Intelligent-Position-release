//! 写一个包，和写之前抹掉像密钥的内容。

use std::collections::BTreeMap;
use std::io::{Seek, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::path::{check_all, show};
use crate::read::{check_ids, check_size, homepage_ok, sum};
use crate::{
    CONTEXT, FORMAT, MANIFEST, MAX_FILE_BYTES, MAX_FILES, MAX_TOTAL_BYTES, MEMORY, ORG, Pack, PackError, ROUTER, id_ok,
};

/// 哪里有像密钥的内容，有几处。不带内容本身。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub place: String,
    pub count: usize,
}

impl Pack {
    /// 写成一个包。`manifest` 的格式版本和校验和现算，别的照给的写。写之前按读的规则查一遍。
    pub fn write<W: Write + Seek>(&self, out: W) -> Result<W, PackError> {
        check_ids(&self.org)?;
        if let Some(need) = self
            .org
            .tool_needs
            .iter()
            .find(|n| n.homepage.as_deref().is_some_and(|u| !homepage_ok(u)))
        {
            let why = format!("外部工具 `{}` 的 homepage 只能是 https 链接", show(&need.id));
            return Err(PackError::Broken(ORG.into(), why));
        }
        let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let org = pretty(ORG, &self.org)?;
        check_size(&org)?;
        files.insert(ORG.into(), org);
        if let Some(router) = &self.router {
            files.insert(ROUTER.into(), pretty(ROUTER, router)?);
        }
        for (role, memory) in &self.memory {
            if !id_ok(role) {
                return Err(PackError::BadPath(show(role), "岗位 id 不能当文件名"));
            }
            let name = format!("{MEMORY}{role}.json");
            let bytes = pretty(&name, memory)?;
            files.insert(name, bytes);
        }
        for (path, bytes) in &self.context {
            files.insert(format!("{CONTEXT}{path}"), bytes.clone());
        }

        let mut manifest = self.manifest.clone();
        manifest.format = FORMAT;
        manifest.files = files.iter().map(|(name, bytes)| (name.clone(), sum(bytes))).collect();
        files.insert(MANIFEST.into(), pretty(MANIFEST, &manifest)?);

        check_all(files.keys().map(String::as_str))?;
        if files.len() > MAX_FILES {
            return Err(PackError::TooManyFiles);
        }
        if let Some((name, _)) = files.iter().find(|(_, b)| b.len() as u64 > MAX_FILE_BYTES) {
            return Err(PackError::FileTooBig(show(name)));
        }
        if files.values().map(|b| b.len() as u64).sum::<u64>() > MAX_TOTAL_BYTES {
            return Err(PackError::TooBig);
        }

        // 不写文件时间：同样的内容导出两次，除了清单里的导出时间都一样。
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let mut zip = ZipWriter::new(out);
        for (name, bytes) in &files {
            zip.start_file(name.as_str(), options)
                .map_err(|e| PackError::Io(e.to_string()))?;
            zip.write_all(bytes).map_err(|e| PackError::Io(e.to_string()))?;
        }
        zip.finish().map_err(|e| PackError::Io(e.to_string()))
    }

    /// 用 `redact`（给出抹掉以后的文字和抹了几处）过一遍包里所有的文字，抹过的留在包里。返回在哪抹了几处。
    /// 不是文字的附件（图片、PDF）看不了，路径列在第二项里。
    pub fn redact(
        &mut self,
        redact: &dyn Fn(&str) -> (String, usize),
    ) -> Result<(Vec<Finding>, Vec<String>), PackError> {
        let mut found = Vec::new();
        self.org = walk(ORG, &self.org, redact, &mut found)?;
        self.manifest.name = walk(MANIFEST, &self.manifest.name, redact, &mut found)?;
        self.manifest.left_out = walk(MANIFEST, &self.manifest.left_out, redact, &mut found)?;
        if let Some(router) = &self.router {
            self.router = Some(walk(ROUTER, router, redact, &mut found)?);
        }
        for (role, memory) in &mut self.memory {
            *memory = walk(&format!("岗位 {role} 的记忆"), memory, redact, &mut found)?;
        }
        let mut unread = Vec::new();
        for (path, bytes) in &mut self.context {
            let Ok(text) = std::str::from_utf8(bytes) else {
                unread.push(path.clone());
                continue;
            };
            let (clean, count) = redact(text);
            // 以前已经抹过的地方还会被认出来，但没有东西可抹了，不算。
            if count > 0 && clean != text {
                *bytes = clean.into_bytes();
                found.push(Finding {
                    place: format!("团队上下文 {path}"),
                    count,
                });
            }
        }
        Ok((found, unread))
    }
}

fn pretty<T: Serialize>(name: &str, value: &T) -> Result<Vec<u8>, PackError> {
    serde_json::to_vec_pretty(value).map_err(|e| PackError::Broken(name.into(), e.to_string()))
}

/// 把一个值里的每段文字过一遍。
fn walk<T: Serialize + DeserializeOwned>(
    at: &str,
    value: &T,
    redact: &dyn Fn(&str) -> (String, usize),
    found: &mut Vec<Finding>,
) -> Result<T, PackError> {
    let broken = |e: serde_json::Error| PackError::Broken(at.into(), e.to_string());
    let mut json = serde_json::to_value(value).map_err(broken)?;
    walk_json(at, &mut json, redact, found);
    serde_json::from_value(json).map_err(broken)
}

fn walk_json(at: &str, value: &mut Value, redact: &dyn Fn(&str) -> (String, usize), found: &mut Vec<Finding>) {
    match value {
        Value::String(s) => {
            let (clean, count) = redact(s);
            if count > 0 && clean != *s {
                *s = clean;
                found.push(Finding {
                    place: at.to_string(),
                    count,
                });
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter_mut().enumerate() {
                let label = match item.get("id").and_then(Value::as_str) {
                    Some(id) => format!("{at} `{id}`"),
                    None => format!("{at} 第 {} 项", i + 1),
                };
                walk_json(&label, item, redact, found);
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                walk_json(&format!("{at} 的 {key}"), item, redact, found);
            }
        }
        _ => {}
    }
}

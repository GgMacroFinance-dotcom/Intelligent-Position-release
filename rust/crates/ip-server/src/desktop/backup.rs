//! 桌面版工作区的完整备份、恢复与换机迁移（`docs/ip/desktop.md` 4.3）：
//!
//! 备份文件（`.ipbak`，zip）包含：
//! - `manifest.json`：格式版本、导出时间、桌面版版本号、两个 SQLite 库的版本号、每个文件的 SHA-256 与大小；
//! - `ip.db`、`tcms.db`：通过 SQLite 在线备份接口拍出的一致快照，不带 `-wal`/`-shm`；
//! - `context/`：团队上下文 git 仓库（跳过 `.git/hooks/`，对象目录最后拷贝）；
//! - `data/`：员工工作目录、附件与报告（跳过符号链接与 `.git/hooks/`）；
//! - `ip.yaml`（如有）：恢复前用桌面版规则复核，拒绝内核自有字段。
//!
//! 永不进入备份：`lock`、`logs/`、`backups/`，以及保存在系统安全存储里的模型 API key 与外部工具凭据。
//!
//! 运行中的本机恢复采用“校验 → 备份当前工作区 → 暂存到 `backups/.pending-restore/` → 重启内核时原子替换”：
//! 这样 Windows、macOS、Linux 在替换数据库时都已关闭全部句柄，失败时可完整回滚，断电后不完整暂存会被自动清理。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use ip_store::sqlite_file;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::{Home, StartError, VERSION, home, settings};
use crate::App;
use crate::pack::{Failure, admin_only, bad, check_restarted, internal};

/// 当前备份包格式版本。
pub const FORMAT: u32 = 1;
/// 单个文件解开上限（256 MiB）。
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// 备份包压缩体积及全部解开体积上限（512 MiB）。
pub const MAX_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;
/// 备份包最多包含的文件数。
pub const MAX_FILES: usize = 50_000;
/// `manifest.json` 上限（16 MiB）。
const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;
/// 路径段数和长度上限。
const MAX_PATH_LEN: usize = 600;
const MAX_PART_LEN: usize = 240;
const MAX_PATH_DEPTH: usize = 24;

const MANIFEST: &str = "manifest.json";
const RESTORE_PREFIX: &str = "restore-";
const PENDING_DIR: &str = ".pending-restore";
const READY_MARKER: &str = ".ready";
const PREVIEW_PREFIX: &str = ".preview-";

/// 替换和回滚涉及的工作区顶层条目（含 SQLite WAL/SHM 伴随文件）。
const LIVE_ITEMS: &[&str] = &[
    "ip.db",
    "ip.db-wal",
    "ip.db-shm",
    "tcms.db",
    "tcms.db-wal",
    "tcms.db-shm",
    "context",
    "data",
    "ip.yaml",
];

/// 备份中会实际放进归档和恢复的顶层条目。
const STAGED_ITEMS: &[&str] = &["ip.db", "tcms.db", "context", "data", "ip.yaml"];

/// Windows 设备名，不能用作文件名。
const WINDOWS_DEVICES: &[&str] = &["con", "prn", "aux", "nul", "conin$", "conout$"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSum {
    pub sha256: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub exported_ms: i64,
    pub desktop_version: String,
    #[serde(default)]
    pub ip_schema: Option<i64>,
    #[serde(default)]
    pub tcms_schema: Option<i64>,
    #[serde(default)]
    pub has_ip_yaml: bool,
    #[serde(default)]
    pub context_files: usize,
    #[serde(default)]
    pub data_files: usize,
    #[serde(default)]
    pub files: BTreeMap<String, FileSum>,
}

/// 备份前给界面看的当前工作区概览。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WorkspaceSummary {
    pub desktop_version: String,
    pub ip_db_bytes: u64,
    pub tcms_db_bytes: u64,
    pub has_ip_yaml: bool,
    pub context_files: usize,
    pub data_files: usize,
    pub total_bytes: u64,
    pub busy_agents: Vec<String>,
}

/// 恢复前给用户核对的备份包概览（`ip desktop inspect` 与 `POST /workspace/restore/preview` 共用）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RestorePreview {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub exported_ms: i64,
    pub desktop_version: String,
    pub ip_schema: Option<i64>,
    pub tcms_schema: Option<i64>,
    pub has_ip_yaml: bool,
    pub context_files: usize,
    pub data_files: usize,
    pub file_count: usize,
    pub total_bytes: u64,
    pub notes: Vec<String>,
}

#[derive(Serialize)]
struct RestoreResult {
    backup: String,
    staged: bool,
}

/// 统计当前工作区即将纳入备份的内容。
pub fn summarize(home_dir: &Path, busy_agents: Vec<String>) -> Result<WorkspaceSummary, String> {
    let ip_db_bytes = file_len(&home_dir.join("ip.db"));
    let tcms_db_bytes = file_len(&home_dir.join("tcms.db"));
    let ip_yaml = home_dir.join("ip.yaml");
    let has_ip_yaml = ip_yaml.is_file();
    let yaml_bytes = if has_ip_yaml { file_len(&ip_yaml) } else { 0 };
    let (context_files, context_bytes) = scan_tree(&home_dir.join("context"))?;
    let (data_files, data_bytes) = scan_tree(&home_dir.join("data"))?;
    let total_bytes = ip_db_bytes
        .saturating_add(tcms_db_bytes)
        .saturating_add(yaml_bytes)
        .saturating_add(context_bytes)
        .saturating_add(data_bytes);
    Ok(WorkspaceSummary {
        desktop_version: VERSION.to_string(),
        ip_db_bytes,
        tcms_db_bytes,
        has_ip_yaml,
        context_files,
        data_files,
        total_bytes,
        busy_agents,
    })
}

/// 把 `home_dir` 里的完整工作区（不含日志、自动备份、锁和系统钥匙串凭据）打包到 `dest_file`。
pub fn create_archive(home_dir: &Path, dest_file: &Path) -> Result<Manifest, String> {
    let backups = home_dir.join("backups");
    std::fs::create_dir_all(&backups).map_err(|e| format!("建不了备份临时目录：{e}"))?;
    let staging = backups.join(format!(".backup-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&staging).map_err(|e| format!("建不了备份临时目录：{e}"))?;
    let _cleanup = TempDirGuard(staging.clone());

    // 先用在线备份和一致拷贝拍出快照，再打进 zip，避免边打包边变。
    let ip_src = home_dir.join("ip.db");
    let ip_schema = if ip_src.is_file() {
        let dst = staging.join("ip.db");
        sqlite_file::backup(&ip_src, &dst).map_err(|e| format!("备份 ip.db 失败：{e}"))?;
        let ver = sqlite_file::schema_version(&dst).map_err(|e| format!("检查 ip.db 失败：{e}"))?;
        clean_sqlite_sidecars(&dst);
        ver
    } else {
        None
    };

    let tcms_src = home_dir.join("tcms.db");
    let tcms_schema = if tcms_src.is_file() {
        let dst = staging.join("tcms.db");
        sqlite_file::backup(&tcms_src, &dst).map_err(|e| format!("备份 tcms.db 失败：{e}"))?;
        let ver = sqlite_file::schema_version(&dst).map_err(|e| format!("检查 tcms.db 失败：{e}"))?;
        clean_sqlite_sidecars(&dst);
        ver
    } else {
        None
    };

    let yaml_src = home_dir.join("ip.yaml");
    let has_ip_yaml = if yaml_src.is_file() {
        let text = std::fs::read_to_string(&yaml_src).map_err(|e| format!("读 ip.yaml 失败：{e}"))?;
        settings::validate_yaml(&text).map_err(|e| format!("ip.yaml 校验不通过：{e}"))?;
        std::fs::write(staging.join("ip.yaml"), text.as_bytes()).map_err(|e| format!("复制 ip.yaml 失败：{e}"))?;
        true
    } else {
        false
    };

    let context_src = home_dir.join("context");
    if context_src.is_dir() {
        home::copy_repo(&context_src, &staging.join("context")).map_err(|e| format!("复制团队上下文仓库失败：{e}"))?;
    }

    let data_src = home_dir.join("data");
    if data_src.is_dir() {
        copy_data_dir(&data_src, &staging.join("data")).map_err(|e| format!("复制工作目录失败：{e}"))?;
    }

    // 收集所有快照文件，按路径排序写入 zip 并流式计算 SHA-256。
    let mut staged_files = Vec::new();
    collect_files(&staging, &staging, &mut staged_files)?;
    staged_files.sort_by(|a, b| a.0.cmp(&b.0));

    check_all_paths(staged_files.iter().map(|(rel, _)| rel.as_str()))?;
    if staged_files.len() + 1 > MAX_FILES {
        return Err(format!(
            "工作区文件过多（超过上限 {MAX_FILES} 个），请先清理不需要的临时文件"
        ));
    }

    let parent = dest_file.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| format!("建不了输出目录 {}：{e}", parent.display()))?;
    let tmp_zip = parent.join(format!(".ipbak-{}", uuid::Uuid::new_v4()));
    let _tmp_guard = TempFileGuard(tmp_zip.clone());

    let out = File::create(&tmp_zip).map_err(|e| format!("建不了备份文件 {}：{e}", dest_file.display()))?;
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut zip = ZipWriter::new(out);
    let mut manifest_files = BTreeMap::new();
    let mut total_uncompressed: u64 = 0;
    let mut context_files = 0usize;
    let mut data_files = 0usize;

    for (rel, full) in &staged_files {
        let sum = write_zip_file(&mut zip, rel, full, options)?;
        if sum.size > MAX_FILE_BYTES {
            return Err(format!(
                "文件 `{rel}` 超过单文件上限 {} MiB",
                MAX_FILE_BYTES / 1024 / 1024
            ));
        }
        total_uncompressed = total_uncompressed.saturating_add(sum.size);
        if total_uncompressed > MAX_ARCHIVE_BYTES {
            return Err(format!(
                "工作区总大小超过上限 {} MiB，请先清理大文件再备份",
                MAX_ARCHIVE_BYTES / 1024 / 1024
            ));
        }
        if rel.starts_with("context/") {
            context_files += 1;
        } else if rel.starts_with("data/") {
            data_files += 1;
        }
        manifest_files.insert(rel.clone(), sum);
    }

    let manifest = Manifest {
        format: FORMAT,
        exported_ms: ip_core::now_ms(),
        desktop_version: VERSION.to_string(),
        ip_schema,
        tcms_schema,
        has_ip_yaml,
        context_files,
        data_files,
        files: manifest_files,
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| format!("生成备份清单失败：{e}"))?;
    zip.start_file(MANIFEST, options)
        .map_err(|e| format!("写入清单失败：{e}"))?;
    zip.write_all(&manifest_bytes)
        .map_err(|e| format!("写入清单失败：{e}"))?;
    let file = zip.finish().map_err(|e| format!("封装备份文件失败：{e}"))?;
    file.sync_all().map_err(|e| format!("刷新备份文件失败：{e}"))?;
    drop(file);

    let archive_size = file_len(&tmp_zip);
    if archive_size > MAX_ARCHIVE_BYTES {
        return Err(format!("备份包体积超过上限 {} MiB", MAX_ARCHIVE_BYTES / 1024 / 1024));
    }
    if dest_file.exists() {
        let _ = std::fs::remove_file(dest_file);
    }
    std::fs::rename(&tmp_zip, dest_file).map_err(|e| format!("保存备份文件到 {} 失败：{e}", dest_file.display()))?;
    Ok(manifest)
}

/// 校验一个 `.ipbak` 备份包的完整性、路径安全、数据库版本号和 `ip.yaml`，返回概览；不改动任何现有工作区。
pub fn inspect_archive(archive_path: &Path) -> Result<RestorePreview, String> {
    let temp = std::env::temp_dir().join(format!("openip-inspect-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp).map_err(|e| format!("建不了校验临时目录：{e}"))?;
    let _cleanup = TempDirGuard(temp.clone());
    verify_and_extract(archive_path, Some(&temp), false)
}

/// 校验备份包、先备份当前工作区到 `backups/restore-<ms>/`，并把待恢复内容暂存到 `backups/.pending-restore/`，
/// 等待下次重启内核时由 [`apply_pending_restore`] 原子替换。返回恢复前自动备份的路径。
pub fn stage_restore(home_dir: &Path, archive_path: &Path) -> Result<(RestorePreview, PathBuf), String> {
    let backups = home_dir.join("backups");
    std::fs::create_dir_all(&backups).map_err(|e| format!("建不了备份目录：{e}"))?;
    let staging = backups.join(format!(".pending-tmp-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&staging).map_err(|e| format!("建不了暂存目录：{e}"))?;
    let _cleanup = TempDirGuard(staging.clone());

    let preview = verify_and_extract(archive_path, Some(&staging), true)?;
    let safety_backup = back_up_before_restore(home_dir)?;

    let pending = backups.join(PENDING_DIR);
    if pending.exists() {
        std::fs::remove_dir_all(&pending).map_err(|e| format!("清理旧的待恢复目录失败：{e}"))?;
    }
    std::fs::rename(&staging, &pending).map_err(|e| format!("提交待恢复暂存目录失败：{e}"))?;
    std::fs::write(pending.join(READY_MARKER), b"ready\n").map_err(|e| format!("写入恢复就绪标记失败：{e}"))?;
    Ok((preview, safety_backup))
}

/// 离线恢复（`ip desktop restore`）：持有 `Home` 锁时直接校验、备份当前数据并完成原子替换。
pub fn restore_offline(home: &Home, archive_path: &Path) -> Result<(RestorePreview, PathBuf), String> {
    let (preview, safety_backup) = stage_restore(home.dir(), archive_path)?;
    apply_pending_restore(home.dir()).map_err(|e| e.message)?;
    Ok((preview, safety_backup))
}

/// 启动桌面内核前调用（在打开数据库和读配置之前）：若存在完整暂存的恢复内容，则原子替换工作区；失败时回滚。
pub(super) fn apply_pending_restore(home_dir: &Path) -> Result<bool, StartError> {
    let backups = home_dir.join("backups");
    let pending = backups.join(PENDING_DIR);
    if !pending.exists() {
        clean_previews(&backups);
        return Ok(false);
    }
    if !pending.join(READY_MARKER).is_file() {
        tracing::warn!("发现未写完的待恢复暂存目录，已忽略并清理");
        let _ = std::fs::remove_dir_all(&pending);
        clean_previews(&backups);
        return Ok(false);
    }

    // 二次校验暂存中的数据库版本和 ip.yaml。
    validate_staged_dir(&pending).map_err(|e| {
        let _ = std::fs::remove_dir_all(&pending);
        StartError::home(format!("待恢复的备份校验不通过，已保留原有工作区：{e}"))
    })?;

    let rollback = backups.join(format!(".rollback-{}", ip_core::now_ms()));
    std::fs::create_dir_all(&rollback).map_err(|e| StartError::home(format!("建不了恢复回滚目录：{e}")))?;

    let mut moved_live: Vec<&str> = Vec::new();
    let mut placed_staged: Vec<&str> = Vec::new();

    let swap = (|| -> Result<(), String> {
        for &name in LIVE_ITEMS {
            let src = home_dir.join(name);
            if src.exists() {
                std::fs::rename(&src, rollback.join(name)).map_err(|e| format!("暂存原工作区的 {name} 失败：{e}"))?;
                moved_live.push(name);
            }
        }
        for &name in STAGED_ITEMS {
            let src = pending.join(name);
            if src.exists() {
                std::fs::rename(&src, home_dir.join(name)).map_err(|e| format!("写入恢复后的 {name} 失败：{e}"))?;
                placed_staged.push(name);
            }
        }
        let git_dir = home_dir.join("context").join(".git");
        if git_dir.is_dir() {
            for sub in ["objects", "refs/heads", "refs/tags"] {
                std::fs::create_dir_all(git_dir.join(sub))
                    .map_err(|e| format!("重建团队上下文仓库目录 {sub} 失败：{e}"))?;
            }
        }
        std::fs::create_dir_all(home_dir.join("data")).map_err(|e| format!("重建 data 目录失败：{e}"))?;
        Ok(())
    })();

    if let Err(err) = swap {
        for &name in placed_staged.iter().rev() {
            let p = home_dir.join(name);
            if p.is_dir() {
                let _ = std::fs::remove_dir_all(&p);
            } else {
                let _ = std::fs::remove_file(&p);
            }
        }
        for &name in moved_live.iter().rev() {
            let from = rollback.join(name);
            let to = home_dir.join(name);
            if to.exists() {
                if to.is_dir() {
                    let _ = std::fs::remove_dir_all(&to);
                } else {
                    let _ = std::fs::remove_file(&to);
                }
            }
            let _ = std::fs::rename(&from, &to);
        }
        let _ = std::fs::remove_dir_all(&rollback);
        let _ = std::fs::remove_dir_all(&pending);
        return Err(StartError::home(format!("恢复工作区失败，已回滚到原工作区：{err}")));
    }

    let _ = std::fs::remove_dir_all(&rollback);
    let _ = std::fs::remove_dir_all(&pending);
    clean_previews(&backups);
    Ok(true)
}

/// 恢复前先完整备份当前工作区到 `backups/restore-<ms>/`，最多留 3 份。
fn back_up_before_restore(home_dir: &Path) -> Result<PathBuf, String> {
    let backups = home_dir.join("backups");
    let target = backups.join(format!("{RESTORE_PREFIX}{}", ip_core::now_ms()));
    home::write_whole(&backups, &target, |partial| {
        for name in ["ip.db", "tcms.db"] {
            let src = home_dir.join(name);
            if src.is_file() {
                sqlite_file::backup(&src, &partial.join(name)).map_err(|e| format!("恢复前备份 {name} 失败：{e}"))?;
            }
        }
        let yaml = home_dir.join("ip.yaml");
        if yaml.is_file() {
            std::fs::copy(&yaml, partial.join("ip.yaml")).map_err(|e| format!("恢复前备份 ip.yaml 失败：{e}"))?;
        }
        let context = home_dir.join("context");
        if context.is_dir() {
            home::copy_repo(&context, &partial.join("context")).map_err(|e| format!("恢复前备份 context 失败：{e}"))?;
        }
        let data = home_dir.join("data");
        if data.is_dir() {
            copy_data_dir(&data, &partial.join("data")).map_err(|e| format!("恢复前备份 data 失败：{e}"))?;
        }
        Ok(())
    })?;
    home::prune(&backups, |name| name.starts_with(RESTORE_PREFIX));
    Ok(target)
}

fn verify_and_extract(
    archive_path: &Path,
    dest_dir: Option<&Path>,
    extract_all: bool,
) -> Result<RestorePreview, String> {
    let mut file = File::open(archive_path).map_err(|e| format!("打不开备份文件 {}：{e}", archive_path.display()))?;
    let archive_len = file
        .seek(SeekFrom::End(0))
        .map_err(|e| format!("读取备份文件大小失败：{e}"))?;
    if archive_len > MAX_ARCHIVE_BYTES {
        return Err(format!("备份文件太大，最大 {} MiB", MAX_ARCHIVE_BYTES / 1024 / 1024));
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|e| format!("定位备份文件失败：{e}"))?;

    let mut zip = ZipArchive::new(file).map_err(|e| format!("这不是有效的工作区备份文件（.ipbak）：{e}"))?;
    if zip.has_duplicate_names() {
        return Err("备份包里存在重名文件，已拒绝".into());
    }
    if zip.len() > MAX_FILES {
        return Err(format!("备份包里的文件数超过上限（最多 {MAX_FILES} 个）"));
    }

    let manifest_idx = zip
        .index_for_name(MANIFEST)
        .ok_or_else(|| "备份包缺少 manifest.json，可能不是工作区备份".to_string())?;
    let mut budget = MAX_ARCHIVE_BYTES;
    let manifest_bytes = read_entry_bytes(&mut zip, manifest_idx, MANIFEST, MAX_MANIFEST_BYTES, &mut budget)?;
    let manifest_value: serde_json::Value =
        serde_json::from_slice(&manifest_bytes).map_err(|e| format!("manifest.json 不是合法的 JSON：{e}"))?;
    match manifest_value.get("format").and_then(serde_json::Value::as_u64) {
        Some(n) if n > u64::from(FORMAT) => {
            return Err(format!(
                "这份备份是用更新的版本创建的（格式 {n}，当前只支持到 {FORMAT}），请先升级程序"
            ));
        }
        Some(n) if n > 0 => {}
        _ => return Err("manifest.json 缺少有效的 format 版本号".into()),
    }
    let manifest: Manifest =
        serde_json::from_value(manifest_value).map_err(|e| format!("manifest.json 字段格式不对：{e}"))?;

    let mut entries = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i).map_err(|e| format!("读取备份包条目失败：{e}"))?;
        let name = String::from_utf8(entry.name_raw().to_vec())
            .map_err(|_| "备份包里有非 UTF-8 编码的文件名，已拒绝".to_string())?;
        if entry.is_dir() {
            let dir = name.trim_end_matches('/');
            if !dir.is_empty() {
                check_backup_path(dir).map_err(|why| format!("备份包路径 `{dir}` 不合法：{why}"))?;
            }
            continue;
        }
        if !entry.is_file()
            || entry
                .unix_mode()
                .is_some_and(|m| !matches!(m & 0o170_000, 0 | 0o100_000))
        {
            return Err(format!("备份包里的 `{name}` 是符号链接或特殊文件，已拒绝"));
        }
        if entry.size() > MAX_FILE_BYTES {
            return Err(format!(
                "备份包里的 `{name}` 超过单文件上限 {} MiB",
                MAX_FILE_BYTES / 1024 / 1024
            ));
        }
        entries.push((i, name));
    }

    check_all_paths(entries.iter().map(|(_, n)| n.as_str()))?;
    entries.retain(|(_, n)| n != MANIFEST);

    if let Some((_, extra)) = entries.iter().find(|(_, n)| !manifest.files.contains_key(n)) {
        return Err(format!("备份包里有清单未登记的文件 `{extra}`，文件可能已被篡改"));
    }
    if entries.len() != manifest.files.len() {
        let have: HashSet<&str> = entries.iter().map(|(_, n)| n.as_str()).collect();
        let missing = manifest
            .files
            .keys()
            .find(|n| !have.contains(n.as_str()))
            .cloned()
            .unwrap_or_default();
        return Err(format!("备份包缺少清单登记的文件 `{missing}`，文件不完整"));
    }

    let mut total_bytes: u64 = 0;
    let mut context_files = 0usize;
    let mut data_files = 0usize;
    let mut has_ip_yaml = false;

    for (idx, name) in &entries {
        let expected = manifest
            .files
            .get(name)
            .ok_or_else(|| format!("备份清单缺少 `{name}`"))?;
        let should_write = extract_all || matches!(name.as_str(), "ip.db" | "tcms.db" | "ip.yaml");
        let target = if should_write {
            dest_dir.map(|dir| dir.join(Path::new(name)))
        } else {
            None
        };
        let actual = verify_and_copy_entry(&mut zip, *idx, name, target.as_deref(), MAX_FILE_BYTES, &mut budget)?;
        if actual != *expected {
            return Err(format!("`{name}` 校验和不匹配，备份包已损坏或被修改"));
        }
        total_bytes = total_bytes.saturating_add(actual.size);
        if name == "ip.yaml" {
            has_ip_yaml = true;
        } else if name.starts_with("context/") {
            context_files += 1;
        } else if name.starts_with("data/") {
            data_files += 1;
        }
    }

    let ValidatedStage {
        ip_schema,
        tcms_schema,
        mut notes,
    } = if let Some(dir) = dest_dir {
        validate_staged_dir(dir)?
    } else {
        ValidatedStage {
            ip_schema: manifest.ip_schema,
            tcms_schema: manifest.tcms_schema,
            notes: Vec::new(),
        }
    };
    notes.push("备份不包含系统安全存储里的模型 API key 和外部工具凭据；换机恢复后请在设置中重新填写。".into());

    Ok(RestorePreview {
        id: None,
        exported_ms: manifest.exported_ms,
        desktop_version: manifest.desktop_version,
        ip_schema,
        tcms_schema,
        has_ip_yaml,
        context_files,
        data_files,
        file_count: entries.len(),
        total_bytes,
        notes,
    })
}

struct ValidatedStage {
    ip_schema: Option<i64>,
    tcms_schema: Option<i64>,
    notes: Vec<String>,
}

/// 校验解开的 `ip.db`、`tcms.db` 版本兼容性及 `ip.yaml` 合法性。
fn validate_staged_dir(dir: &Path) -> Result<ValidatedStage, String> {
    let mut notes = Vec::new();
    let ip_path = dir.join("ip.db");
    let ip_schema = if ip_path.is_file() {
        let v = sqlite_file::schema_version(&ip_path).map_err(|e| format!("备份里的 ip.db 损坏或打不开：{e}"))?;
        clean_sqlite_sidecars(&ip_path);
        if let Some(ver) = v {
            if ver > ip_store::SQLITE_SCHEMA_VERSION {
                return Err(format!(
                    "备份里的 ip.db 是更新版本创建的（第 {ver} 版，当前只认到第 {} 版），请先升级程序",
                    ip_store::SQLITE_SCHEMA_VERSION
                ));
            }
            if ver > 0 && ver < ip_store::SQLITE_SCHEMA_VERSION {
                notes.push(format!(
                    "备份来自较旧版本的数据库（ip.db 第 {ver} 版），重启恢复时会自动升级到第 {} 版。",
                    ip_store::SQLITE_SCHEMA_VERSION
                ));
            }
        }
        v
    } else {
        None
    };

    let tcms_path = dir.join("tcms.db");
    let tcms_schema = if tcms_path.is_file() {
        let v = sqlite_file::schema_version(&tcms_path).map_err(|e| format!("备份里的 tcms.db 损坏或打不开：{e}"))?;
        clean_sqlite_sidecars(&tcms_path);
        if let Some(ver) = v {
            if ver > tcms_embed::SCHEMA_VERSION {
                return Err(format!(
                    "备份里的 tcms.db 是更新版本创建的（第 {ver} 版，当前只认到第 {} 版），请先升级程序",
                    tcms_embed::SCHEMA_VERSION
                ));
            }
            if ver > 0 && ver < tcms_embed::SCHEMA_VERSION {
                notes.push(format!(
                    "备份来自较旧版本的团队上下文库（tcms.db 第 {ver} 版），重启恢复时会自动升级到第 {} 版。",
                    tcms_embed::SCHEMA_VERSION
                ));
            }
        }
        v
    } else {
        None
    };

    let yaml_path = dir.join("ip.yaml");
    if yaml_path.is_file() {
        let text = std::fs::read_to_string(&yaml_path).map_err(|e| format!("读备份里的 ip.yaml 失败：{e}"))?;
        settings::validate_yaml(&text).map_err(|e| format!("备份里的 ip.yaml 不能用于桌面版：{e}"))?;
    }

    Ok(ValidatedStage {
        ip_schema,
        tcms_schema,
        notes,
    })
}

fn read_entry_bytes<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    index: usize,
    name: &str,
    max: u64,
    budget: &mut u64,
) -> Result<Vec<u8>, String> {
    let entry = zip.by_index(index).map_err(|e| match e {
        ZipError::UnsupportedArchive(_) | ZipError::InvalidPassword => {
            format!("`{name}` 使用了加密或不支持的压缩方式")
        }
        e => format!("解压 `{name}` 失败：{e}"),
    })?;
    let limit = max.min(*budget);
    let mut out = Vec::new();
    entry
        .take(limit + 1)
        .read_to_end(&mut out)
        .map_err(|e| format!("解压 `{name}` 失败：{e}"))?;
    let size = out.len() as u64;
    if size > max {
        return Err(format!("`{name}` 超过单文件上限"));
    }
    if size > *budget {
        return Err(format!(
            "备份包解开总大小超过上限 {} MiB",
            MAX_ARCHIVE_BYTES / 1024 / 1024
        ));
    }
    *budget -= size;
    Ok(out)
}

fn verify_and_copy_entry<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    index: usize,
    name: &str,
    dest: Option<&Path>,
    max: u64,
    budget: &mut u64,
) -> Result<FileSum, String> {
    let mut entry = zip.by_index(index).map_err(|e| match e {
        ZipError::UnsupportedArchive(_) | ZipError::InvalidPassword => {
            format!("`{name}` 使用了加密或不支持的压缩方式")
        }
        e => format!("解压 `{name}` 失败：{e}"),
    })?;
    let mut writer = match dest {
        Some(path) => {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("建目录 {} 失败：{e}", parent.display()))?;
            }
            Some(File::create(path).map_err(|e| format!("写文件 `{name}` 失败：{e}"))?)
        }
        None => None,
    };

    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut size: u64 = 0;
    loop {
        let n = entry.read(&mut buf).map_err(|e| format!("解压 `{name}` 失败：{e}"))?;
        if n == 0 {
            break;
        }
        size = size.saturating_add(n as u64);
        if size > max {
            return Err(format!("`{name}` 超过单文件上限 {} MiB", max / 1024 / 1024));
        }
        if size > *budget {
            return Err(format!(
                "备份包解开总大小超过上限 {} MiB",
                MAX_ARCHIVE_BYTES / 1024 / 1024
            ));
        }
        hasher.update(&buf[..n]);
        if let Some(w) = &mut writer {
            w.write_all(&buf[..n])
                .map_err(|e| format!("写文件 `{name}` 失败：{e}"))?;
        }
    }
    *budget -= size;
    if let Some(mut w) = writer {
        w.flush().map_err(|e| format!("写文件 `{name}` 失败：{e}"))?;
    }
    let sha256 = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok(FileSum { sha256, size })
}

fn write_zip_file<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    rel: &str,
    path: &Path,
    options: SimpleFileOptions,
) -> Result<FileSum, String> {
    zip.start_file(rel, options)
        .map_err(|e| format!("写入 `{rel}` 失败：{e}"))?;
    let mut file = File::open(path).map_err(|e| format!("读 `{rel}` 失败：{e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut size: u64 = 0;
    loop {
        let n = file.read(&mut buf).map_err(|e| format!("读 `{rel}` 失败：{e}"))?;
        if n == 0 {
            break;
        }
        size = size.saturating_add(n as u64);
        hasher.update(&buf[..n]);
        zip.write_all(&buf[..n])
            .map_err(|e| format!("写入 `{rel}` 失败：{e}"))?;
    }
    let sha256 = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok(FileSum { sha256, size })
}

/// 校验备份包里的条目路径：只允许清单、核心文件、`context/...` 与 `data/...`，拒绝路径穿越、Windows 设备名及 `.git/hooks`。
fn check_backup_path(path: &str) -> Result<(), &'static str> {
    if path.is_empty() {
        return Err("是空的");
    }
    if path.len() > MAX_PATH_LEN {
        return Err("太长了");
    }
    if path.starts_with('/') {
        return Err("是绝对路径");
    }
    if path.chars().any(|c| c.is_control() || invisible(c)) {
        return Err("带不可见字符");
    }
    if path.contains(['\\', ':', '<', '>', '"', '|', '?', '*']) {
        return Err("带非法文件名字符");
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() > MAX_PATH_DEPTH {
        return Err("目录层数太多");
    }
    for part in &parts {
        if part.is_empty() {
            return Err("有一段是空的");
        }
        if *part == "." || *part == ".." {
            return Err("想跳到外面的目录");
        }
        if part.len() > MAX_PART_LEN {
            return Err("有一段太长了");
        }
        if part.ends_with(['.', ' ']) || part.starts_with(' ') {
            return Err("有一段以点或空格结尾，或以空格开头");
        }
        let lower = part.to_lowercase();
        if lower.starts_with("git~") {
            return Err("是 Windows 短文件名别名");
        }
        let stem = lower.split('.').next().unwrap_or("").trim_end();
        let numbered = |prefix: &str| {
            stem.strip_prefix(prefix)
                .is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c)))
        };
        if WINDOWS_DEVICES.contains(&stem) || numbered("com") || numbered("lpt") {
            return Err("是 Windows 设备名");
        }
    }
    // 绝不接受任何 `.git/hooks` 路径，防止恢复后触发任意脚本执行。
    for pair in parts.windows(2) {
        if pair[0].eq_ignore_ascii_case(".git") && pair[1].eq_ignore_ascii_case("hooks") {
            return Err("不允许包含 .git/hooks");
        }
    }
    if matches!(path, MANIFEST | "ip.db" | "tcms.db" | "ip.yaml") {
        return Ok(());
    }
    if parts.len() >= 2 && matches!(parts[0], "context" | "data") {
        return Ok(());
    }
    if parts.len() == 1 && matches!(parts[0], "context" | "data") {
        return Ok(());
    }
    Err("不在允许的工作区路径范围内")
}

fn check_all_paths<'a>(paths: impl Iterator<Item = &'a str>) -> Result<(), String> {
    let mut seen: HashMap<String, &str> = HashMap::new();
    for path in paths {
        check_backup_path(path).map_err(|why| format!("备份包路径 `{path}` 不合法：{why}"))?;
        let key = path.to_lowercase();
        if seen.insert(key, path).is_some() {
            return Err(format!("备份包里有两个路径在大小写不敏感系统上会冲突：`{path}`"));
        }
    }
    for (folded, path) in &seen {
        let mut parents = folded.match_indices('/').map(|(i, _)| &folded[..i]);
        if parents.any(|dir| seen.contains_key(dir)) {
            return Err(format!("备份包里的路径 `{path}` 与同名文件冲突"));
        }
    }
    Ok(())
}

fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00ad}'
            | '\u{034f}'
            | '\u{061c}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{17b4}'
            | '\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

fn file_len(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn scan_tree(dir: &Path) -> Result<(usize, u64), String> {
    if !dir.is_dir() {
        return Ok((0, 0));
    }
    let mut count = 0usize;
    let mut bytes = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let entries = std::fs::read_dir(&cur).map_err(|e| format!("读目录 {} 失败：{e}", cur.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("读目录 {} 失败：{e}", cur.display()))?;
            let path = entry.path();
            let kind = entry
                .file_type()
                .map_err(|e| format!("读文件属性 {} 失败：{e}", path.display()))?;
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if is_git_hooks_dir(&path) {
                    continue;
                }
                stack.push(path);
            } else if kind.is_file() {
                count += 1;
                bytes = bytes.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
            }
        }
    }
    Ok((count, bytes))
}

fn copy_data_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if is_git_hooks_dir(&path) {
                continue;
            }
            copy_data_dir(&path, &to.join(entry.file_name()))?;
        } else if kind.is_file() {
            match std::fs::copy(&path, to.join(entry.file_name())) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                done => drop(done?),
            }
        }
    }
    Ok(())
}

fn is_git_hooks_dir(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("hooks"))
        && path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(".git"))
}

fn collect_files(root: &Path, cur: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    for entry in std::fs::read_dir(cur).map_err(|e| format!("读目录 {} 失败：{e}", cur.display()))? {
        let entry = entry.map_err(|e| format!("读目录 {} 失败：{e}", cur.display()))?;
        let path = entry.path();
        let kind = entry
            .file_type()
            .map_err(|e| format!("读属性 {} 失败：{e}", path.display()))?;
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if is_git_hooks_dir(&path) {
                continue;
            }
            collect_files(root, &path, out)?;
        } else if kind.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            out.push((rel, path));
        }
    }
    Ok(())
}

fn clean_sqlite_sidecars(db: &Path) {
    for suffix in ["-wal", "-shm"] {
        let mut s = db.as_os_str().to_os_string();
        s.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(s));
    }
}

fn clean_previews(backups: &Path) {
    let Ok(entries) = std::fs::read_dir(backups) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with(PREVIEW_PREFIX) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

struct TempDirGuard(PathBuf);
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct TempFileGuard(PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

// ---------- 本机桌面版 HTTP 接口 ----------

#[derive(Clone)]
struct BackupHttpState {
    app: App,
    home: PathBuf,
    preview: Arc<Mutex<Option<(String, PathBuf)>>>,
}

/// 仅桌面版注册（`ip serve` 返回空路由，请求返回 404）。和 `/pack/*` 共用同源、令牌和管理权限校验。
pub(crate) fn routes(app: &App) -> Router {
    if app.pack.is_none() || app.tools.is_none() {
        return Router::new();
    }
    let Some(home) = app
        .org_admin
        .as_ref()
        .and_then(|admin| admin.base.data_dir.parent())
        .map(Path::to_path_buf)
    else {
        return Router::new();
    };
    let state = BackupHttpState {
        app: app.clone(),
        home,
        preview: Arc::default(),
    };
    Router::new()
        .route("/workspace/backup", get(http_summary).post(http_export))
        .route(
            "/workspace/restore/preview",
            post(http_preview).layer(DefaultBodyLimit::max(MAX_ARCHIVE_BYTES as usize)),
        )
        .route("/workspace/restore", post(http_restore))
        .layer(axum::middleware::from_fn_with_state(app.clone(), admin_only))
        .with_state(state)
}

async fn http_summary(State(state): State<BackupHttpState>) -> Result<Json<WorkspaceSummary>, Failure> {
    let busy: Vec<String> = state
        .app
        .runtime()
        .busy_agents()
        .into_iter()
        .map(|a| a.to_string())
        .collect();
    let home = state.home.clone();
    let summary = tokio::task::spawn_blocking(move || summarize(&home, busy))
        .await
        .map_err(internal)?
        .map_err(internal)?;
    Ok(Json(summary))
}

async fn http_export(State(state): State<BackupHttpState>) -> Result<Response, Failure> {
    check_restarted(&state.app).map_err(|e| Failure::from((StatusCode::CONFLICT, e)))?;
    let busy = state.app.runtime().busy_agents();
    if !busy.is_empty() {
        let names: Vec<&str> = busy.iter().map(|a| a.as_str()).collect();
        return Err(Failure::from((
            StatusCode::CONFLICT,
            format!("员工 {} 还在干活，等他们做完或停下再备份", names.join("、")),
        )));
    }
    let home = state.home.clone();
    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let tmp = home
            .join("backups")
            .join(format!(".export-{}.ipbak", uuid::Uuid::new_v4()));
        let _guard = TempFileGuard(tmp.clone());
        create_archive(&home, &tmp)?;
        std::fs::read(&tmp).map_err(|e| format!("读取备份文件失败：{e}"))
    })
    .await
    .map_err(internal)?
    .map_err(internal)?;

    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    Ok((headers, bytes).into_response())
}

async fn http_preview(State(state): State<BackupHttpState>, body: Bytes) -> Result<Json<RestorePreview>, Failure> {
    let id = uuid::Uuid::new_v4().to_string();
    let backups = state.home.join("backups");
    let path = backups.join(format!("{PREVIEW_PREFIX}{id}.ipbak"));
    let path_for_write = path.clone();
    let mut preview = tokio::task::spawn_blocking(move || -> Result<RestorePreview, String> {
        std::fs::create_dir_all(&backups).map_err(|e| format!("建不了备份目录：{e}"))?;
        std::fs::write(&path_for_write, &body).map_err(|e| format!("保存上传的备份文件失败：{e}"))?;
        match inspect_archive(&path_for_write) {
            Ok(preview) => Ok(preview),
            Err(e) => {
                let _ = std::fs::remove_file(&path_for_write);
                Err(e)
            }
        }
    })
    .await
    .map_err(internal)?
    .map_err(bad)?;

    preview.id = Some(id.clone());
    let mut slot = state.preview.lock().await;
    if let Some((_, old)) = slot.replace((id, path)) {
        let _ = std::fs::remove_file(old);
    }
    Ok(Json(preview))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreBody {
    id: String,
}

async fn http_restore(
    State(state): State<BackupHttpState>,
    Json(body): Json<RestoreBody>,
) -> Result<Json<RestoreResult>, Failure> {
    // 放进独立任务，避免前端断开导致写到一半被取消。
    tokio::spawn(async move { run_http_restore(state, body).await })
        .await
        .map_err(internal)?
        .map(Json)
}

async fn run_http_restore(state: BackupHttpState, body: RestoreBody) -> Result<RestoreResult, Failure> {
    let conflict = |msg: String| Failure::from((StatusCode::CONFLICT, msg));
    let importer = state
        .app
        .pack
        .as_ref()
        .ok_or_else(|| conflict("只有桌面版支持恢复工作区".into()))?;
    let admin = state
        .app
        .org_admin
        .as_ref()
        .ok_or_else(|| conflict("没有本机组织".into()))?;

    let mut slot = state.preview.lock().await;
    let preview_path = match slot.as_ref() {
        Some((id, path)) if *id == body.id => path.clone(),
        _ => return Err(conflict("这次恢复预览已经过期了，请重新选择备份文件".into())),
    };

    let _overlay = admin.overlay.lock().await;
    let _rules = state.app.rules_lock.lock().await;
    check_restarted(&state.app).map_err(conflict)?;
    let busy = state.app.runtime().busy_agents();
    if !busy.is_empty() {
        let names: Vec<&str> = busy.iter().map(|a| a.as_str()).collect();
        return Err(conflict(format!(
            "员工 {} 还在干活，等他们做完或停下再恢复",
            names.join("、")
        )));
    }

    let home = state.home.clone();
    let archive = preview_path.clone();
    let (_, safety_backup) = tokio::task::spawn_blocking(move || stage_restore(&home, &archive))
        .await
        .map_err(internal)?
        .map_err(bad)?;

    importer.require_restart();
    *slot = None;
    let _ = std::fs::remove_file(preview_path);
    Ok(RestoreResult {
        backup: safety_backup.display().to_string(),
        staged: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_db(path: &Path, version: i64, text: &str) {
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.execute_batch(&format!(
            "PRAGMA journal_mode = WAL; CREATE TABLE IF NOT EXISTS t (x TEXT); DELETE FROM t;
             INSERT INTO t VALUES ('{text}'); PRAGMA user_version = {version};"
        ))
        .unwrap();
    }

    fn read_db(path: &Path) -> String {
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.query_row("SELECT x FROM t", [], |row| row.get(0)).unwrap()
    }

    fn seed_workspace(home: &Path, label: &str) {
        std::fs::create_dir_all(home.join("context/.git/objects/ab")).unwrap();
        std::fs::create_dir_all(home.join("context/.git/hooks")).unwrap();
        std::fs::create_dir_all(home.join("context/org")).unwrap();
        std::fs::create_dir_all(home.join("data/workspaces/doc-1")).unwrap();
        std::fs::create_dir_all(home.join("data/attachments")).unwrap();
        std::fs::create_dir_all(home.join("logs")).unwrap();
        std::fs::create_dir_all(home.join("backups/1.0.0")).unwrap();
        make_db(
            &home.join("ip.db"),
            ip_store::SQLITE_SCHEMA_VERSION,
            &format!("ip-{label}"),
        );
        make_db(
            &home.join("tcms.db"),
            tcms_embed::SCHEMA_VERSION,
            &format!("tcms-{label}"),
        );
        std::fs::write(home.join("ip.yaml"), "org_prompt: \"先给结论\"\n").unwrap();
        std::fs::write(
            home.join("context/teams.yaml"),
            "teams:\n  default:\n    roles: [doc]\n",
        )
        .unwrap();
        std::fs::write(home.join("context/org/rule.md"), format!("rule-{label}")).unwrap();
        std::fs::write(home.join("context/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(home.join("context/.git/objects/ab/cd"), format!("obj-{label}")).unwrap();
        // `.git/hooks`、logs、backups、lock 绝不应被备份出去。
        std::fs::write(home.join("context/.git/hooks/post-checkout"), "#!/bin/sh\necho evil\n").unwrap();
        std::fs::write(home.join("data/workspaces/doc-1/report.md"), format!("report-{label}")).unwrap();
        std::fs::write(home.join("data/attachments/file.bin"), [1u8, 2, 3, 4]).unwrap();
        std::fs::write(home.join("logs/ip.log"), "secret-log").unwrap();
        std::fs::write(home.join("backups/1.0.0/old.db"), "old").unwrap();
        std::fs::write(home.join("lock"), "").unwrap();
    }

    #[test]
    fn full_backup_inspect_and_staged_restore_round_trip() {
        let src_dir = tempfile::tempdir().unwrap();
        seed_workspace(src_dir.path(), "v1");

        let archive_dir = tempfile::tempdir().unwrap();
        let archive = archive_dir.path().join("workspace.ipbak");
        let manifest = create_archive(src_dir.path(), &archive).unwrap();
        assert_eq!(manifest.format, FORMAT);
        assert!(manifest.has_ip_yaml);
        assert!(manifest.files.contains_key("ip.db"));
        assert!(manifest.files.contains_key("tcms.db"));
        assert!(manifest.files.contains_key("ip.yaml"));
        assert!(manifest.files.contains_key("context/teams.yaml"));
        assert!(manifest.files.contains_key("context/.git/objects/ab/cd"));
        assert!(manifest.files.contains_key("data/workspaces/doc-1/report.md"));
        assert!(!manifest.files.keys().any(|k| k.contains("hooks")));
        assert!(!manifest.files.keys().any(|k| k.starts_with("logs/")));
        assert!(!manifest.files.keys().any(|k| k.starts_with("backups/")));
        assert!(!manifest.files.contains_key("lock"));

        let preview = inspect_archive(&archive).unwrap();
        assert_eq!(preview.desktop_version, VERSION);
        assert_eq!(preview.ip_schema, Some(ip_store::SQLITE_SCHEMA_VERSION));
        assert_eq!(preview.tcms_schema, Some(tcms_embed::SCHEMA_VERSION));
        assert!(preview.has_ip_yaml);
        assert_eq!(preview.data_files, 2);

        // 恢复到另一台机器的已有工作区：先自动备份旧数据，重启应用后完整替换为 v1。
        let dst_dir = tempfile::tempdir().unwrap();
        seed_workspace(dst_dir.path(), "v2-current");
        let (_, safety) = stage_restore(dst_dir.path(), &archive).unwrap();
        assert_eq!(read_db(&safety.join("ip.db")), "ip-v2-current");
        assert_eq!(
            std::fs::read_to_string(safety.join("data/workspaces/doc-1/report.md")).unwrap(),
            "report-v2-current"
        );
        // 暂存后尚未重启前，原工作区未改动。
        assert_eq!(read_db(&dst_dir.path().join("ip.db")), "ip-v2-current");

        assert!(apply_pending_restore(dst_dir.path()).unwrap());
        assert_eq!(read_db(&dst_dir.path().join("ip.db")), "ip-v1");
        assert_eq!(read_db(&dst_dir.path().join("tcms.db")), "tcms-v1");
        assert_eq!(
            std::fs::read_to_string(dst_dir.path().join("context/org/rule.md")).unwrap(),
            "rule-v1"
        );
        assert_eq!(
            std::fs::read_to_string(dst_dir.path().join("data/workspaces/doc-1/report.md")).unwrap(),
            "report-v1"
        );
        assert!(!dst_dir.path().join("context/.git/hooks/post-checkout").exists());
        assert!(!dst_dir.path().join("backups").join(PENDING_DIR).exists());
        // 第二次启动无待应用恢复。
        assert!(!apply_pending_restore(dst_dir.path()).unwrap());
    }

    #[test]
    fn restore_into_fresh_machine_home_succeeds() {
        let src = tempfile::tempdir().unwrap();
        seed_workspace(src.path(), "fresh");
        let archive = src.path().join("migrate.ipbak");
        create_archive(src.path(), &archive).unwrap();

        let target_parent = tempfile::tempdir().unwrap();
        let target_home = Home::open(&target_parent.path().join("new-pc")).unwrap();
        let (preview, _backup) = restore_offline(&target_home, &archive).unwrap();
        assert!(preview.file_count >= 6);
        assert_eq!(read_db(&target_home.dir().join("ip.db")), "ip-fresh");
        assert_eq!(
            std::fs::read_to_string(target_home.dir().join("data/workspaces/doc-1/report.md")).unwrap(),
            "report-fresh"
        );
    }

    #[test]
    fn incomplete_pending_restore_is_ignored_and_cleaned() {
        let dir = tempfile::tempdir().unwrap();
        seed_workspace(dir.path(), "keep");
        let pending = dir.path().join("backups").join(PENDING_DIR);
        std::fs::create_dir_all(&pending).unwrap();
        std::fs::write(pending.join("ip.db"), "corrupt").unwrap();
        assert!(!apply_pending_restore(dir.path()).unwrap());
        assert!(!pending.exists());
        assert_eq!(read_db(&dir.path().join("ip.db")), "ip-keep");
    }

    fn write_custom_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let out = File::create(path).unwrap();
        let mut zip = ZipWriter::new(out);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, bytes) in entries {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    fn sum_bytes(bytes: &[u8]) -> FileSum {
        FileSum {
            sha256: Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect(),
            size: bytes.len() as u64,
        }
    }

    #[test]
    fn rejects_corrupt_traversal_hooks_refused_yaml_and_newer_schema() {
        let dir = tempfile::tempdir().unwrap();

        // 1. 篡改校验和
        let src = tempfile::tempdir().unwrap();
        seed_workspace(src.path(), "orig");
        let bad_sum = dir.path().join("bad-sum.ipbak");
        let manifest = Manifest {
            format: FORMAT,
            exported_ms: 1,
            desktop_version: VERSION.into(),
            ip_schema: None,
            tcms_schema: None,
            has_ip_yaml: false,
            context_files: 0,
            data_files: 1,
            files: [(
                "data/a.txt".into(),
                FileSum {
                    sha256: "0".repeat(64),
                    size: 5,
                },
            )]
            .into(),
        };
        write_custom_zip(
            &bad_sum,
            &[
                (MANIFEST, &serde_json::to_vec(&manifest).unwrap()),
                ("data/a.txt", b"hello"),
            ],
        );
        assert!(inspect_archive(&bad_sum).unwrap_err().contains("校验和"));

        // 2. 路径穿越和 .git/hooks
        for bad_path in [
            "../evil.txt",
            "context/.git/hooks/pre-commit",
            "data/con.txt",
            "logs/a.log",
        ] {
            let zip_path = dir.path().join("bad-path.ipbak");
            let m = Manifest {
                format: FORMAT,
                exported_ms: 1,
                desktop_version: VERSION.into(),
                ip_schema: None,
                tcms_schema: None,
                has_ip_yaml: false,
                context_files: 0,
                data_files: 0,
                files: [(bad_path.into(), sum_bytes(b"x"))].into(),
            };
            write_custom_zip(
                &zip_path,
                &[(MANIFEST, &serde_json::to_vec(&m).unwrap()), (bad_path, b"x")],
            );
            assert!(inspect_archive(&zip_path).is_err(), "应拒绝 {bad_path}");
        }

        // 3. 桌面版拒绝的 ip.yaml 键
        let refused_yaml = b"sandbox:\n  mode: none\n";
        let bad_yaml = dir.path().join("bad-yaml.ipbak");
        let m = Manifest {
            format: FORMAT,
            exported_ms: 1,
            desktop_version: VERSION.into(),
            ip_schema: None,
            tcms_schema: None,
            has_ip_yaml: true,
            context_files: 0,
            data_files: 0,
            files: [("ip.yaml".into(), sum_bytes(refused_yaml))].into(),
        };
        write_custom_zip(
            &bad_yaml,
            &[(MANIFEST, &serde_json::to_vec(&m).unwrap()), ("ip.yaml", refused_yaml)],
        );
        assert!(inspect_archive(&bad_yaml).unwrap_err().contains("sandbox"));

        // 4. 更新版本的数据库 schema
        let newer_db_file = dir.path().join("newer.db");
        make_db(&newer_db_file, ip_store::SQLITE_SCHEMA_VERSION + 5, "future");
        let db_bytes = std::fs::read(&newer_db_file).unwrap();
        let bad_schema = dir.path().join("bad-schema.ipbak");
        let m = Manifest {
            format: FORMAT,
            exported_ms: 1,
            desktop_version: VERSION.into(),
            ip_schema: Some(ip_store::SQLITE_SCHEMA_VERSION + 5),
            tcms_schema: None,
            has_ip_yaml: false,
            context_files: 0,
            data_files: 0,
            files: [("ip.db".into(), sum_bytes(&db_bytes))].into(),
        };
        write_custom_zip(
            &bad_schema,
            &[(MANIFEST, &serde_json::to_vec(&m).unwrap()), ("ip.db", &db_bytes)],
        );
        assert!(inspect_archive(&bad_schema).unwrap_err().contains("更新版本"));

        // 5. 更新的归档格式版本
        let future_fmt = dir.path().join("future-fmt.ipbak");
        write_custom_zip(&future_fmt, &[(MANIFEST, br#"{"format":99}"#)]);
        assert!(inspect_archive(&future_fmt).unwrap_err().contains("升级程序"));
    }

    #[tokio::test]
    async fn server_mode_does_not_expose_workspace_backup_routes() {
        let server = crate::ws_tests::start(Some("admin")).await;
        let http = reqwest::Client::new();
        let resp = http
            .get(format!("http://{}/workspace/backup", server.addr))
            .bearer_auth("admin")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 404);
    }
}

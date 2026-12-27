//! 桌面版的数据目录（`docs/ip/desktop.md` 4.3）：
//!
//! ```text
//! ip.yaml  ip.db  tcms.db  context/  data/  logs/  backups/  lock
//! ```
//!
//! 拿到 `lock` 的那个进程才能动别的文件，进程没了系统自己放开。

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use ip_store::sqlite_file;

use super::StartError;

/// 升级备份最多留几份。
const KEEP_BACKUPS: usize = 3;

/// 占着的数据目录，丢掉时放开。
pub struct Home {
    dir: PathBuf,
    _lock: File,
}

impl Home {
    /// 没有就建，占住它。别的进程占着时回 `home_locked`。
    pub fn open(dir: &Path) -> Result<Self, StartError> {
        let unusable = |what: &str, e: std::io::Error| StartError::home(format!("{what} {}：{e}", dir.display()));
        let dir = std::path::absolute(dir).map_err(|e| unusable("数据目录的写法不对", e))?;
        create_private(&dir).map_err(|e| unusable("建不了数据目录", e))?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("lock"))
            .map_err(|e| unusable("写不了数据目录", e))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(StartError::locked(format!(
                    "数据目录被占用：{}。另一个 OpenIP 正在用它，先退出那一个",
                    dir.display()
                )));
            }
            Err(TryLockError::Error(e)) => return Err(unusable("锁不住数据目录", e)),
        }
        for sub in ["data", "logs"] {
            std::fs::create_dir_all(dir.join(sub)).map_err(|e| unusable("写不了数据目录", e))?;
        }
        Ok(Self { dir, _lock: lock })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn logs(&self) -> PathBuf {
        self.dir.join("logs")
    }

    pub(super) fn database(&self) -> PathBuf {
        self.dir.join("ip.db")
    }

    pub(super) fn team_database(&self) -> PathBuf {
        self.dir.join("tcms.db")
    }

    pub(super) fn context_repo(&self) -> PathBuf {
        self.dir.join("context")
    }

    /// 打开数据库以前：比程序新的不打开，要迁移的先把两个库都备份好。在这之前一个字节都不改。
    pub(super) async fn prepare_databases(&self) -> Result<(), StartError> {
        let databases = [
            Database::new(self.database(), ip_store::SQLITE_SCHEMA_VERSION),
            Database::new(self.team_database(), tcms_embed::SCHEMA_VERSION),
        ];
        let backups = self.dir.join("backups");
        tokio::task::spawn_blocking(move || prepare(&databases, &backups, env!("CARGO_PKG_VERSION")))
            .await
            .map_err(|e| StartError::db(format!("检查数据库出错：{e}")))?
    }
}

/// 建目录，只有自己能进（Windows 上靠用户目录自带的权限）。已经有的目录只在是空的、或者是我们的（有 `lock`）时收紧，
/// 免得有人把 `--home` 指到别的目录时改掉它的权限。
fn create_private(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir)?.permissions().mode();
        if mode & 0o077 != 0 {
            if dir.join("lock").exists() || std::fs::read_dir(dir)?.next().is_none() {
                std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
            } else {
                tracing::warn!("{} 本来就有别的文件，没有收紧权限，别的用户可能读得到", dir.display());
            }
        }
    }
    Ok(())
}

/// 一个库文件，和程序认到它的第几版表结构。
struct Database {
    path: PathBuf,
    known: i64,
}

impl Database {
    fn new(path: PathBuf, known: i64) -> Self {
        Self { path, known }
    }

    fn name(&self) -> &std::ffi::OsStr {
        self.path.file_name().unwrap_or_default()
    }

    fn version_in(&self, path: &Path) -> Result<Option<i64>, StartError> {
        sqlite_file::schema_version(path).map_err(|e| StartError::db(format!("打不开 {}：{e}", path.display())))
    }
}

/// 版本都看过再动手。`release` 是程序的版本号，备份放在 `backups/<它>/`。
fn prepare(databases: &[Database], backups: &Path, release: &str) -> Result<(), StartError> {
    let mut found = Vec::new();
    for db in databases {
        let version = db.version_in(&db.path)?;
        if let Some(v) = version.filter(|v| *v > db.known) {
            return Err(StartError::db_newer(format!(
                "{} 是更新版本的 OpenIP 建的（第 {v} 版，这个程序只认到第 {} 版），请升级程序。数据没有改动",
                db.path.display(),
                db.known
            )));
        }
        found.push(version);
    }
    let outdated = |(db, v): (&Database, &Option<i64>)| v.is_some_and(|v| v > 0 && v < db.known);
    if !databases.iter().zip(&found).any(outdated) {
        return Ok(());
    }
    back_up(databases, &found, backups, release)
        .map_err(|e| StartError::db(format!("升级数据库前备份失败，没有升级，数据没有改动：{e}")))
}

fn back_up(databases: &[Database], found: &[Option<i64>], backups: &Path, release: &str) -> Result<(), String> {
    std::fs::create_dir_all(backups).map_err(|e| e.to_string())?;
    // 上次迁移没成、现在又来一遍时，同样的内容已经备份过，留着第一次的。版本对不上的另起一个名字，从不覆盖。
    let target = (1..)
        .map(|n| match n {
            1 => backups.join(release),
            n => backups.join(format!("{release}-{n}")),
        })
        .find_map(|dir| {
            if !dir.exists() {
                return Some(Some(dir));
            }
            let same = databases
                .iter()
                .zip(found)
                .all(|(db, v)| matches!(db.version_in(&dir.join(db.name())), Ok(copy) if copy == *v));
            same.then_some(None)
        })
        .flatten();
    let Some(target) = target else {
        return Ok(());
    };
    // 先写进临时目录，都写完再改名：看得到的备份一定是完整的。
    let partial = backups.join(".partial");
    if partial.exists() {
        std::fs::remove_dir_all(&partial).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir(&partial).map_err(|e| e.to_string())?;
    for (db, version) in databases.iter().zip(found) {
        if version.is_some() {
            sqlite_file::backup(&db.path, &partial.join(db.name())).map_err(|e| e.to_string())?;
        }
    }
    std::fs::rename(&partial, &target).map_err(|e| e.to_string())?;
    tracing::info!("升级数据库前备份到了 {}", target.display());
    prune(backups);
    Ok(())
}

/// 只留最近几份升级备份。名字以数字开头的才是升级备份，别的（导入前的备份）不动。
fn prune(backups: &Path) {
    let Ok(entries) = std::fs::read_dir(backups) else {
        return;
    };
    let mut old: Vec<_> = entries
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(|c: char| c.is_ascii_digit())
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    old.sort();
    let extra = old.len().saturating_sub(KEEP_BACKUPS);
    for (_, dir) in old.drain(..extra) {
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            tracing::warn!("删不掉旧备份 {}：{e}", dir.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 建一个第 `version` 版的库，里面一行 `text`。
    fn database(path: &Path, version: i64, text: &str) {
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.execute_batch(&format!(
            "PRAGMA journal_mode = WAL; CREATE TABLE IF NOT EXISTS t (x TEXT); DELETE FROM t;
             INSERT INTO t VALUES ('{text}'); PRAGMA user_version = {version};"
        ))
        .unwrap();
    }

    fn read(path: &Path) -> String {
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.query_row("SELECT x FROM t", [], |row| row.get(0)).unwrap()
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn only_one_process_gets_the_home() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("新目录");
        let first = Home::open(&home).unwrap();
        assert_eq!(Home::open(&home).err().unwrap().code, "home_locked");
        drop(first);
        Home::open(&home).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&home).unwrap().permissions().mode() & 0o777, 0o700);
        }
    }

    #[test]
    fn backs_up_both_databases_before_migrating() {
        let dir = tempfile::tempdir().unwrap();
        let (ip, tcms, backups) = (
            dir.path().join("ip.db"),
            dir.path().join("tcms.db"),
            dir.path().join("backups"),
        );
        let databases = |ip_known| [Database::new(ip.clone(), ip_known), Database::new(tcms.clone(), 1)];
        // 新装的、版本一样的都不备份。
        prepare(&databases(1), &backups, "1.0.0").unwrap();
        database(&ip, 1, "一");
        database(&tcms, 1, "上下文");
        prepare(&databases(1), &backups, "1.0.0").unwrap();
        assert!(!backups.exists());

        // 要升级：两个库都备份，没变的那个也要，两份才对得上。
        prepare(&databases(2), &backups, "1.1.0").unwrap();
        assert_eq!(read(&backups.join("1.1.0/ip.db")), "一");
        assert_eq!(read(&backups.join("1.1.0/tcms.db")), "上下文");
        // 迁移没成又来一遍：不覆盖，也不多备份。
        prepare(&databases(2), &backups, "1.1.0").unwrap();
        assert_eq!(names(&backups), ["1.1.0"]);

        // 同一个版本号又要迁移（开发中的版本）：另起一个名字。
        database(&ip, 2, "二");
        prepare(&databases(3), &backups, "1.1.0").unwrap();
        assert_eq!(read(&backups.join("1.1.0/ip.db")), "一");
        assert_eq!(read(&backups.join("1.1.0-2/ip.db")), "二");

        // 只留最近 3 份，导入前的备份不算。
        std::fs::create_dir(backups.join("import-1")).unwrap();
        for (known, release) in [(4, "1.2.0"), (5, "1.3.0")] {
            std::thread::sleep(std::time::Duration::from_millis(20));
            database(&ip, known - 1, release);
            prepare(&databases(known), &backups, release).unwrap();
        }
        assert_eq!(names(&backups), ["1.1.0-2", "1.2.0", "1.3.0", "import-1"]);
    }

    #[test]
    fn newer_databases_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let (ip, tcms) = (dir.path().join("ip.db"), dir.path().join("tcms.db"));
        database(&ip, 1, "旧");
        database(&tcms, 9, "新");
        let before = std::fs::read(&tcms).unwrap();
        let error = prepare(
            &[Database::new(ip, 2), Database::new(tcms.clone(), 1)],
            &dir.path().join("backups"),
            "1.0.0",
        )
        .unwrap_err();
        assert_eq!(error.code, "db_newer");
        assert!(!dir.path().join("backups").exists(), "先看完版本再动手");
        assert_eq!(std::fs::read(&tcms).unwrap(), before);
    }

    #[test]
    fn a_broken_database_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let ip = dir.path().join("ip.db");
        std::fs::write(&ip, "这不是数据库，只是一段文字，要够长才会被当成文件头来读".repeat(20)).unwrap();
        let error = prepare(&[Database::new(ip, 1)], &dir.path().join("backups"), "1.0.0").unwrap_err();
        assert_eq!(error.code, "db_open_failed");
    }
}

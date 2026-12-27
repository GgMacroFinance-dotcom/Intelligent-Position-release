//! 测试用的临时库：每个 [`TestDb`] 一个，最后一个句柄丢掉时删掉。
//!
//! 两种后端：
//! - PostgreSQL：一个临时 schema。连接串从环境变量 `IP_TEST_DATABASE_URL` 读，例如本机
//!   `docker compose up -d postgres` 之后设成 `postgres://ip:ip@127.0.0.1:5432/ip`。
//!   没设时直接 panic：存储测试不能悄悄跳过。
//! - SQLite：系统临时目录下的一个文件，什么都不用准备。
//!
//! `ip-store` 自己的测试两种都跑。其他 crate 的测试默认用 PostgreSQL，设 `IP_TEST_BACKEND=sqlite` 改用 SQLite
//! （只测 PostgreSQL 配置的少数几个除外，它们仍要连接串）。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::{DbConfig, Store};

pub const URL_ENV: &str = "IP_TEST_DATABASE_URL";
pub const BACKEND_ENV: &str = "IP_TEST_BACKEND";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Postgres,
    Sqlite,
}

impl Backend {
    /// 按环境变量 `IP_TEST_BACKEND` 选，没设时是 PostgreSQL。
    pub fn from_env() -> Self {
        match std::env::var(BACKEND_ENV).as_deref() {
            Err(_) | Ok("" | "postgres") => Backend::Postgres,
            Ok("sqlite") => Backend::Sqlite,
            Ok(other) => panic!("{BACKEND_ENV} 只能是 postgres 或 sqlite，现在是 {other:?}"),
        }
    }
}

/// 一个临时库。可以开多次（测“重开以后数据还在”）。
pub struct TestDb(Db);

enum Db {
    Postgres { config: DbConfig, guard: Arc<SchemaGuard> },
    Sqlite(Arc<DirGuard>),
}

impl TestDb {
    /// 后端按 [`Backend::from_env`] 选。
    pub fn new() -> Self {
        Self::on(Backend::from_env())
    }

    pub fn on(backend: Backend) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let name = format!(
            "ip_test_{}_{}_{nanos}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        match backend {
            Backend::Postgres => {
                let url = std::env::var(URL_ENV).unwrap_or_else(|_| {
                    panic!("存储测试要一个 PostgreSQL：设环境变量 {URL_ENV}，见 rust/README.md 的“本地开发”")
                });
                static CLEAN: Once = Once::new();
                CLEAN.call_once(|| drop_stale_schemas(&url));
                let mut config = DbConfig::new(url);
                config.schema = name;
                config.max_connections = 4;
                Self(Db::Postgres {
                    guard: Arc::new(SchemaGuard(config.clone())),
                    config,
                })
            }
            Backend::Sqlite => {
                static CLEAN: Once = Once::new();
                CLEAN.call_once(remove_stale_dirs);
                let dir = std::env::temp_dir().join(name);
                std::fs::create_dir(&dir).expect("建测试用的临时目录");
                Self(Db::Sqlite(Arc::new(DirGuard(dir))))
            }
        }
    }

    /// PostgreSQL 的连接配置。SQLite 的临时库没有，会 panic。
    pub fn config(&self) -> &DbConfig {
        match &self.0 {
            Db::Postgres { config, .. } => config,
            Db::Sqlite(_) => panic!("SQLite 的临时库没有 DbConfig"),
        }
    }

    /// SQLite 文件的位置。PostgreSQL 的临时库没有，会 panic。
    pub fn sqlite_path(&self) -> PathBuf {
        match &self.0 {
            Db::Postgres { .. } => panic!("PostgreSQL 的临时库不是文件"),
            Db::Sqlite(dir) => dir.0.join("ip.db"),
        }
    }

    /// 打开这个库；返回的 `Store` 活着时库不会被删。
    pub async fn open(&self) -> Store {
        match &self.0 {
            Db::Postgres { config, guard } => Store::connect_with_guard(config, Some(guard.clone()))
                .await
                .expect("连接测试数据库"),
            Db::Sqlite(guard) => Store::open_sqlite_with_guard(&self.sqlite_path(), Some(guard.clone()))
                .await
                .expect("打开测试数据库"),
        }
    }
}

impl Default for TestDb {
    fn default() -> Self {
        Self::new()
    }
}

/// 开一个只用一次的临时库。
pub async fn store() -> Store {
    TestDb::new().open().await
}

/// 按路径记住的临时库：以前用 SQLite 文件路径开库的测试改动最小，同一个路径再开就是同一个库
/// （测“重启以后还在”）。这些库到进程结束都不删，以后跑测试时由 [`drop_stale_schemas`]、
/// [`remove_stale_dirs`] 清掉。
pub async fn store_at(path: impl AsRef<Path>) -> Store {
    static BY_PATH: Mutex<Option<HashMap<PathBuf, Arc<TestDb>>>> = Mutex::new(None);
    let db = {
        let mut map = BY_PATH.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        map.get_or_insert_with(HashMap::new)
            .entry(path.as_ref().to_path_buf())
            .or_insert_with(|| Arc::new(TestDb::new()))
            .clone()
    };
    db.open().await
}

/// 删掉已经退出的测试进程留下的 schema（名字里带进程号）。测试中途 panic 或用了 [`store_at`] 都会留下。
fn drop_stale_schemas(url: &str) {
    blocking(
        move |client| async move {
            let Ok(rows) = client
                .query(
                    "SELECT nspname FROM pg_namespace WHERE nspname LIKE 'ip\\_test\\_%'",
                    &[],
                )
                .await
            else {
                return;
            };
            for row in rows {
                let name: String = row.get(0);
                let pid = name.split('_').nth(2).and_then(|p| p.parse::<u32>().ok());
                let alive =
                    pid.is_some_and(|pid| pid == std::process::id() || Path::new(&format!("/proc/{pid}")).exists());
                if !alive {
                    let _ = client
                        .batch_execute(&format!("DROP SCHEMA IF EXISTS {name} CASCADE"))
                        .await;
                }
            }
        },
        DbConfig::new(url),
    );
}

/// 删掉一天以前的测试留下的临时目录。不看进程还在不在：各系统查法不同，而没有测试会跑一天。
fn remove_stale_dirs() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > Duration::from_secs(24 * 3600)));
        if old && entry.file_name().to_string_lossy().starts_with("ip_test_") {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// 在另一个线程里用自己的运行时连库做一件事：调用方可能正处在测试的运行时里，不能在这里 `block_on`。
fn blocking<F, Fut>(work: F, config: DbConfig)
where
    F: FnOnce(tokio_postgres::Client) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()>,
{
    let _ = std::thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
            return;
        };
        runtime.block_on(async move {
            let Ok((pg, tls, _)) = config.pg_config() else {
                return;
            };
            let Ok((client, connection)) = pg.connect(tls).await else {
                return;
            };
            tokio::spawn(connection);
            work(client).await;
        });
    })
    .join();
}

struct SchemaGuard(DbConfig);

impl Drop for SchemaGuard {
    fn drop(&mut self) {
        let schema = self.0.schema.clone();
        blocking(
            move |client| async move {
                let _ = client
                    .batch_execute(&format!("DROP SCHEMA IF EXISTS {schema} CASCADE"))
                    .await;
            },
            self.0.clone(),
        );
    }
}

struct DirGuard(PathBuf);

impl Drop for DirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

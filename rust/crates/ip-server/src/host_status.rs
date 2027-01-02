//! 主机状态（`docs/ip/multi-node.md` 第 5 节，D-68 第 2 步）：CPU、内存、磁盘的当前值。
//!
//! - 节点每 [`STATUS_EVERY_SECS`] 秒取一次样，用 `status` 帧发给总控；总控自己也取样。
//!   总控收到后推 `node_status` 帧给控制台，`list_nodes` 里带最近一次的值。
//! - CPU 是两次取样之间忙的比例，内存是物理内存总量减可用量，磁盘量数据目录所在的文件系统。
//!   Linux 读 `/proc`，macOS 用 Mach 与 `sysctlbyname`，Unix 磁盘用 `statvfs`，Windows 用 Win32。
//! - 只有当前值，不存历史。

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::{read_cpu, read_memory};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::{fs_usage, read_cpu, read_memory};

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// 节点（和总控自己）多久取一次样、发一次。
pub const STATUS_EVERY_SECS: u64 = 15;

/// 一台主机的当前状态。读不到的项没有值。
#[derive(Clone, Debug, Default, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct HostStatus {
    /// 取样时间。总控收到节点的状态时换成总控自己的时间，控制台按它判断新不新。
    #[ts(type = "number")]
    pub at_ms: i64,
    /// 两次取样之间 CPU 忙的比例，0 到 100（所有核合在一起）。第一次取样时没有。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cpu_percent: Option<u8>,
    /// 这个进程能用的 CPU 核数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cpus: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub mem_used_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub mem_total_bytes: Option<u64>,
    /// 数据目录所在文件系统已用的字节数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub disk_used_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub disk_total_bytes: Option<u64>,
}

impl HostStatus {
    /// 总控收到节点报的状态时用：时间换成总控的，对不上的数（用的比总共的多、CPU 超过 100）去掉。
    #[must_use]
    pub fn sanitized(mut self, now_ms: i64) -> Self {
        self.at_ms = now_ms;
        if self.cpu_percent.is_some_and(|c| c > 100) {
            self.cpu_percent = None;
        }
        if self.cpus == Some(0) {
            self.cpus = None;
        }
        if !pair_ok(self.mem_used_bytes, self.mem_total_bytes) {
            self.mem_used_bytes = None;
            self.mem_total_bytes = None;
        }
        if !pair_ok(self.disk_used_bytes, self.disk_total_bytes) {
            self.disk_used_bytes = None;
            self.disk_total_bytes = None;
        }
        self
    }
}

/// 用的和总共的要么都有、总共的不为 0 且不小于用的，要么都没有。
fn pair_ok(used: Option<u64>, total: Option<u64>) -> bool {
    match (used, total) {
        (Some(u), Some(t)) => t > 0 && u <= t,
        (None, None) => true,
        _ => false,
    }
}

/// 取样器：记着上一次的 CPU 计数，算两次之间的比例。
#[derive(Debug)]
pub struct Sampler {
    disk_path: PathBuf,
    /// 上一次的（总计，空闲），单位随平台，取差值时相消。
    last_cpu: Option<(u64, u64)>,
}

impl Sampler {
    /// `disk_path` 是数据目录；量它所在的文件系统。
    pub fn new(disk_path: impl Into<PathBuf>) -> Self {
        Self {
            disk_path: disk_path.into(),
            last_cpu: None,
        }
    }

    /// 在桌面内核启动时留一份 CPU 计数，首次打开设置时就能计算两次采样间的比例。
    pub(crate) fn primed(disk_path: PathBuf) -> Self {
        Self {
            disk_path,
            last_cpu: read_cpu(),
        }
    }

    /// 取一次样。单项取不到时留空，不丢掉其他项。
    pub fn sample(&mut self, now_ms: i64) -> HostStatus {
        let cpu = read_cpu();
        let cpu_percent = match (self.last_cpu, cpu) {
            (Some(prev), Some(cur)) => cpu_busy_percent(prev, cur),
            _ => None,
        };
        if cpu.is_some() {
            self.last_cpu = cpu;
        }
        let (mem_used_bytes, mem_total_bytes) = read_memory().map_or((None, None), |(u, t)| (Some(u), Some(t)));
        let (disk_used_bytes, disk_total_bytes) =
            disk_usage(&self.disk_path).map_or((None, None), |(u, t)| (Some(u), Some(t)));
        HostStatus {
            at_ms: now_ms,
            cpu_percent,
            cpus: std::thread::available_parallelism()
                .ok()
                .and_then(|n| u32::try_from(n.get()).ok()),
            mem_used_bytes,
            mem_total_bytes,
            disk_used_bytes,
            disk_total_bytes,
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn read_cpu() -> Option<(u64, u64)> {
    std::fs::read_to_string("/proc/stat")
        .ok()
        .and_then(|s| cpu_counters(&s))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn read_memory() -> Option<(u64, u64)> {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| mem_usage(&s))
}

/// `/proc/stat` 第一行（所有核合计）的（总计，空闲）。空闲算 idle 加 iowait；总计不含 guest（已算在 user 里）。
#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn cpu_counters(stat: &str) -> Option<(u64, u64)> {
    let line = stat.lines().next()?;
    let mut fields = line.split_ascii_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    let nums: Vec<u64> = fields.take(8).map(|f| f.parse().ok()).collect::<Option<_>>()?;
    if nums.len() < 4 {
        return None;
    }
    let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
    let total = nums.iter().sum();
    Some((total, idle))
}

/// 两次计数之间忙的比例，四舍五入到整数。计数没变或倒退（重启、溢出）时没有。
fn cpu_busy_percent(prev: (u64, u64), cur: (u64, u64)) -> Option<u8> {
    let total = cur.0.checked_sub(prev.0)?;
    let idle = cur.1.checked_sub(prev.1)?;
    if total == 0 || idle > total {
        return None;
    }
    let busy = (total - idle) as f64 / total as f64 * 100.0;
    Some(busy.round().clamp(0.0, 100.0) as u8)
}

/// `/proc/meminfo` 的（已用，总共）字节数。已用 = `MemTotal` − `MemAvailable`。
#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn mem_usage(meminfo: &str) -> Option<(u64, u64)> {
    let mut total = None;
    let mut available = None;
    for line in meminfo.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let slot = match key {
            "MemTotal" => &mut total,
            "MemAvailable" => &mut available,
            _ => continue,
        };
        let kb: u64 = rest.trim().trim_end_matches("kB").trim().parse().ok()?;
        *slot = Some(kb.checked_mul(1024)?);
        if total.is_some() && available.is_some() {
            break;
        }
    }
    let (total, available) = (total?, available?);
    if total == 0 {
        return None;
    }
    Some((total.saturating_sub(available), total))
}

/// 这个路径所在文件系统的（已用，总共）字节数。路径不存在时往上找存在的那一级。
fn disk_usage(path: &Path) -> Option<(u64, u64)> {
    let mut dir = if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    };
    while !dir.exists() {
        dir = match dir.parent() {
            // 当前目录都不在了（被删了）就不量了。
            Some(p) if p.as_os_str().is_empty() && dir != Path::new(".") => Path::new("."),
            Some(p) => p,
            None => return None,
        };
    }
    fs_usage(dir)
}

#[cfg(unix)]
fn fs_usage(dir: &Path) -> Option<(u64, u64)> {
    let st = nix::sys::statvfs::statvfs(dir).ok()?;
    #[allow(clippy::useless_conversion)] // 各平台的字段类型不一样
    let frsize = u64::from(st.fragment_size());
    #[allow(clippy::useless_conversion)]
    let (blocks, free) = (u64::from(st.blocks()), u64::from(st.blocks_free()));
    let total = blocks.checked_mul(frsize)?;
    let used = blocks.saturating_sub(free).checked_mul(frsize)?;
    (total > 0).then_some((used.min(total), total))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAT_A: &str = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 50 0 25 400 25 0 0 0 0 0\nintr 1\n";
    const STAT_B: &str = "cpu  160 0 70 900 70 0 0 0 0 0\ncpu0 80 0 35 450 35 0 0 0 0 0\nintr 2\n";

    #[test]
    fn cpu_percent_comes_from_two_samples() {
        let a = cpu_counters(STAT_A).unwrap();
        let b = cpu_counters(STAT_B).unwrap();
        assert_eq!(a, (1000, 850));
        assert_eq!(b, (1200, 970));
        // 两次之间总计 200，空闲 120，忙 80 → 40%。
        assert_eq!(cpu_busy_percent(a, b), Some(40));
        assert_eq!(cpu_busy_percent(a, a), None);
        assert_eq!(cpu_busy_percent(b, a), None);
        assert_eq!(cpu_counters("intr 1\n"), None);
        assert_eq!(cpu_counters("cpu  x y z\n"), None);
    }

    #[test]
    fn memory_is_total_minus_available() {
        let meminfo = "MemTotal:       16000000 kB\nMemFree:         1000000 kB\nMemAvailable:    4000000 kB\n";
        assert_eq!(mem_usage(meminfo), Some((12_000_000 * 1024, 16_000_000 * 1024)));
        assert_eq!(mem_usage("MemTotal: 100 kB\n"), None);
        assert_eq!(mem_usage("MemTotal: 0 kB\nMemAvailable: 0 kB\n"), None);
    }

    #[test]
    fn disk_usage_walks_up_to_an_existing_dir() {
        let dir = std::env::temp_dir().join("ip-host-status-missing").join("a").join("b");
        let (used, total) = disk_usage(&dir).unwrap();
        assert!(total > 0 && used <= total);
        assert!(disk_usage(Path::new("")).is_some());
    }

    #[test]
    fn sampler_has_cpu_from_the_second_sample_on_linux() {
        let mut s = Sampler::new(std::env::temp_dir());
        let first = s.sample(1);
        assert_eq!(first.at_ms, 1);
        assert!(first.cpu_percent.is_none());
        assert!(first.disk_total_bytes.is_some());
        let second = s.sample(2);
        if cfg!(target_os = "linux") {
            assert!(second.mem_total_bytes.is_some());
            // 两次之间计数可能还没走，没有也行；有的话在 0 到 100 之间。
            assert!(second.cpu_percent.is_none_or(|c| c <= 100));
        }
    }

    #[test]
    fn sanitized_drops_impossible_numbers_and_restamps() {
        let s = HostStatus {
            at_ms: 5,
            cpu_percent: Some(130),
            cpus: Some(0),
            mem_used_bytes: Some(10),
            mem_total_bytes: Some(5),
            disk_used_bytes: Some(1),
            disk_total_bytes: Some(2),
        }
        .sanitized(99);
        assert_eq!(
            s,
            HostStatus {
                at_ms: 99,
                cpu_percent: None,
                cpus: None,
                mem_used_bytes: None,
                mem_total_bytes: None,
                disk_used_bytes: Some(1),
                disk_total_bytes: Some(2),
            }
        );
        let half = HostStatus {
            mem_used_bytes: Some(1),
            ..HostStatus::default()
        }
        .sanitized(1);
        assert_eq!(half.mem_used_bytes, None);
    }
}

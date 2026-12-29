//! 只读系统计数器。Win32 的指针操作限定在本模块。
#![allow(unsafe_code)]

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{GetActiveProcessorGroupCount, GetSystemTimes};

fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

pub(super) fn read_cpu() -> Option<(u64, u64)> {
    // 多处理器组时 GetSystemTimes 只报调用线程所在组，不把一组的值冒充整机。
    // SAFETY: 无参数，仅读系统信息。
    if unsafe { GetActiveProcessorGroupCount() } != 1 {
        return None;
    }
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: 三个独立且可写的 FILETIME，调用期间都有效。
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return None;
    }
    // kernel 已含 idle。
    Some((ticks(kernel).checked_add(ticks(user))?, ticks(idle)))
}

fn usage(total: u64, available: u64) -> Option<(u64, u64)> {
    (total > 0).then_some((total.checked_sub(available)?, total))
}

pub(super) fn read_memory() -> Option<(u64, u64)> {
    let mut info = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: 结构可写，dwLength 与实际大小一致。
    if unsafe { GlobalMemoryStatusEx(&mut info) } == 0 {
        return None;
    }
    usage(info.ullTotalPhys, info.ullAvailPhys)
}

pub(super) fn fs_usage(dir: &Path) -> Option<(u64, u64)> {
    let mut path: Vec<u16> = dir.as_os_str().encode_wide().collect();
    if path.contains(&0) {
        return None;
    }
    // UNC 共享根目录也需要尾部的反斜杠。
    if !path.ends_with(&[u16::from(b'\\')]) && !path.ends_with(&[u16::from(b'/')]) {
        path.push(u16::from(b'\\'));
    }
    path.push(0);
    let (mut free, mut total) = (0, 0);
    // SAFETY: path 是 NUL 结尾的 UTF-16；两个输出指针可写。按用户配额取同一口径的总量和可用量。
    if unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, &mut total, ptr::null_mut()) } == 0 {
        return None;
    }
    usage(total, free)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host_status::Sampler;

    #[test]
    fn counters_and_capacities_keep_all_64_bits() {
        assert_eq!(
            ticks(FILETIME {
                dwHighDateTime: 3,
                dwLowDateTime: 7
            }),
            (3_u64 << 32) + 7
        );
        assert_eq!(usage(1 << 40, 1 << 39), Some((1 << 39, 1 << 40)));
        assert_eq!(usage(0, 0), None);
        assert_eq!(usage(10, 11), None);
        assert_eq!(usage(10, 0), Some((10, 10)));
        assert!(fs_usage(Path::new(".\0unused")).is_none());
    }

    #[test]
    fn windows_samples_real_memory_cpu_and_data_volume() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("中文 数据目录");
        std::fs::create_dir(&dir).unwrap();
        let mut sampler = Sampler::new(dir.join("还未创建"));
        let first = sampler.sample(1);
        assert!(first.cpu_percent.is_none());
        let (used, total) = (first.mem_used_bytes.unwrap(), first.mem_total_bytes.unwrap());
        assert!(total > 0 && used <= total);
        assert_eq!(first.disk_total_bytes, Some(fs_usage(&dir).unwrap().1));
        assert!(first.disk_used_bytes.unwrap() <= first.disk_total_bytes.unwrap());
        // SAFETY: 无参数。多组机器按约定不报告局部 CPU 值。
        if unsafe { GetActiveProcessorGroupCount() } == 1 {
            std::thread::sleep(std::time::Duration::from_millis(150));
            let second = sampler.sample(2);
            assert!(second.cpu_percent.is_some_and(|cpu| cpu <= 100), "{second:?}");
        }
    }
}

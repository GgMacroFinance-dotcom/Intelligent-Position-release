//! macOS 的只读系统计数器（Mach `host_statistics` / `host_statistics64` 与 `sysctlbyname`）。
//! FFI 与指针操作限定在本模块。
#![allow(unsafe_code)]

use std::ffi::{c_char, c_int, c_void};
use std::ptr;

const KERN_SUCCESS: c_int = 0;
const HOST_CPU_LOAD_INFO: c_int = 3;
const HOST_CPU_LOAD_INFO_COUNT: u32 = 4;
const HOST_VM_INFO64: c_int = 4;

/// 与 `<mach/vm_statistics.h>` 中的 `vm_statistics64_data_t` 一致（152 字节，38 个 `integer_t`）。
#[repr(C)]
#[derive(Default)]
#[allow(dead_code)]
struct VmStatistics64 {
    free_count: u32,
    active_count: u32,
    inactive_count: u32,
    wire_count: u32,
    zero_fill_count: u64,
    reactivations: u64,
    pageins: u64,
    pageouts: u64,
    faults: u64,
    cow_faults: u64,
    lookups: u64,
    hits: u64,
    purges: u64,
    purgeable_count: u32,
    speculative_count: u32,
    decompressions: u64,
    compressions: u64,
    swapins: u64,
    swapouts: u64,
    compressor_page_count: u32,
    throttled_count: u32,
    external_page_count: u32,
    internal_page_count: u32,
    total_uncompressed_pages_in_compressor: u64,
}

const HOST_VM_INFO64_COUNT: u32 = (size_of::<VmStatistics64>() / size_of::<u32>()) as u32;

unsafe extern "C" {
    static mach_task_self_: u32;
    fn mach_host_self() -> u32;
    fn mach_port_deallocate(task: u32, name: u32) -> c_int;
    fn host_statistics(host: u32, flavor: c_int, host_info_out: *mut i32, host_info_out_cnt: *mut u32) -> c_int;
    fn host_statistics64(host: u32, flavor: c_int, host_info_out: *mut i32, host_info_out_cnt: *mut u32) -> c_int;
    fn host_page_size(host: u32, out_page_size: *mut usize) -> c_int;
    fn sysctlbyname(
        name: *const c_char,
        oldp: *mut c_void,
        oldlenp: *mut usize,
        newp: *mut c_void,
        newlen: usize,
    ) -> c_int;
}

/// 持有一次 `mach_host_self()` 的发送权，离开作用域时释放，避免长期采样泄漏 Mach 端口引用。
struct HostPort(u32);

impl HostPort {
    fn open() -> Self {
        // SAFETY: 无参数，仅返回当前主机的 Mach 端口。
        Self(unsafe { mach_host_self() })
    }
}

impl Drop for HostPort {
    fn drop(&mut self) {
        // SAFETY: `self.0` 来自 `mach_host_self()`，`mach_task_self_` 是进程自身的有效任务端口。
        unsafe {
            let _ = mach_port_deallocate(mach_task_self_, self.0);
        }
    }
}

/// 整机 CPU 累计计数（总计，空闲）：`[user, system, idle, nice]`。
pub(super) fn read_cpu() -> Option<(u64, u64)> {
    let host = HostPort::open();
    let mut ticks = [0u32; 4];
    let mut count = HOST_CPU_LOAD_INFO_COUNT;
    // SAFETY: `ticks` 长度与 `HOST_CPU_LOAD_INFO_COUNT` 一致，调用期间有效且可写。
    let kr = unsafe { host_statistics(host.0, HOST_CPU_LOAD_INFO, ticks.as_mut_ptr().cast::<i32>(), &mut count) };
    if kr != KERN_SUCCESS || count < HOST_CPU_LOAD_INFO_COUNT {
        return None;
    }
    cpu_from_ticks(ticks)
}

fn cpu_from_ticks(ticks: [u32; 4]) -> Option<(u64, u64)> {
    let total = u64::from(ticks[0])
        .checked_add(u64::from(ticks[1]))?
        .checked_add(u64::from(ticks[2]))?
        .checked_add(u64::from(ticks[3]))?;
    Some((total, u64::from(ticks[2])))
}

/// 物理内存（已用，总共）字节数。口径与活动监视器一致：`(internal - purgeable) + wired + compressed`。
pub(super) fn read_memory() -> Option<(u64, u64)> {
    let mut total: u64 = 0;
    let mut len = size_of::<u64>();
    // SAFETY: 名称以 NUL 结尾，`total` 与 `len` 匹配且可写，不传写入值。
    let rc = unsafe {
        sysctlbyname(
            c"hw.memsize".as_ptr(),
            ptr::from_mut(&mut total).cast::<c_void>(),
            &mut len,
            ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || len != size_of::<u64>() || total == 0 {
        return None;
    }

    let host = HostPort::open();
    let mut page_size: usize = 0;
    // SAFETY: `page_size` 可写。
    if unsafe { host_page_size(host.0, &mut page_size) } != KERN_SUCCESS || page_size == 0 {
        return None;
    }

    let mut vm = VmStatistics64::default();
    let mut count = HOST_VM_INFO64_COUNT;
    // SAFETY: `vm` 大小与 `HOST_VM_INFO64_COUNT` 一致，调用期间有效且可写。
    let kr = unsafe { host_statistics64(host.0, HOST_VM_INFO64, ptr::from_mut(&mut vm).cast::<i32>(), &mut count) };
    if kr != KERN_SUCCESS || count < HOST_VM_INFO64_COUNT {
        return None;
    }
    memory_from_vm(&vm, page_size as u64, total)
}

fn memory_from_vm(vm: &VmStatistics64, page_size: u64, total: u64) -> Option<(u64, u64)> {
    if total == 0 || page_size == 0 {
        return None;
    }
    let app_pages = u64::from(vm.internal_page_count.saturating_sub(vm.purgeable_count));
    let used_pages = app_pages
        .saturating_add(u64::from(vm.wire_count))
        .saturating_add(u64::from(vm.compressor_page_count));
    let used = used_pages.saturating_mul(page_size).min(total);
    Some((used, total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host_status::Sampler;

    #[test]
    fn vm_struct_matches_mach_size_and_math() {
        assert_eq!(size_of::<VmStatistics64>(), 152);
        assert_eq!(HOST_VM_INFO64_COUNT, 38);
        assert_eq!(cpu_from_ticks([100, 50, 800, 50]), Some((1000, 800)));
        let vm = VmStatistics64 {
            internal_page_count: 500,
            purgeable_count: 100,
            wire_count: 200,
            compressor_page_count: 50,
            ..Default::default()
        };
        assert_eq!(memory_from_vm(&vm, 4096, 16 << 30), Some((650 * 4096, 16 << 30)));
    }

    #[test]
    fn macos_samples_real_memory_cpu_and_disk() {
        let mut sampler = Sampler::new(std::env::temp_dir());
        let first = sampler.sample(1);
        assert!(first.cpu_percent.is_none());
        let (used, total) = (first.mem_used_bytes.unwrap(), first.mem_total_bytes.unwrap());
        assert!(total > 0 && used <= total);
        assert!(first.disk_total_bytes.unwrap() > 0);
        std::thread::sleep(std::time::Duration::from_millis(100));
        let second = sampler.sample(2);
        assert!(second.cpu_percent.is_none_or(|cpu| cpu <= 100), "{second:?}");
    }
}

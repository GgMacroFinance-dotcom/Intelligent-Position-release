//! 测试用：把一个空目录原地变成 junction，再变回来。标准库建 junction 的函数还没稳定。
#![allow(unsafe_code)]

use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_WRITE_ATTRIBUTES,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{FSCTL_DELETE_REPARSE_POINT, FSCTL_SET_REPARSE_POINT};
use windows_sys::Win32::System::SystemServices::IO_REPARSE_TAG_MOUNT_POINT;

/// 新建一个指向 `target` 的 junction。`target` 可以不存在。
pub(super) fn create(link: &Path, target: &Path) {
    std::fs::create_dir(link).unwrap();
    set(link, target);
}

pub(super) fn set(dir: &Path, target: &Path) {
    try_set(dir, target).unwrap();
}

pub(super) fn clear(dir: &Path) {
    try_clear(dir).unwrap();
}

pub(super) fn try_set(dir: &Path, target: &Path) -> io::Result<()> {
    let print: Vec<u16> = target.to_str().unwrap().encode_utf16().collect();
    let substitute: Vec<u16> = r"\??\".encode_utf16().chain(print.iter().copied()).collect();
    let (sub_len, print_len) = (substitute.len() as u16 * 2, print.len() as u16 * 2);
    // 两个名字各跟一个 0。
    let mut path = substitute;
    path.push(0);
    path.extend(print);
    path.push(0);
    // REPARSE_DATA_BUFFER 里 MountPointReparseBuffer 的四个偏移和长度，再接名字。
    let mut data = Vec::new();
    for n in [0, sub_len, sub_len + 2, print_len] {
        data.extend(n.to_le_bytes());
    }
    data.extend(path.iter().flat_map(|c| c.to_le_bytes()));
    control(dir, FSCTL_SET_REPARSE_POINT, &data)
}

pub(super) fn try_clear(dir: &Path) -> io::Result<()> {
    control(dir, FSCTL_DELETE_REPARSE_POINT, &[])
}

fn control(dir: &Path, code: u32, data: &[u8]) -> io::Result<()> {
    let dir = std::fs::OpenOptions::new()
        .access_mode(FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir)?;
    let mut buf = IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes().to_vec();
    buf.extend((data.len() as u16).to_le_bytes());
    buf.extend([0; 2]);
    buf.extend(data);
    let mut returned = 0;
    // SAFETY: 输入缓冲区有效、长度如实传入，没有输出缓冲区，同步句柄。
    let ok = unsafe {
        DeviceIoControl(
            dir.as_raw_handle(),
            code,
            buf.as_ptr().cast(),
            buf.len() as u32,
            ptr::null_mut(),
            0,
            &mut returned,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

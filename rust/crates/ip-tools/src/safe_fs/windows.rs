//! Windows 上的实现：从工作目录的句柄出发，用 `NtCreateFile` 一次打开一个名字（docs/ip/desktop.md 6.1）。
//!
//! `NtCreateFile` 的 `RootDirectory` 参数相当于 Unix 的 `openat`：名字相对于一个打开着的目录解析，不经过
//! 盘符、当前目录和 Win32 的路径改写。Win32 的 `CreateFileW` 没有这个参数，只能按完整路径打开。
//! 标准库的 `remove_dir_all` 为了同样的理由（CVE-2022-21658）也用 NT 接口相对目录句柄打开；`std::fs::Dir`
//! 还没稳定，而且默认跟随链接，用不了。
//!
//! 每一级都做三件事：
//! 1. 名字先过 `paths::windows_name_problem`，挡住盘符、`文件:流`、设备名和分隔符，一次只可能解析一个名字；
//! 2. 打开时带 `OBJ_DONT_REPARSE`（路过任何重解析点就失败）和 `FILE_OPEN_REPARSE_POINT`（最后一级是重解析点时
//!    打开它自己，不跟过去）；
//! 3. 打开后**从句柄**读属性，是重解析点就拒绝。检查的就是打开的那个东西，中间换不掉。
//!
//! 符号链接、junction、挂载点都是重解析点，指向工作目录里面的也不跟，和 Unix 逐级打开那条路一样。
//! OneDrive 没下载的文件之类也是重解析点，同样打不开；桌面版的数据目录不在 OneDrive 里。
//!
//! 目录在打开、检查之后，还能被原地改成 junction（对象没换，只是加了重解析数据）。这时再从旧句柄往下开，
//! 要么仍在原来的目录里，要么因为 `OBJ_DONT_REPARSE` 失败，不会跟过去。`windows_tests.rs` 里有这一条。
//!
//! 硬链接和 Unix 上一样不挡：它和原文件是同一个文件，没有“指向外面”可言。

use std::fs::File;
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path};

use windows_sys::Wdk::Storage::FileSystem::{FILE_DIRECTORY_FILE, FILE_OPEN, FILE_OPEN_IF};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_GENERIC_READ,
    FILE_GENERIC_WRITE, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, SYNCHRONIZE,
};

use super::{Access, Listing, OpenError};
use crate::paths::windows_name_problem;

/// 往下打开、列目录、读属性要的权限。不要写权限：在里面新建东西查的是目录自己的 ACL，不看这个句柄。
const DIR_ACCESS: u32 = FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | SYNCHRONIZE;

/// 解析的起点：工作目录的句柄。
pub(crate) struct Root {
    dir: File,
}

/// 打开工作目录本身。工作目录的路径由 harness 决定，员工改不了它的上级目录，所以这里按路径打开。
/// `_allow_openat2` 只对 Linux 有意义。
pub(crate) fn open_root(workspace: &Path, _allow_openat2: bool) -> Result<Root, OpenError> {
    let dir = std::fs::OpenOptions::new()
        .access_mode(DIR_ACCESS)
        // 不带这个标志 CreateFileW 打不开目录。
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(workspace)?;
    if !dir.metadata()?.is_dir() {
        return Err(io::Error::from(io::ErrorKind::NotADirectory).into());
    }
    Ok(Root { dir })
}

/// 打开工作目录里的一个文件。
pub(crate) fn open_file(root: &Root, rel: &Path, access: Access) -> Result<File, OpenError> {
    let names = names(rel)?;
    let Some((last, dirs)) = names.split_last() else {
        return Err(io::Error::from(io::ErrorKind::IsADirectory).into());
    };
    let parent = walk(root, dirs)?;
    let (rights, disposition) = match access {
        Access::Read => (FILE_GENERIC_READ, FILE_OPEN),
        // 不用会清空文件的 FILE_OVERWRITE_IF：那样在检查是不是重解析点之前就已经动了它。检查过再从句柄清空。
        Access::Replace => (FILE_GENERIC_WRITE | FILE_READ_ATTRIBUTES, FILE_OPEN_IF),
        Access::Edit => (FILE_GENERIC_READ | FILE_GENERIC_WRITE, FILE_OPEN),
    };
    let file = open_one(&parent, last, rights, disposition, 0)?;
    if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0 {
        return Err(io::Error::from(io::ErrorKind::IsADirectory).into());
    }
    if access == Access::Replace {
        file.set_len(0)?;
    }
    Ok(file)
}

/// 建好 `rel` 这一串目录（已存在的跳过）。手里一直握着上一级的句柄往下走，所以不会在工作目录外面建目录。
pub(crate) fn create_dirs(root: &Root, rel: &Path) -> Result<(), OpenError> {
    let mut dir = root.dir.try_clone()?;
    for name in names(rel)? {
        dir = match open_dir(&dir, name) {
            Err(OpenError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
                // 建和打开是同一步。别人抢先建了同名目录就打开它；抢先建的是链接时由 `open_one` 拒绝。
                open_one(&dir, name, DIR_ACCESS, FILE_OPEN_IF, FILE_DIRECTORY_FILE)?
            }
            result => result?,
        };
    }
    Ok(())
}

/// 列出一个目录，最多 `max` 项。
pub(crate) fn list(root: &Root, rel: &Path, max: usize) -> Result<Listing, OpenError> {
    let dir = walk(root, &names(rel)?)?;
    let mut listing = Listing {
        entries: Vec::new(),
        more: 0,
    };
    let mut buf = nt::DirBuffer::new();
    let mut restart = true;
    while buf.fill(&dir, restart)? {
        restart = false;
        for (name, attributes) in buf.entries() {
            if name == "." || name == ".." {
                continue;
            }
            if listing.entries.len() >= max {
                listing.more += 1;
                continue;
            }
            // 指向目录的符号链接和 junction 也带目录属性，和 Unix 上一样不算目录。
            let is_dir =
                attributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) == FILE_ATTRIBUTE_DIRECTORY;
            listing.entries.push((name, is_dir));
        }
    }
    Ok(listing)
}

/// 拆成一个个名字，每个都检查过。所有打开都从这里拿名字。
fn names(rel: &Path) -> Result<Vec<&str>, OpenError> {
    rel.components()
        .map(|c| {
            let Component::Normal(name) = c else {
                return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
            };
            let name = name.to_str().ok_or(OpenError::Name("不是合法的 Unicode"))?;
            match windows_name_problem(name) {
                Some(why) => Err(OpenError::Name(why)),
                None => Ok(name),
            }
        })
        .collect()
}

/// 从工作目录逐级打开目录，返回最后一级。
fn walk(root: &Root, dirs: &[&str]) -> Result<File, OpenError> {
    let mut dir = root.dir.try_clone()?;
    for name in dirs {
        dir = open_dir(&dir, name)?;
    }
    Ok(dir)
}

pub(super) fn open_dir(parent: &File, name: &str) -> Result<File, OpenError> {
    let dir = open_one(parent, name, DIR_ACCESS, FILE_OPEN, 0)?;
    if dir.metadata()?.file_attributes() & FILE_ATTRIBUTE_DIRECTORY == 0 {
        return Err(io::Error::from(io::ErrorKind::NotADirectory).into());
    }
    Ok(dir)
}

/// 在 `parent` 里打开一个名字，是重解析点就拒绝。
fn open_one(parent: &File, name: &str, access: u32, disposition: u32, options: u32) -> Result<File, OpenError> {
    let file = nt::create_relative(parent, name, access, disposition, options)?;
    if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(OpenError::Link);
    }
    Ok(file)
}

impl From<io::Error> for OpenError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// 两个系统调用的封装。`unsafe` 只在这个模块里：标准库没有相对目录句柄打开、从句柄列目录的稳定接口。
#[allow(unsafe_code)]
mod nt {
    use std::fs::File;
    use std::io;
    use std::mem::offset_of;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::ptr;

    use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
    use windows_sys::Wdk::Storage::FileSystem::{FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile};
    use windows_sys::Win32::Foundation::{
        ERROR_DELETE_PENDING, ERROR_NO_MORE_FILES, HANDLE, OBJ_CASE_INSENSITIVE, OBJ_DONT_REPARSE,
        RtlNtStatusToDosError, STATUS_DELETE_PENDING, STATUS_REPARSE_POINT_ENCOUNTERED, UNICODE_STRING,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_NORMAL, FILE_FULL_DIR_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        FileFullDirectoryInfo, FileFullDirectoryRestartInfo, GetFileInformationByHandleEx,
    };
    use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

    use crate::safe_fs::OpenError;

    /// 在目录 `parent` 里打开（或按 `disposition` 新建）`name`，不跟随重解析点。
    /// `access` 要包含 `SYNCHRONIZE`，同步读写靠它。
    pub(super) fn create_relative(
        parent: &File,
        name: &str,
        access: u32,
        disposition: u32,
        options: u32,
    ) -> Result<File, OpenError> {
        let wide: Vec<u16> = name.encode_utf16().collect();
        let bytes = u16::try_from(wide.len() * 2).map_err(|_| OpenError::Name("太长"))?;
        let object_name = UNICODE_STRING {
            Length: bytes,
            MaximumLength: bytes,
            Buffer: wide.as_ptr().cast_mut(),
        };
        let attributes = OBJECT_ATTRIBUTES {
            Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
            RootDirectory: parent.as_raw_handle(),
            ObjectName: &object_name,
            Attributes: OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE,
            SecurityDescriptor: ptr::null(),
            SecurityQualityOfService: ptr::null(),
        };
        let mut handle: HANDLE = ptr::null_mut();
        let mut io_status = IO_STATUS_BLOCK::default();
        // SAFETY: 所有指针都指向本函数里的局部变量，调用期间一直有效；`object_name` 的长度就是 `wide` 的字节数，
        // 内核只读不写。`parent` 借用着，句柄不会在调用中被关掉。同步句柄，返回后内核不再碰 `io_status`。
        let status = unsafe {
            NtCreateFile(
                &mut handle,
                access,
                &attributes,
                &mut io_status,
                ptr::null(),
                FILE_ATTRIBUTE_NORMAL,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                disposition,
                options | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT,
                ptr::null(),
                0,
            )
        };
        match status {
            0.. => {
                // SAFETY: 调用成功，`handle` 是刚打开的、只有这里持有的有效句柄。
                Ok(unsafe { File::from_raw_handle(handle) })
            }
            STATUS_REPARSE_POINT_ENCOUNTERED => Err(OpenError::Link),
            // 默认会翻译成“拒绝访问”，看不出是文件正在被删。
            STATUS_DELETE_PENDING => Err(io::Error::from_raw_os_error(ERROR_DELETE_PENDING as i32).into()),
            status => {
                // SAFETY: 纯粹的错误码换算，没有指针参数。
                let code = unsafe { RtlNtStatusToDosError(status) };
                Err(io::Error::from_raw_os_error(code as i32).into())
            }
        }
    }

    /// 列目录用的缓冲区，装着一批 `FILE_FULL_DIR_INFO`。用 `u64` 存，满足它的对齐要求。
    pub(super) struct DirBuffer(Box<[u64]>);

    impl DirBuffer {
        const WORDS: usize = 8 * 1024;

        pub(super) fn new() -> Self {
            Self(vec![0; Self::WORDS].into())
        }

        /// 读下一批，读完了返回 false。`restart` 为 true 时从头开始。
        pub(super) fn fill(&mut self, dir: &File, restart: bool) -> io::Result<bool> {
            let class = if restart {
                FileFullDirectoryRestartInfo
            } else {
                FileFullDirectoryInfo
            };
            self.0.fill(0);
            // SAFETY: 缓冲区可写、按 8 字节对齐，长度如实传入，系统最多写这么多字节。
            let ok = unsafe {
                GetFileInformationByHandleEx(
                    dir.as_raw_handle(),
                    class,
                    self.0.as_mut_ptr().cast(),
                    size_of_val(&*self.0) as u32,
                )
            };
            if ok != 0 {
                return Ok(true);
            }
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
                Ok(false)
            } else {
                Err(e)
            }
        }

        /// 这一批里每一项的名字和属性。按偏移量从字节里取，越界就停，不解引用系统给的指针。
        pub(super) fn entries(&self) -> Vec<(String, u32)> {
            // SAFETY: 同一块已初始化的内存，按字节看，长度相同；`u8` 没有对齐要求。
            let bytes = unsafe { std::slice::from_raw_parts(self.0.as_ptr().cast::<u8>(), size_of_val(&*self.0)) };
            let u32_at = |at: usize| {
                let b = bytes.get(at..at + 4)?;
                Some(u32::from_ne_bytes(b.try_into().ok()?))
            };
            let mut out = Vec::new();
            let mut at = 0usize;
            loop {
                let entry = || {
                    let attributes = u32_at(at + offset_of!(FILE_FULL_DIR_INFO, FileAttributes))?;
                    let len = u32_at(at + offset_of!(FILE_FULL_DIR_INFO, FileNameLength))? as usize;
                    let start = at + offset_of!(FILE_FULL_DIR_INFO, FileName);
                    let wide: Vec<u16> = bytes
                        .get(start..start + len)?
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| u16::from_ne_bytes(*c))
                        .collect();
                    Some((String::from_utf16_lossy(&wide), attributes))
                };
                let Some(found) = entry() else { break };
                out.push(found);
                match u32_at(at + offset_of!(FILE_FULL_DIR_INFO, NextEntryOffset)) {
                    None | Some(0) => break,
                    Some(next) => at += next as usize,
                }
            }
            out
        }
    }
}

#[cfg(test)]
#[path = "windows_junction.rs"]
mod junction;
#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;

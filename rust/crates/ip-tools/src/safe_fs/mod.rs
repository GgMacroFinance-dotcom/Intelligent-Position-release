//! 在工作目录里打开文件和目录：边界检查和打开是同一步，不留符号链接竞态的窗口（#66）。
//!
//! 以前先把路径 canonicalize 检查一遍，再按路径打开。两步之间要是有别的进程（比如员工自己在 shell 里
//! 起的后台命令）把某一级目录换成指向外部的符号链接，打开时就会跟着链接跑到工作目录外面。文件工具
//! 在 harness 进程里执行，不在沙箱里，能读写服务账号能碰到的任何文件，所以这里是唯一的防线。
//!
//! 现在一律从打开着的工作目录（Unix 上是文件描述符，Windows 上是句柄）出发往下开，做法见 `unix`、`windows`。
//! 打开之后的读、写、改都通过拿到的文件进行，路径之后再被换掉也影响不到它。
//! 这里全是同步系统调用，调用方要放到 `spawn_blocking` 里。
//!
//! 两个平台的实现导出同样的四个函数：`open_root`、`open_file`、`create_dirs`、`list`。
//! `rel` 都已由 `paths::relative` 清理过，只含普通路径段；空表示工作目录本身。

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub(crate) use unix::{Root, create_dirs, list, open_file, open_root};
#[cfg(windows)]
pub(crate) use windows::{Root, create_dirs, list, open_file, open_root};

/// 打开文件要做什么。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Access {
    /// 只读，文件必须已存在。
    Read,
    /// 只写，不存在就新建，已存在就清空。
    Replace,
    /// 读写，文件必须已存在，内容不动。
    Edit,
}

#[derive(Debug)]
pub(crate) enum OpenError {
    /// 路径要离开工作目录。只有 Linux 的 `openat2` 会这样报，逐级打开时碰到的是 `Link`。
    #[cfg_attr(windows, allow(dead_code))]
    Escapes,
    /// 碰上了不能跟随的符号链接（Windows 上是任何重解析点）。
    Link,
    /// Windows 上不能用的文件名，附原因。
    #[cfg(windows)]
    Name(&'static str),
    Io(std::io::Error),
}

/// 一个目录的内容，顺序不定。
pub(crate) struct Listing {
    /// 名字，和它是不是目录。指向目录的链接不算目录。
    pub entries: Vec<(String, bool)>,
    /// 超过上限、没放进 `entries` 的项数。
    pub more: usize,
}

//! 起一条命令，并且能把它和它起的所有子进程一起结束。
//!
//! Unix 上靠进程组（命令自己设 `process_group(0)`，见 `sandbox`）。Windows 没有进程组，用 Job Object：
//! 子进程起的进程自动进同一个 job，`TerminateJobObject` 一次全部结束。job 设了 `KILL_ON_JOB_CLOSE`，
//! 最后一个句柄关掉时里面的进程也一起结束，所以这一轮被叫停、内核自己退出甚至崩溃，都不会留下孤儿进程。

use std::io;

use tokio::process::{Child, Command};

#[cfg(unix)]
pub(crate) struct ProcessTree(Option<nix::unistd::Pid>);

#[cfg(unix)]
impl ProcessTree {
    /// `cmd` 要已经设成单独的进程组，组号就是它的 pid。
    pub(crate) fn spawn(cmd: &mut Command) -> io::Result<(Child, Self)> {
        let child = cmd.spawn()?;
        let pid = child.id().and_then(|p| i32::try_from(p).ok());
        Ok((child, Self(pid.map(nix::unistd::Pid::from_raw))))
    }

    /// 整组杀掉。组已不存在时返回 ESRCH，忽略。
    pub(crate) fn kill(&self) {
        if let Some(pid) = self.0 {
            let _ = nix::sys::signal::killpg(pid, nix::sys::signal::Signal::SIGKILL);
        }
    }
}

#[cfg(windows)]
/// 持有子进程所属的 Job Object。必须保留到子进程结束，提前释放会终止整棵进程树。
pub struct ProcessTree(windows::Job);

#[cfg(windows)]
impl ProcessTree {
    /// 先挂起着起进程，放进 job 之后再让它跑，否则它可能抢在前面起了 job 之外的子进程。
    /// 哪一步不成都不让它跑。
    pub(crate) fn spawn(cmd: &mut Command) -> io::Result<(Child, Self)> {
        Self::spawn_in_job(cmd, None)
    }

    /// 在执行第一条指令之前限制每个进程能提交的内存。设置失败就不启动。
    pub fn spawn_with_memory_limit(cmd: &mut Command, bytes: usize) -> io::Result<(Child, Self)> {
        if bytes == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "进程内存上限不能为零"));
        }
        Self::spawn_in_job(cmd, Some(bytes))
    }

    fn spawn_in_job(cmd: &mut Command, memory_limit: Option<usize>) -> io::Result<(Child, Self)> {
        let job = windows::Job::new(memory_limit)?;
        cmd.creation_flags(windows::CREATE_FLAGS);
        let mut child = cmd.spawn()?;
        if let Err(e) = job.adopt(&child) {
            let _ = child.start_kill();
            return Err(e);
        }
        Ok((child, Self(job)))
    }

    pub(crate) fn kill(&self) {
        self.0.terminate();
    }
}

/// 系统调用的封装，`unsafe` 只在这个模块里：标准库没有 Job Object，也不给进程主线程的句柄。
#[cfg(windows)]
#[allow(unsafe_code)]
mod windows {
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr;

    use tokio::process::Child;
    use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
    };

    /// 不弹出控制台窗口；先挂起。
    pub(super) const CREATE_FLAGS: u32 = CREATE_NO_WINDOW | CREATE_SUSPENDED;

    pub(super) struct Job(OwnedHandle);

    /// 空句柄和 `INVALID_HANDLE_VALUE` 都算失败。
    fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: 句柄有效，刚由系统交给我们，没有别的持有者。
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    fn check(ok: i32) -> io::Result<()> {
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    impl Job {
        pub(super) fn new(memory_limit: Option<usize>) -> io::Result<Self> {
            // SAFETY: 两个参数都可以为空：默认安全属性（句柄不继承）、不起名字。
            let job = owned(unsafe { CreateJobObjectW(ptr::null(), ptr::null()) })?;
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if let Some(bytes) = memory_limit {
                info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_PROCESS_MEMORY;
                info.ProcessMemoryLimit = bytes;
            }
            // SAFETY: `info` 是这一类信息要的结构，长度如实传入，系统只读。
            check(unsafe {
                SetInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    ptr::from_ref(&info).cast(),
                    size_of_val(&info) as u32,
                )
            })?;
            Ok(Self(job))
        }

        /// 把刚挂起着起的子进程放进来，再让它跑。
        pub(super) fn adopt(&self, child: &Child) -> io::Result<()> {
            let (Some(process), Some(pid)) = (child.raw_handle(), child.id()) else {
                return Err(io::Error::other("子进程已经退出"));
            };
            // SAFETY: 两个句柄都借用着，调用期间有效。
            check(unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), process) })?;
            resume(pid)
        }

        pub(super) fn terminate(&self) {
            // SAFETY: 句柄有效。里面已经没有进程时也只是什么都不做。
            unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
        }
    }

    /// 让挂起的进程开始跑：找到属于它的线程（这时只有主线程）恢复。子进程的句柄我们还拿着，pid 不会被重用。
    fn resume(pid: u32) -> io::Result<()> {
        // SAFETY: 没有指针参数。
        let snapshot = owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) })?;
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut resumed = false;
        // SAFETY: `entry` 可写，`dwSize` 已按要求填好。
        let mut more = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) };
        while more != 0 {
            if entry.th32OwnerProcessID == pid {
                // SAFETY: 没有指针参数；失败时返回空，由 `owned` 检查。
                let thread = owned(unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) })?;
                // SAFETY: 句柄有效，带着恢复线程要的权限。
                if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
                    return Err(io::Error::last_os_error());
                }
                resumed = true;
            }
            // SAFETY: 同上。
            more = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) };
        }
        if resumed {
            Ok(())
        } else {
            Err(io::Error::other("找不到子进程的主线程"))
        }
    }
}

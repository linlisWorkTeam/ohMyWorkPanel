//! Own a local invocation through stdout, stderr and child exit. Neither a busy
//! stream nor an early EOF should disable cancellation or a workflow deadline.
use crate::db::AppResult;
use std::{
    process::{ExitStatus, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::{ChildStdout, Command},
    time::sleep,
};

pub(super) async fn cancelled(token: &AtomicBool) {
    while !token.load(Ordering::SeqCst) {
        sleep(Duration::from_millis(25)).await;
    }
}

async fn deadline(limit: Option<u64>) {
    match limit {
        Some(secs) => sleep(Duration::from_secs(secs)).await,
        None => std::future::pending().await,
    }
}

pub(super) async fn collect(mut pipe: impl AsyncRead + Unpin) -> AppResult<Vec<u8>> {
    let mut bytes = Vec::new();
    pipe.read_to_end(&mut bytes)
        .await
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

pub(super) struct Output<T> {
    pub(super) status: ExitStatus,
    pub(super) stdout: T,
    pub(super) stderr: Vec<u8>,
}

/// Web runners already manage their own session, PID namespace and parent
/// lifetime. Only native desktop tools and local curl processes need a tree.
pub(super) async fn run<T>(
    command: &mut Command,
    local: bool,
    timeout_secs: Option<u64>,
    token: &AtomicBool,
    read: impl AsyncFnOnce(ChildStdout) -> AppResult<T>,
) -> AppResult<Option<Output<T>>> {
    run_with_input(command, local, timeout_secs, token, read, None).await
}

pub(super) async fn run_with_input<T>(
    command: &mut Command,
    local: bool,
    timeout_secs: Option<u64>,
    token: &AtomicBool,
    read: impl AsyncFnOnce(ChildStdout) -> AppResult<T>,
    input: Option<&[u8]>,
) -> AppResult<Option<Output<T>>> {
    if token.load(Ordering::SeqCst) {
        return Ok(None);
    }
    let mut tree = if local {
        Some(Tree::prepare(command)?)
    } else {
        None
    };
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command
        .kill_on_drop(true)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("无法启动子进程：{e}"))?;
    if let Some(guard) = &mut tree {
        if let Err(error) = guard.attach(&child) {
            let _ = child.kill().await;
            return Err(format!("无法管理子进程：{error}"));
        }
    }
    let stdout = child.stdout.take().ok_or("无法读取进程输出。")?;
    let stderr = child.stderr.take().ok_or("无法读取进程诊断。")?;
    let stdin = child.stdin.take();
    // Feed the request under the same cancellation and timeout guard as
    // both output pipes. Close stdin as soon as the last byte is sent.
    let write_request = async move {
        if let Some(data) = input {
            let mut pipe = stdin.ok_or("无法写入进程输入。")?;
            pipe.write_all(data).await.map_err(|e| e.to_string())?;
            pipe.shutdown().await.map_err(|e| e.to_string())?;
        }
        Ok::<(), String>(())
    };
    let result = tokio::select! {
        biased;
        _ = cancelled(token) => Ok(None),
        _ = deadline(timeout_secs) => Err("Agent 任务超时，已停止。".to_string()),
        result = async {
            tokio::try_join!(
                read(stdout),
                collect(stderr),
                write_request,
                async { child.wait().await.map_err(|e|e.to_string()) }
            )
        } => match result {
            _ if token.load(Ordering::SeqCst) => Ok(None),
            Ok((stdout,stderr,(),status)) => Ok(Some(Output {status, stdout, stderr})),
            Err(e) => Err(e),
        },
    };
    if matches!(result, Ok(Some(_))) {
        if let Some(tree) = &mut tree {
            tree.armed = false;
        }
    } else {
        // Close descendants' inherited pipes even if the launcher already
        // exited. Reap our direct child before releasing the group slot.
        drop(tree);
        let _ = child.start_kill();
        child
            .wait()
            .await
            .map_err(|e| format!("等待子进程结束失败：{e}"))?;
    }
    result
}

pub(in crate::agents) struct Tree {
    armed: bool,
    #[cfg(target_os = "linux")]
    group: Option<libc::pid_t>,
    #[cfg(windows)]
    job: std::os::windows::io::OwnedHandle,
}

impl Tree {
    pub(in crate::agents) fn prepare(_command: &mut Command) -> AppResult<Self> {
        #[cfg(target_os = "linux")]
        _command.process_group(0);
        #[cfg(windows)]
        let job = {
            use std::os::windows::io::{FromRawHandle, OwnedHandle};
            use windows_sys::Win32::System::JobObjects::CreateJobObjectW;
            // SAFETY: unnamed, private job with default security attributes.
            let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if raw.is_null() {
                return Err(format!(
                    "无法创建进程作业：{}",
                    std::io::Error::last_os_error()
                ));
            }
            // SAFETY: the newly created handle is uniquely owned by this guard.
            unsafe { OwnedHandle::from_raw_handle(raw) }
        };
        Ok(Self {
            armed: true,
            #[cfg(target_os = "linux")]
            group: None,
            #[cfg(windows)]
            job,
        })
    }

    pub(in crate::agents) fn attach(
        &mut self,
        _child: &tokio::process::Child,
    ) -> std::io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            self.group = _child.id().map(|id| id as libc::pid_t);
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
            let process = _child
                .raw_handle()
                .ok_or_else(|| std::io::Error::other("进程句柄不可用。"))?;
            // SAFETY: both handles remain live throughout the call. Attach
            // immediately after spawn, before yielding to the executor.
            if unsafe { AssignProcessToJobObject(self.job.as_raw_handle(), process) } == 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        Ok(())
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        #[cfg(target_os = "linux")]
        if let Some(group) = self.group {
            // SAFETY: process_group(0) made this child the group leader.
            unsafe {
                libc::killpg(group, libc::SIGKILL);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::System::JobObjects::TerminateJobObject;
            // SAFETY: the private job belongs solely to this invocation.
            unsafe {
                TerminateJobObject(self.job.as_raw_handle(), 1);
            }
        }
    }
}

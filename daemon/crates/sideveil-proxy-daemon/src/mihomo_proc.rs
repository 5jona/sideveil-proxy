//! Zero-polling `pidfd` supervision for the managed `mihomo` child process.
//! Guarantees `PR_SET_PDEATHSIG(SIGTERM)` on spawn and notifies the controller
//! within milliseconds if `mihomo` exits unexpectedly.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::unix::AsyncFd;
use tokio::process::{Child, Command};
use tokio::sync::oneshot;

#[derive(Debug)]
struct PidFd {
    inner: AsyncFd<OwnedFd>,
}

impl PidFd {
    fn open(pid: u32) -> io::Result<Self> {
        let raw = open_pidfd_syscall(pid)?;
        // SAFETY: `pidfd_open` returned a valid owned file descriptor on success.
        #[allow(unsafe_code)]
        let owned = unsafe { OwnedFd::from_raw_fd(raw) };
        // SAFETY: `owned` is a newly opened non-blocking pidfd exclusively owned by this `AsyncFd`.
        #[allow(unsafe_code)]
        let inner = unsafe { AsyncFd::register(owned) }?;
        Ok(Self { inner })
    }

    async fn wait_exit(&self) {
        let _ = self.inner.readable().await;
    }
}

fn open_pidfd_syscall(pid: u32) -> io::Result<RawFd> {
    let pid_arg = libc::c_long::from(pid);
    // SAFETY: `SYS_pidfd_open` is a standard Linux 5.3+ syscall taking `(pid_t, unsigned int)`.
    #[allow(unsafe_code)]
    let fd = unsafe {
        libc::syscall(
            libc::SYS_pidfd_open,
            pid_arg,
            libc::c_long::from(libc::O_NONBLOCK),
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(fd as RawFd)
}

#[derive(Debug)]
pub struct ManagedMihomo {
    pid: u32,
    stop_tx: Option<oneshot::Sender<()>>,
    done_rx: Option<oneshot::Receiver<()>>,
}

impl ManagedMihomo {
    pub fn spawn(
        mihomo_bin: &Path,
        work_dir: &Path,
        config_path: &Path,
        on_unexpected_exit: Box<dyn FnOnce(String) + Send + 'static>,
    ) -> io::Result<Self> {
        let mut cmd = Command::new(mihomo_bin);
        cmd.arg("-d")
            .arg(work_dir)
            .arg("-f")
            .arg(config_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        // SAFETY: `prctl(PR_SET_PDEATHSIG)` is async-signal-safe between `fork` and `exec`.
        #[allow(unsafe_code)]
        unsafe {
            cmd.pre_exec(|| {
                let _ = libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }

        let mut child = cmd.spawn()?;
        let pid = child
            .id()
            .ok_or_else(|| io::Error::other("mihomo exited immediately"))?;
        let pidfd = PidFd::open(pid).ok();

        let (stop_tx, mut stop_rx) = oneshot::channel::<()>();
        let (done_tx, done_rx) = oneshot::channel::<()>();

        tokio::spawn(async move {
            tokio::select! {
                () = wait_pid_or_child(pidfd.as_ref(), &mut child) => {
                    let status = child.wait().await.ok();
                    let reason = format!("mihomo (pid={pid}) exited unexpectedly: {status:?}");
                    on_unexpected_exit(reason);
                }
                _ = &mut stop_rx => {
                    terminate_child(pid, &mut child).await;
                }
            }
            let _ = done_tx.send(());
        });

        Ok(Self {
            pid,
            stop_tx: Some(stop_tx),
            done_rx: Some(done_rx),
        })
    }

    pub const fn pid(&self) -> u32 {
        self.pid
    }

    pub async fn stop(mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(rx) = self.done_rx.take() {
            let _ = tokio::time::timeout(Duration::from_secs(4), rx).await;
        }
    }
}

async fn wait_pid_or_child(pidfd: Option<&PidFd>, child: &mut Child) {
    if let Some(fd) = pidfd {
        let _ = fd.inner.as_raw_fd();
        fd.wait_exit().await;
    } else {
        let _ = child.wait().await;
    }
}

async fn terminate_child(pid: u32, child: &mut Child) {
    // SAFETY: sending SIGTERM to our own managed child PID is safe.
    #[allow(unsafe_code)]
    unsafe {
        let _ = libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }
    if tokio::time::timeout(Duration::from_secs(2), child.wait())
        .await
        .is_err()
    {
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
}

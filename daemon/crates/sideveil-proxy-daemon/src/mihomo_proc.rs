//! Zero-polling `pidfd` supervision and non-blocking `stderr` draining for `mihomo`.
//! Guarantees `PR_SET_PDEATHSIG(SIGTERM)` on spawn, drains `stderr` into a bounded
//! ring buffer to prevent 64 KiB pipe deadlocks, and notifies the controller on exit.

use std::collections::VecDeque;
use std::io;
use std::os::fd::{FromRawFd, OwnedFd, RawFd};
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use tokio::io::unix::AsyncFd;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, ChildStderr, Command};
use tokio::sync::oneshot;

const MAX_STDERR_LINES: usize = 64;
const MAX_STDERR_BYTES: usize = 8 * 1024;
const MAX_LINE_BYTES: usize = 1024;

#[derive(Debug, Default)]
struct StderrRing {
    lines: VecDeque<String>,
    total_bytes: usize,
}

impl StderrRing {
    fn push(&mut self, raw: &str) {
        let trimmed = raw.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            return;
        }
        let line = s_trunc(trimmed).to_owned();
        while self.lines.len() >= MAX_STDERR_LINES
            || (!self.lines.is_empty() && self.total_bytes + line.len() > MAX_STDERR_BYTES)
        {
            if let Some(old) = self.lines.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(old.len());
            }
        }
        self.total_bytes += line.len();
        self.lines.push_back(line);
    }

    fn snapshot(&self) -> String {
        self.lines.iter().cloned().collect::<Vec<_>>().join(" | ")
    }

    fn recent_lines(&self, max_lines: usize) -> Vec<String> {
        let skip = self.lines.len().saturating_sub(max_lines);
        self.lines.iter().skip(skip).cloned().collect()
    }
}

fn s_trunc(s: &str) -> &str {
    let mut end = s.len().min(MAX_LINE_BYTES);
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

async fn drain_stderr(stderr: ChildStderr, ring: Arc<StdMutex<StderrRing>>) {
    let mut reader = BufReader::new(stderr);
    let mut buf = Vec::with_capacity(256);
    while let Ok(chunk) = reader.fill_buf().await {
        if chunk.is_empty() {
            if !buf.is_empty()
                && let Ok(mut g) = ring.lock()
            {
                g.push(&String::from_utf8_lossy(&buf));
            }
            break;
        }
        let nl = chunk.iter().position(|&b| b == b'\n');
        let take = nl.map_or(chunk.len(), |pos| pos + 1);
        buf.extend_from_slice(&chunk[..MAX_LINE_BYTES.saturating_sub(buf.len()).min(take)]);
        reader.consume(take);
        if nl.is_some() {
            if let Ok(mut g) = ring.lock() {
                g.push(&String::from_utf8_lossy(&buf));
            }
            buf.clear();
        }
    }
}

fn open_pidfd(pid: u32) -> io::Result<AsyncFd<OwnedFd>> {
    // SAFETY: `SYS_pidfd_open` takes `(pid_t, unsigned int)` and returns an owned non-blocking fd.
    #[allow(unsafe_code)]
    let raw = unsafe {
        libc::syscall(
            libc::SYS_pidfd_open,
            libc::c_long::from(pid),
            libc::c_long::from(libc::O_NONBLOCK),
        )
    };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `raw` is a valid non-negative pidfd newly opened by `SYS_pidfd_open`.
    #[allow(unsafe_code)]
    unsafe {
        Ok(AsyncFd::register(OwnedFd::from_raw_fd(raw as RawFd))?)
    }
}

/// Supervised `mihomo` child process handle with bounded `stderr` capture and `pidfd` exit watch.
#[derive(Debug)]
pub struct ManagedMihomo {
    pid: u32,
    stderr_ring: Arc<StdMutex<StderrRing>>,
    stop_tx: Option<oneshot::Sender<()>>,
    done_rx: Option<oneshot::Receiver<()>>,
}

impl ManagedMihomo {
    /// Spawns `mihomo_bin -d <work_dir> -f <config_path>` with `PR_SET_PDEATHSIG(SIGTERM)`
    /// and invokes `on_unexpected_exit` if the process terminates before [`ManagedMihomo::stop`].
    pub fn spawn(
        mihomo_bin: &Path,
        work_dir: &Path,
        config_path: &Path,
        on_unexpected_exit: Box<dyn FnOnce(String) + Send + 'static>,
    ) -> io::Result<Self> {
        let mut cmd = Command::new(mihomo_bin);
        cmd.args(["-d"]).arg(work_dir).args(["-f"]).arg(config_path);
        cmd.stdin(Stdio::null())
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
        let stderr_ring = Arc::new(StdMutex::new(StderrRing::default()));
        let stderr_handle = child
            .stderr
            .take()
            .map(|s| tokio::spawn(drain_stderr(s, Arc::clone(&stderr_ring))));
        let pidfd = open_pidfd(pid).ok();
        let (stop_tx, mut stop_rx) = oneshot::channel::<()>();
        let (done_tx, done_rx) = oneshot::channel::<()>();
        let ring_for_exit = Arc::clone(&stderr_ring);

        tokio::spawn(async move {
            let unexpected = tokio::select! {
                () = wait_pid_or_child(pidfd.as_ref(), &mut child) => Some(child.wait().await.ok()),
                _ = &mut stop_rx => {
                    terminate_child(pid, &mut child).await;
                    None
                }
            };
            if let Some(h) = stderr_handle {
                let _ = tokio::time::timeout(Duration::from_millis(150), h).await;
            }
            if let Some(status) = unexpected {
                let tail = ring_for_exit
                    .lock()
                    .map(|g| g.snapshot())
                    .unwrap_or_default();
                let suffix = if tail.is_empty() {
                    String::new()
                } else {
                    format!("; stderr: {tail}")
                };
                on_unexpected_exit(format!(
                    "mihomo (pid={pid}) exited unexpectedly: {status:?}{suffix}"
                ));
            }
            let _ = done_tx.send(());
        });

        Ok(Self {
            pid,
            stderr_ring,
            stop_tx: Some(stop_tx),
            done_rx: Some(done_rx),
        })
    }

    /// Returns the OS process identifier of the supervised `mihomo` child.
    #[allow(dead_code)]
    pub const fn pid(&self) -> u32 {
        self.pid
    }

    /// Snapshots recent lines captured from the child's `stderr` ring buffer.
    pub fn recent_stderr(&self) -> String {
        self.stderr_ring
            .lock()
            .map(|g| g.snapshot())
            .unwrap_or_default()
    }

    /// Returns up to `max_lines` most recent non-empty `stderr` lines from the ring buffer.
    pub fn recent_stderr_lines(&self, max_lines: usize) -> Vec<String> {
        self.stderr_ring
            .lock()
            .map(|g| g.recent_lines(max_lines))
            .unwrap_or_default()
    }

    /// Gracefully terminates the child process (`SIGTERM` followed by `SIGKILL` after 2s).
    pub async fn stop(mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(rx) = self.done_rx.take() {
            let _ = tokio::time::timeout(Duration::from_secs(4), rx).await;
        }
    }
}

async fn wait_pid_or_child(pidfd: Option<&AsyncFd<OwnedFd>>, child: &mut Child) {
    if let Some(fd) = pidfd {
        let _ = fd.readable().await;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stderr_ring_enforces_line_and_byte_bounds() {
        let mut ring = StderrRing::default();
        for idx in 0..100 {
            ring.push(&format!("line-{idx:03}\n"));
        }
        assert_eq!(ring.lines.len(), MAX_STDERR_LINES);
        assert!(ring.total_bytes <= MAX_STDERR_BYTES);
        assert_eq!(ring.lines.front().map(String::as_str), Some("line-036"));
        let big = "x".repeat(MAX_LINE_BYTES * 2);
        for _ in 0..20 {
            ring.push(&big);
        }
        assert!(ring.total_bytes <= MAX_STDERR_BYTES);
        assert!(ring.lines.iter().all(|l| l.len() <= MAX_LINE_BYTES));
    }
}

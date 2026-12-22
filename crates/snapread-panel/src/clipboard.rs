use snapread_core::{Result, SnapreadError};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub const CLIPBOARD_TIMEOUT_MS: u64 = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardBackend {
    WlCopy,
    Xclip,
    Xsel,
}

impl ClipboardBackend {
    pub fn program(self) -> &'static str {
        match self {
            Self::WlCopy => "wl-copy",
            Self::Xclip => "xclip",
            Self::Xsel => "xsel",
        }
    }

    pub fn args(self) -> &'static [&'static str] {
        match self {
            Self::WlCopy => &[],
            Self::Xclip => &["-selection", "clipboard"],
            Self::Xsel => &["--clipboard", "--input"],
        }
    }
}

// 选型说明：Wayland 下 wl-copy 是原生可靠方案；X11 无 wl-copy 时退 xclip，再退 xsel。
// 三者都是外部命令，不引入 arboard 等额外依赖。
pub fn select_backends(
    has_wl_copy: bool,
    has_xclip: bool,
    has_xsel: bool,
) -> Vec<ClipboardBackend> {
    let mut backends = Vec::new();
    if has_wl_copy {
        backends.push(ClipboardBackend::WlCopy);
    }
    if has_xclip {
        backends.push(ClipboardBackend::Xclip);
    }
    if has_xsel {
        backends.push(ClipboardBackend::Xsel);
    }
    backends
}

pub fn write_clipboard(text: &str) -> Result<()> {
    let backends = select_backends(
        program_in_path("wl-copy").is_some(),
        program_in_path("xclip").is_some(),
        program_in_path("xsel").is_some(),
    );
    if backends.is_empty() {
        return Err(SnapreadError::Unavailable(
            "未找到剪贴板工具（wl-copy/xclip/xsel）".into(),
        ));
    }
    let mut errors = Vec::new();
    for backend in backends {
        match run_backend(backend, text) {
            Ok(()) => return Ok(()),
            Err(err) => errors.push(format!("{}: {err}", backend.program())),
        }
    }
    Err(SnapreadError::Backend(format!(
        "写入剪贴板失败: {}",
        errors.join("; ")
    )))
}

fn run_backend(backend: ClipboardBackend, text: &str) -> Result<()> {
    let mut child = Command::new(backend.program())
        .args(backend.args())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| SnapreadError::Backend(format!("无法启动: {err}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
    }
    let started = Instant::now();
    let timeout = Duration::from_millis(CLIPBOARD_TIMEOUT_MS);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return Ok(());
                }
                return Err(SnapreadError::Backend(format!("退出状态: {status}")));
            }
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(SnapreadError::Timeout(format!(
                        "超时（{CLIPBOARD_TIMEOUT_MS} ms）"
                    )));
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                return Err(SnapreadError::Backend(format!("等待进程失败: {err}")));
            }
        }
    }
}

fn program_in_path(program: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(program);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_priority_is_wl_copy_then_xclip_then_xsel() {
        assert_eq!(
            select_backends(true, true, true),
            vec![
                ClipboardBackend::WlCopy,
                ClipboardBackend::Xclip,
                ClipboardBackend::Xsel
            ]
        );
        assert_eq!(
            select_backends(false, true, true),
            vec![ClipboardBackend::Xclip, ClipboardBackend::Xsel]
        );
        assert!(select_backends(false, false, false).is_empty());
        assert_eq!(ClipboardBackend::Xclip.args(), ["-selection", "clipboard"]);
        assert_eq!(ClipboardBackend::Xsel.args(), ["--clipboard", "--input"]);
    }

    #[test]
    fn program_in_path_finds_sh() {
        assert!(program_in_path("sh").is_some());
        assert!(program_in_path("snapread-no-such-clipboard-xyz").is_none());
    }
}

use crate::{Result, SnapreadError};
use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env_remove: Vec<String>,
    pub env_set: Vec<(String, String)>,
    pub timeout_ms: u64,
}

impl CommandSpec {
    pub fn new(program: impl Into<String>, args: Vec<String>, timeout_ms: u64) -> Self {
        Self {
            program: program.into(),
            args,
            env_remove: Vec::new(),
            env_set: Vec::new(),
            timeout_ms,
        }
    }

    pub fn env_remove(mut self, key: impl Into<String>) -> Self {
        self.env_remove.push(key.into());
        self
    }

    pub fn env_set(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env_set.push((key.into(), value.into()));
        self
    }
}

#[derive(Debug, Clone)]
pub struct ProcessOutput {
    pub status_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

impl ProcessOutput {
    pub fn success(&self) -> bool {
        !self.timed_out && self.status_code == Some(0)
    }
}

pub fn run_command(spec: &CommandSpec) -> Result<ProcessOutput> {
    let mut command = Command::new(&spec.program);
    command
        .args(&spec.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for key in &spec.env_remove {
        command.env_remove(key);
    }
    for (key, value) in &spec.env_set {
        command.env(key, value);
    }

    let mut child = command
        .spawn()
        .map_err(|err| SnapreadError::Backend(format!("无法启动 {}: {err}", spec.program)))?;

    let stdout_handle = child.stdout.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });
    let stderr_handle = child.stderr.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });

    let started = Instant::now();
    let timeout = Duration::from_millis(spec.timeout_ms.max(1));
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if started.elapsed() >= timeout {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                return Err(SnapreadError::Backend(format!(
                    "等待进程 {} 失败: {err}",
                    spec.program
                )))
            }
        }
    };

    let stdout = stdout_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let stderr = stderr_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();

    Ok(ProcessOutput {
        status_code: status.and_then(|value| value.code()),
        stdout: String::from_utf8_lossy(&stdout).to_string(),
        stderr: String::from_utf8_lossy(&stderr).to_string(),
        timed_out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_command_and_captures_output() {
        let spec = CommandSpec::new(
            "sh",
            vec!["-c".into(), "printf out; printf err >&2".into()],
            2000,
        );
        let output = run_command(&spec).unwrap();
        assert!(output.success());
        assert_eq!(output.stdout, "out");
        assert_eq!(output.stderr, "err");
    }

    #[test]
    fn non_zero_exit_is_reported() {
        let spec = CommandSpec::new("sh", vec!["-c".into(), "exit 7".into()], 2000);
        let output = run_command(&spec).unwrap();
        assert!(!output.success());
        assert_eq!(output.status_code, Some(7));
        assert!(!output.timed_out);
    }

    #[test]
    fn timeout_kills_process() {
        let spec = CommandSpec::new("sh", vec!["-c".into(), "sleep 2".into()], 50);
        let output = run_command(&spec).unwrap();
        assert!(output.timed_out);
        assert!(!output.success());
    }

    #[test]
    fn spawn_failure_is_error() {
        let spec = CommandSpec::new("snapread-no-such-binary-xyz", vec![], 1000);
        assert!(run_command(&spec).is_err());
    }
}

use snapread_core::process::{run_command, CommandSpec, ProcessOutput};
use snapread_core::Result;
use std::path::{Path, PathBuf};

pub trait CommandRunner: Send + Sync {
    fn run(&self, spec: &CommandSpec) -> Result<ProcessOutput>;
}

#[derive(Debug, Default)]
pub struct RealRunner;

impl CommandRunner for RealRunner {
    fn run(&self, spec: &CommandSpec) -> Result<ProcessOutput> {
        run_command(spec)
    }
}

pub fn program_exists(program: &str) -> Option<PathBuf> {
    if program.trim().is_empty() {
        return None;
    }
    let path = Path::new(program);
    if path.components().count() > 1 || path.is_absolute() {
        return path.is_file().then(|| path.to_path_buf());
    }
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(program);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn truncate_text(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    let mut chars = trimmed.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_exists_finds_sh_and_missing() {
        assert!(program_exists("sh").is_some());
        assert!(program_exists("snapread-no-such-binary-xyz").is_none());
        assert!(program_exists("").is_none());
    }

    #[test]
    fn truncate_text_limits_chars() {
        assert_eq!(truncate_text("hello", 10), "hello");
        assert_eq!(truncate_text("hello world", 5), "hello...");
    }
}

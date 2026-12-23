use snapread_core::{Result, SnapreadError};
use std::path::Path;
use std::time::{Duration, Instant};

pub(crate) fn ensure_parent_dir(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| {
                SnapreadError::io(format!("创建目录失败: {}", parent.display()), err)
            })?;
        }
    }
    Ok(())
}

pub(crate) fn is_truthy(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

pub(crate) fn env_flag(name: &str) -> bool {
    std::env::var(name)
        .map(|value| is_truthy(&value))
        .unwrap_or(false)
}

pub(crate) fn timing_log(phase: &str, duration: Duration) {
    if env_flag("SNAPREAD_TIMING") {
        eprintln!(
            "[snapread-timing] {phase}: {:.1}ms",
            duration.as_secs_f64() * 1000.0
        );
    }
}

pub(crate) fn timing_log_elapsed(phase: &str, start: Instant) {
    timing_log(phase, start.elapsed());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truthy_flag_values_are_accepted() {
        for value in ["1", "true", "TRUE", " yes ", "On"] {
            assert!(is_truthy(value), "value={value}");
        }
        for value in ["", "0", "false", "no", "off", "2"] {
            assert!(!is_truthy(value), "value={value}");
        }
    }
}

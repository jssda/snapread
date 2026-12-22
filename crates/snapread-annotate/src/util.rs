use snapread_core::{Result, SnapreadError};
use std::path::Path;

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

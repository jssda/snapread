use snapread_core::{Result, SnapreadError};
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

/// 覆盖层单实例锁: 持有打开的文件描述符直到覆盖层退出。
pub struct OverlayLock {
    file: File,
    path: PathBuf,
}

impl OverlayLock {
    /// 非阻塞获取锁; 返回 `Ok(None)` 表示已有另一个覆盖层持有锁。
    pub fn try_acquire(path: &Path) -> Result<Option<Self>> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|err| {
                    SnapreadError::io(format!("创建覆盖层锁目录失败: {}", parent.display()), err)
                })?;
            }
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|err| {
                SnapreadError::io(format!("打开覆盖层锁文件失败: {}", path.display()), err)
            })?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self {
                file,
                path: path.to_path_buf(),
            })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(err)) => Err(SnapreadError::io(
                format!("获取覆盖层锁失败: {}", path.display()),
                err,
            )),
        }
    }

    pub fn acquire_default() -> Result<Option<Self>> {
        Self::try_acquire(&default_lock_path())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for OverlayLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

pub fn lock_path_from(runtime_dir: Option<&str>, temp_dir: &Path) -> PathBuf {
    match runtime_dir.map(str::trim).filter(|value| !value.is_empty()) {
        Some(runtime) => Path::new(runtime).join("snapread").join("overlay.lock"),
        None => temp_dir.join("snapread").join("overlay.lock"),
    }
}

pub fn default_lock_path() -> PathBuf {
    let runtime = std::env::var("XDG_RUNTIME_DIR").ok();
    lock_path_from(runtime.as_deref(), &std::env::temp_dir())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn test_lock_path(tag: &str) -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(format!("annotate-lock-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("nested").join("overlay.lock")
    }

    #[test]
    fn lock_path_prefers_runtime_dir_and_falls_back_to_temp() {
        assert_eq!(
            lock_path_from(Some("/run/user/1000"), Path::new("/tmp")),
            PathBuf::from("/run/user/1000/snapread/overlay.lock")
        );
        assert_eq!(
            lock_path_from(Some("  "), Path::new("/tmp")),
            PathBuf::from("/tmp/snapread/overlay.lock")
        );
        assert_eq!(
            lock_path_from(None, Path::new("/tmp")),
            PathBuf::from("/tmp/snapread/overlay.lock")
        );
    }

    #[test]
    fn second_acquire_is_busy_until_first_lock_is_dropped() {
        let path = test_lock_path("busy");
        let first = OverlayLock::try_acquire(&path)
            .unwrap()
            .expect("首次应成功");
        assert_eq!(first.path(), path);
        assert!(OverlayLock::try_acquire(&path).unwrap().is_none());
        drop(first);
        let second = OverlayLock::try_acquire(&path)
            .unwrap()
            .expect("释放后应能再次获取");
        drop(second);
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }
}

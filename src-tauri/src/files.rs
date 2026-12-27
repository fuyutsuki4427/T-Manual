use crate::error::{AppError, Result};
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_ID: AtomicU64 = AtomicU64::new(0);

pub(crate) struct Scratch(PathBuf);

impl Scratch {
    pub(crate) fn new(parent: &Path) -> io::Result<Self> {
        loop {
            let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let dir = parent.join(format!(".tmanual-{}-{id}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }

    pub(crate) fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Ok(entries) = fs::read_dir(&self.0) {
            for entry in entries.flatten() {
                let _ = fs::remove_file(entry.path());
            }
        }
        let _ = fs::remove_dir(&self.0);
    }
}

// Office selects its writer by extension and may open the file several times.
// Give it a fresh name on the destination volume and publish only after close.
pub(crate) fn publish<T>(path: &Path, write: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let directory = path
        .parent()
        .ok_or_else(|| AppError::invalid("请选择输出文件名"))?;
    let scratch = Scratch::new(directory)?;
    let mut temp = scratch.file("output");
    if let Some(extension) = path.extension() {
        temp.set_extension(extension);
    }
    let value = write(&temp)?;
    OpenOptions::new().write(true).open(&temp)?.sync_all()?;
    fs::rename(&temp, path)?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_writer_does_not_truncate_the_previous_document() {
        let dir = Scratch::new(&std::env::temp_dir()).unwrap();
        let path = dir.file("章节.docx");
        fs::write(&path, b"previous").unwrap();
        let result = publish(&path, |temp| {
            assert_eq!(temp.extension(), path.extension());
            fs::write(temp, b"partial")?;
            Err::<(), _>(AppError::invalid("writer interrupted"))
        });
        assert!(result.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"previous");
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
        publish(&path, |temp| Ok(fs::write(temp, b"complete")?)).unwrap();
        assert_eq!(fs::read(path).unwrap(), b"complete");
    }
}

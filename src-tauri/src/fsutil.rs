//! Atomic writes and input-alias protection.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Write via a temporary sibling, fsync, then rename. The temp file is removed on failure.
pub fn write_atomic(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "rift".into());
    let tmp = dir.join(format!(".{name}.rift-tmp-{}", std::process::id()));
    let result = (|| {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(&tmp, dest)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// True when `dest` resolves to the same file as any input (symlink, alias or hard link).
pub fn is_same_file_as_any(dest: &Path, inputs: &[PathBuf]) -> bool {
    let canon = |p: &Path| fs::canonicalize(p).ok();
    let dest_c = canon(dest).or_else(|| {
        let parent = canon(dest.parent()?)?;
        Some(parent.join(dest.file_name()?))
    });
    for input in inputs {
        if let (Some(a), Some(b)) = (&dest_c, canon(input)) {
            if *a == b {
                return true;
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if let (Ok(a), Ok(b)) = (fs::metadata(dest), fs::metadata(input)) {
                if a.dev() == b.dev() && a.ino() == b.ino() {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_and_alias_detection() {
        let dir = std::env::temp_dir().join(format!("rift-fsutil-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let input = dir.join("in put é.csv");
        fs::write(&input, b"a,b\n").unwrap();
        let out = dir.join("out.json");
        write_atomic(&out, b"{}").unwrap();
        assert_eq!(fs::read(&out).unwrap(), b"{}");
        assert!(!is_same_file_as_any(&out, std::slice::from_ref(&input)));
        assert!(is_same_file_as_any(&input, std::slice::from_ref(&input)));
        #[cfg(unix)]
        {
            let link = dir.join("link.csv");
            std::os::unix::fs::symlink(&input, &link).unwrap();
            assert!(is_same_file_as_any(&link, std::slice::from_ref(&input)));
            let hard = dir.join("hard.csv");
            fs::hard_link(&input, &hard).unwrap();
            assert!(is_same_file_as_any(&hard, std::slice::from_ref(&input)));
        }
        assert_eq!(fs::read(&input).unwrap(), b"a,b\n");
        assert!(fs::read_dir(&dir).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("rift-tmp")));
        fs::remove_dir_all(&dir).unwrap();
    }
}

use anyhow::{Context, Result};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::UNIX_EPOCH;
use xxhash_rust::xxh64::{Xxh64, xxh64};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStat {
    pub size_bytes: i64,
    pub mtime_ns: i64,
    pub inode: i64,
}

pub fn stat_file(path: &Path) -> Result<FileStat> {
    let meta = std::fs::metadata(path)
        .with_context(|| format!("failed to stat {}", path.display()))?;
    let size_bytes = meta.len() as i64;
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);

    #[cfg(unix)]
    let inode = {
        use std::os::unix::fs::MetadataExt;
        meta.ino() as i64
    };
    #[cfg(not(unix))]
    let inode = 0i64;

    Ok(FileStat {
        size_bytes,
        mtime_ns,
        inode,
    })
}

/// Computes streaming xxhash64 of a file using a 64 KiB buffer, returning a 16-char lowercase hex string.
pub fn xxhash64_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)
        .with_context(|| format!("failed to open {} for xxhash64", path.display()))?;
    let mut hasher = Xxh64::new(0);
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:016x}", hasher.digest()))
}

pub fn xxhash64_bytes(bytes: &[u8]) -> String {
    format!("{:016x}", xxh64(bytes, 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn streaming_matches_in_memory_xxhash64() {
        let mut tmp = NamedTempFile::new().unwrap();
        let data = b"UPnPlay audio file test bytes for xxhash64 verification";
        std::io::Write::write_all(&mut tmp, data).unwrap();
        let h_file = xxhash64_file(tmp.path()).unwrap();
        let h_mem = xxhash64_bytes(data);
        assert_eq!(h_file, h_mem);
        assert_eq!(h_file.len(), 16);
    }
}

//! 保存時のバックアップとローカル履歴（v3.5.0 R-10）。
//!
//! - バックアップ: 書く前に、いまのファイルを `<名前>.bak`（同じフォルダー）か `<設定のフォルダー>/backup/` へ写す
//! - ローカル履歴: 書けたあとに、書いた本文を `<設定のフォルダー>/history/<ファイルごとの名前>/` へ残す。
//!   **前の版と同じなら残さない**。残す数を超えたら古いものから消す
//!
//! ファイルごとの名前は「ファイル名-パスの FNV-1a」。**Rust の標準のハッシュは版ごとに変わりうるので使わない**
//! （変わると前の版が見えなくなる）

use std::io;
use std::path::{Path, PathBuf};

/// 履歴の版 1 つ
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub path: PathBuf,
    /// 版の名前（残した時刻。`20261204-153012-123`）
    pub stamp: String,
    pub bytes: u64,
}

/// パスから決まる 64 ビットの値（FNV-1a）
fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// ファイルごとの名前（`doc.md-0123456789abcdef`）
pub fn key_for(path: &Path) -> String {
    let name: String = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(|ch| if ch.is_control() { '_' } else { ch })
        .collect();
    // Windows は大文字小文字を区別しないので、同じファイルを同じ名前にする
    let full = path.to_string_lossy();
    let full = if cfg!(windows) {
        full.to_lowercase()
    } else {
        full.into_owned()
    };
    format!("{name}-{:016x}", fnv1a(&full))
}

/// ファイルの版を置くフォルダー
pub fn history_dir(root: &Path, path: &Path) -> PathBuf {
    root.join("history").join(key_for(path))
}

/// 書く前のバックアップ（`beside` なら同じフォルダー、でなければ `root/backup/`）。ファイルが無ければ何もしない
pub fn backup(path: &Path, beside: bool, root: Option<&Path>) -> io::Result<Option<PathBuf>> {
    if !path.is_file() {
        return Ok(None);
    }
    let target = if beside {
        let mut name = path.as_os_str().to_owned();
        name.push(".bak");
        PathBuf::from(name)
    } else {
        let Some(root) = root else {
            return Ok(None);
        };
        let folder = root.join("backup");
        std::fs::create_dir_all(&folder)?;
        folder.join(format!("{}.bak", key_for(path)))
    };
    std::fs::copy(path, &target)?;
    Ok(Some(target))
}

/// 書いた本文を版として残す。**残したら `true`**（大きすぎる・前の版と同じなら残さない）
pub fn record(
    root: &Path,
    path: &Path,
    text: &str,
    stamp: &str,
    limit: usize,
    max_bytes: usize,
) -> io::Result<bool> {
    if text.len() > max_bytes || limit == 0 {
        return Ok(false);
    }
    let folder = history_dir(root, path);
    let existing = versions(root, path);
    if let Some(newest) = existing.first() {
        if std::fs::read(&newest.path).is_ok_and(|bytes| bytes == text.as_bytes()) {
            return Ok(false);
        }
    }
    std::fs::create_dir_all(&folder)?;
    // どのファイルの履歴かを残す（フォルダーの名前だけでは元のパスが分からない）
    std::fs::write(folder.join("source.txt"), path.to_string_lossy().as_bytes())?;
    let extension = path.extension().map_or_else(
        || "txt".to_owned(),
        |ext| ext.to_string_lossy().into_owned(),
    );
    let mut name = format!("{stamp}.{extension}");
    let mut counter = 1;
    while folder.join(&name).exists() {
        counter += 1;
        name = format!("{stamp}-{counter}.{extension}");
    }
    std::fs::write(folder.join(&name), text.as_bytes())?;
    // 残す数を超えたら古いものから消す
    for old in versions(root, path).iter().skip(limit) {
        let _ = std::fs::remove_file(&old.path);
    }
    Ok(true)
}

/// 残した版（新しい順）
pub fn versions(root: &Path, path: &Path) -> Vec<Version> {
    let folder = history_dir(root, path);
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return Vec::new();
    };
    let mut out: Vec<Version> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name() != "source.txt")
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            metadata.is_file().then(|| {
                let path = entry.path();
                let stamp = path
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default();
                Version {
                    path,
                    stamp,
                    bytes: metadata.len(),
                }
            })
        })
        .collect();
    // 名前が時刻なので、名前の逆順が新しい順
    out.sort_by(|a, b| b.stamp.cmp(&a.stamp));
    out
}

/// 版の名前（`20261204-153012-123`）を読みやすく（`2026-12-04 15:30:12`）
pub fn display_stamp(stamp: &str) -> String {
    let digits: Vec<char> = stamp.chars().collect();
    if digits.len() < 15 || digits[8] != '-' {
        return stamp.to_owned();
    }
    let part = |range: std::ops::Range<usize>| digits[range].iter().collect::<String>();
    format!(
        "{}-{}-{} {}:{}:{}",
        part(0..4),
        part(4..6),
        part(6..8),
        part(9..11),
        part(11..13),
        part(13..15)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mdview-history-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_key_is_stable_and_keeps_the_name() {
        let key = key_for(Path::new("/work/doc.md"));
        assert!(key.starts_with("doc.md-"));
        assert_eq!(key, key_for(Path::new("/work/doc.md")));
        assert_ne!(key, key_for(Path::new("/other/doc.md")));
    }

    #[test]
    fn versions_are_kept_newest_first_and_pruned() {
        let root = temp("record");
        let file = root.join("doc.md");
        assert!(record(&root, &file, "a", "20261204-100000-000", 2, 1024).unwrap());
        // 前の版と同じなら残さない
        assert!(!record(&root, &file, "a", "20261204-100001-000", 2, 1024).unwrap());
        assert!(record(&root, &file, "b", "20261204-100002-000", 2, 1024).unwrap());
        assert!(record(&root, &file, "c", "20261204-100003-000", 2, 1024).unwrap());
        let found = versions(&root, &file);
        let stamps: Vec<_> = found.iter().map(|v| v.stamp.as_str()).collect();
        assert_eq!(stamps, vec!["20261204-100003-000", "20261204-100002-000"]);
        // 大きすぎるものは残さない
        assert!(!record(&root, &file, "long text", "20261204-100004-000", 2, 4).unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn backups_go_beside_or_to_the_folder() {
        let root = temp("backup");
        let file = root.join("doc.md");
        assert_eq!(backup(&file, true, None).unwrap(), None, "無いファイル");
        std::fs::write(&file, "old").unwrap();
        let beside = backup(&file, true, None).unwrap().unwrap();
        assert_eq!(beside, root.join("doc.md.bak"));
        assert_eq!(std::fs::read_to_string(&beside).unwrap(), "old");
        let folder = backup(&file, false, Some(&root)).unwrap().unwrap();
        assert!(folder.starts_with(root.join("backup")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn stamps_read_as_dates() {
        assert_eq!(display_stamp("20261204-153012-123"), "2026-12-04 15:30:12");
        assert_eq!(display_stamp("odd"), "odd");
    }
}

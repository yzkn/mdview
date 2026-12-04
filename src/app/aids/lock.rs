//! 編集中のファイルの排他ロック（v3.5.0 R-18）。
//!
//! - Windows: ファイルを共有の制限付きで開いたままにする（上書きの禁止は読むことだけを許し、
//!   読み書きの禁止は何も許さない）。ほかのアプリは書けず、消せず、名前も変えられない
//! - macOS・Linux: 助言のロック（`File::try_lock`）。**守るのは同じ仕組みを使うアプリだけ**
//!
//! 掛けるか外すかは `update` の出口で決め直す（設定・未保存・開いている文書から）。
//! **自分で保存するときは外して書き**、書けたら次の決め直しで掛け直す

use std::fs::File;
use std::path::{Path, PathBuf};

use super::super::notice::Notice;
use super::super::App;
use crate::io::aid_settings::FileLock as LockMode;

/// 掛けているロック
#[derive(Debug)]
pub(in crate::app) struct HeldLock {
    /// 開いたままにしているファイル（落とすと外れる）
    _file: File,
    path: PathBuf,
    mode: LockMode,
}

/// ロックを掛ける
fn acquire(path: &Path, mode: LockMode) -> std::io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 0x0000_0001;
        let share = if mode == LockMode::All {
            0
        } else {
            FILE_SHARE_READ
        };
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(share)
            .open(path)
    }
    #[cfg(not(windows))]
    {
        let _ = mode;
        let file = File::open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(std::fs::TryLockError::WouldBlock) => Err(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                "ほかのアプリがロックしています",
            )),
            Err(std::fs::TryLockError::Error(error)) => Err(error),
        }
    }
}

impl App {
    /// いまロックを掛けるべきファイル
    fn wanted_lock(&self) -> Option<(PathBuf, LockMode)> {
        let mode = self.settings.aid.file_lock;
        let wanted = match mode {
            LockMode::Off => false,
            LockMode::Edit => self.meta.dirty,
            LockMode::Write | LockMode::All => true,
        };
        // 権限を上げて書いている間は掛けない（書く側の邪魔になる）
        if !wanted || self.meta.url.is_some() || self.elevating.is_some() {
            return None;
        }
        // **ここではファイルを見に行かない**（出口で毎回呼ぶため）。無ければ掛けるときに断られる
        Some((self.meta.path.clone()?, mode))
    }

    /// 掛けるか外すかを決め直す（`update` の出口）
    pub(in crate::app) fn sync_file_lock(&mut self) {
        let wanted = self.wanted_lock();
        let held = self
            .aids
            .lock
            .as_ref()
            .map(|lock| (lock.path.clone(), lock.mode));
        if wanted == held {
            return;
        }
        // 外す（掛け直すときも、いったん外す）
        self.aids.lock = None;
        let Some((path, mode)) = wanted else {
            self.aids.lock_failed = None;
            return;
        };
        // **掛けられなかったものは、文書か設定が変わるまで試し直さない**（知らせを繰り返さない）
        if self.aids.lock_failed.as_ref() == Some(&(path.clone(), mode)) {
            return;
        }
        match acquire(&path, mode) {
            Ok(file) => {
                self.aids.lock_failed = None;
                self.aids.lock = Some(HeldLock {
                    _file: file,
                    path,
                    mode,
                });
            }
            Err(error) => {
                self.notice = Some(Notice::plain(format!(
                    "ファイルをロックできませんでした（ほかのアプリが開いているかもしれません）: {error}"
                )));
                self.aids.lock_failed = Some((path, mode));
            }
        }
    }

    /// 自分で書く前に外す（`write_to`・名前の変更）。書けたら次の決め直しで掛け直す
    pub(in crate::app) fn release_lock_for_write(&mut self) {
        self.aids.lock = None;
    }

    /// `path` にロックを掛けていれば外す（比べる画面・マージの結果から同じファイルへ書くとき）
    pub(in crate::app) fn release_lock_for(&mut self, path: &Path) {
        if self
            .aids
            .lock
            .as_ref()
            .is_some_and(|lock| lock.path.as_path() == path)
        {
            self.aids.lock = None;
        }
    }

    /// ロックを掛けているか（ステータスバーの `{flags}`）
    pub(in crate::app) fn is_locked(&self) -> bool {
        self.aids.lock.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_file_cannot_be_written_by_others() {
        let dir = std::env::temp_dir().join(format!("mdview-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("doc.md");
        std::fs::write(&file, "a").unwrap();
        {
            let held = acquire(&file, LockMode::Write).unwrap();
            // Windows は共有の制限で、ほかの書き込みを断る。ほかの OS は助言のロックなので、ロックの取り合いで見る
            #[cfg(windows)]
            {
                assert!(std::fs::write(&file, "b").is_err(), "ロック中に書けた");
                assert_eq!(std::fs::read_to_string(&file).unwrap(), "a", "読めなかった");
            }
            #[cfg(not(windows))]
            assert!(acquire(&file, LockMode::Write).is_err());
            drop(held);
        }
        std::fs::write(&file, "c").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn the_strict_mode_blocks_reading_too() {
        let dir = std::env::temp_dir().join(format!("mdview-lock-all-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("doc.md");
        std::fs::write(&file, "a").unwrap();
        let held = acquire(&file, LockMode::All).unwrap();
        assert!(std::fs::read(&file).is_err(), "読み書きの禁止なのに読めた");
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

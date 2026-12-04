//! ファイルのパスをコピー・保存先のフォルダーを開く（v3.4.0 R-10）。
//!
//! **無題と URL から開いた文書では押せない**（保存先が無い）。試験の口（`--automation`）では
//! フォルダーを開かず、開こうとしたことだけを残す（`external_opens`）

use iced::Task;

use super::super::notice::Notice;
use super::super::App;
use crate::render::Message;

impl App {
    /// 保存先（無題・URL なら `None`）
    fn saved_path(&self) -> Option<std::path::PathBuf> {
        if self.meta.url.is_some() {
            return None;
        }
        self.meta.path.clone()
    }

    pub(super) fn copy_path(&mut self) -> Task<Message> {
        let Some(path) = self.saved_path() else {
            self.notice = Some(Notice::plain(
                "保存していない文書には、パスがありません".to_owned(),
            ));
            return Task::none();
        };
        let text = path.display().to_string();
        self.notice = Some(Notice::plain(format!("パスをコピーしました: {text}")));
        iced::clipboard::write(text)
    }

    pub(super) fn reveal_in_folder(&mut self) {
        let Some(path) = self.saved_path() else {
            self.notice = Some(Notice::plain(
                "保存していない文書には、保存先のフォルダーがありません".to_owned(),
            ));
            return;
        };
        if self.automation {
            self.external_opens
                .push(format!("reveal:{}", path.display()));
            return;
        }
        if let Err(error) = crate::io::launch::reveal(&path) {
            self.notice = Some(Notice::plain(format!(
                "保存先のフォルダーを開けませんでした: {error}"
            )));
        }
    }
}

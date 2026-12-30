//! ファイルの名前の変更・コピーを保存（v3.5.0 R-16）・クリップボードと比べる（R-17）

use std::path::{Path, PathBuf};

use iced::Task;

use super::super::notice::Notice;
use super::super::{picker::Picker, App};
use super::Aid;
use crate::render::Message;

/// 同じファイルを指すか（Windows は大文字小文字を区別しない。名前の大文字小文字だけを変えるときに要る）
fn same_file(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

/// 「コピーを保存」の既定の名前（`doc のコピー.md`）
pub(super) fn copy_name(path: Option<&Path>) -> String {
    let stem = path.and_then(Path::file_stem).map_or_else(
        || "無題".to_owned(),
        |stem| stem.to_string_lossy().into_owned(),
    );
    let extension = path
        .and_then(Path::extension)
        .map_or_else(|| "md".to_owned(), |ext| ext.to_string_lossy().into_owned());
    format!("{stem} のコピー.{extension}")
}

/// 名前を変える。**ほかのドライブへは写してから消す**（`rename` はドライブをまたげない）
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) if !same_file(from, to) => {
            std::fs::copy(from, to)?;
            std::fs::remove_file(from)
        }
        Err(error) => Err(error),
    }
}

fn picker_for(path: Option<&Path>, name: String) -> Picker {
    let extension = path
        .and_then(Path::extension)
        .map_or_else(|| "md".to_owned(), |ext| ext.to_string_lossy().into_owned());
    let mut picker = Picker::save("文書", &extension, name);
    picker
        .filters
        .push(("すべてのファイル".to_owned(), vec!["*".to_owned()]));
    picker.in_directory(path.and_then(Path::parent).map(Path::to_path_buf))
}

impl App {
    /// 「ファイルの名前を変える…」。保存先を聞く
    pub(super) fn rename_file(&mut self) -> Task<Message> {
        if self.picking {
            return Task::none();
        }
        let Some(path) = self.meta.path.clone().filter(|_| self.meta.url.is_none()) else {
            self.notice = Some(Notice::plain(
                "保存していない文書はファイル名を変更できません（名前を付けて保存してください）"
                    .to_owned(),
            ));
            return Task::none();
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.ask(picker_for(Some(&path), name))
            .map(|chosen| Message::Aid(Aid::RenamePicked(chosen)))
    }

    /// 名前の変更の行き先が決まった。**未保存の内容はそのまま**（ファイルの名前だけを変える）
    pub(super) fn renamed(&mut self, chosen: Option<PathBuf>) {
        self.picking = false;
        self.browser_choice = None;
        let (Some(to), Some(from)) = (chosen, self.meta.path.clone()) else {
            return;
        };
        if to == from {
            return;
        }
        // **ほかのファイルを上書きしない**（名前の大文字小文字だけを変えるときは同じファイル）
        if to.exists() && !same_file(&from, &to) {
            self.notice = Some(Notice::plain(format!(
                "{} はもうあります。ほかの名前にしてください",
                to.display()
            )));
            return;
        }
        // ロックを外してから動かす（R-18。次の決め直しで新しい名前に掛け直す）
        self.release_lock_for_write();
        match move_file(&from, &to) {
            Ok(()) => {
                self.meta.path = Some(to.clone());
                self.refresh_kind();
                self.settings.remember(&to);
                self.note_recent(&to);
                self.touch_settings();
                self.reset_watch();
                self.notice = Some(Notice::file(
                    format!("ファイル名を変更しました: {}", to.display()),
                    to,
                ));
            }
            Err(error) => {
                self.notice = Some(Notice::plain(format!(
                    "ファイル名を変更できません: {error}"
                )));
            }
        }
    }

    /// 「コピーを保存…」。保存先を聞く
    pub(super) fn save_copy(&mut self) -> Task<Message> {
        if self.picking {
            return Task::none();
        }
        let path = self.meta.path.clone().filter(|_| self.meta.url.is_none());
        let name = copy_name(path.as_deref());
        self.ask(picker_for(path.as_deref(), name))
            .map(|chosen| Message::Aid(Aid::SaveCopyPicked(chosen)))
    }

    /// コピーの保存先が決まった。**編集中の文書の保存先は変えない**
    pub(super) fn copy_saved(&mut self, chosen: Option<PathBuf>) {
        self.picking = false;
        self.browser_choice = None;
        let Some(to) = chosen else {
            return;
        };
        if self
            .meta
            .path
            .as_deref()
            .is_some_and(|path| same_file(path, &to))
        {
            self.notice = Some(Notice::plain(
                "編集中のファイルと同じ場所です。上書き保存を使ってください".to_owned(),
            ));
            return;
        }
        let text = self.document.text().to_string();
        match crate::io::save(&to, &text, &self.meta.format) {
            Ok(()) => {
                self.notice = Some(Notice::file(
                    format!("コピーを保存しました: {}", to.display()),
                    to.clone(),
                ));
                if self.settings.aid.save_copy_open {
                    self.spawn_window(Some(&to));
                }
            }
            Err(error) => self.notice = Some(Notice::plain(format!("{error}"))),
        }
    }

    /// 「クリップボードと比べる」。クリップボードの文字を読みに行く（R-17）
    pub(super) fn compare_clipboard(&mut self) -> Task<Message> {
        if self.diff_screen.is_some() {
            return Task::none();
        }
        iced::clipboard::read().map(|text| Message::Aid(Aid::ClipboardCompare(text)))
    }

    /// 読めた。比べる画面で開く（クリップボードは読むだけ。設定で左か右に）
    pub(super) fn clipboard_compared(&mut self, text: Option<String>) -> Task<Message> {
        let Some(text) = text.filter(|text| !text.is_empty()) else {
            self.notice = Some(Notice::plain("クリップボードに文字がありません".to_owned()));
            return Task::none();
        };
        let text = super::super::normalize_newlines(&text);
        let editing_left = !self.settings.aid.clipboard_compare_left;
        self.open_text_diff(
            text,
            "クリップボード（読み取り専用）".to_owned(),
            editing_left,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copy_name_keeps_the_extension() {
        assert_eq!(copy_name(Some(Path::new("/a/doc.txt"))), "doc のコピー.txt");
        assert_eq!(copy_name(None), "無題 のコピー.md");
    }
}

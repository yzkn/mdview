//! 打鍵の一覧（v3 R-16。`F1`）。**v3.5.1 からコマンドパレットの 1 つのモード**。
//!
//! 打鍵のあるものだけに絞ったパレットを開く。**並びはメニューの順**（折りたたみの中も。最近使ったものを上に寄せない）。
//! キー割り当てを変えていれば、その打鍵で出る（メニューの併記と同じものを使う）。
//! メニューに無い操作の打鍵を続けて並べ、編集画面で直に効く打鍵（`Esc`・`Ctrl` + クリックなど）は
//! **参照用の行**として最後に置く（押しても何もしない）。

use iced::Task;

use super::command_palette::Entry;
use super::keymap::Command;
use super::App;
use crate::render::Message;

/// 編集画面で直に効く打鍵（キー割り当てでは変えられないもの）
const DIRECT: [(&str, &str); 9] = [
    ("編集画面 › 矩形選択", "Alt + ドラッグ"),
    ("編集画面 › 単語を選択", "ダブルクリック"),
    ("編集画面 › 行を選択", "3 回クリック"),
    ("編集画面 › リンクを開く", "Ctrl + クリック"),
    ("編集画面 › 単語を選択範囲に追加", "Ctrl + ダブルクリック"),
    ("編集画面 › 追加のキャレット・矩形を解く", "Esc"),
    ("編集画面 › 単語単位で移動", "Ctrl + ← / →"),
    ("編集画面 › 単語単位で削除", "Ctrl + BackSpace / Delete"),
    (
        "編集画面 › インデント・インデント解除（選択中）",
        "Tab / Shift + Tab",
    ),
];

impl App {
    /// 打鍵のモードで出すもの。メニューの順、メニューに無い操作、直に効く打鍵（参照用）の順
    pub(super) fn key_list_entries(&self) -> Vec<Entry> {
        let mut out: Vec<Entry> = self
            .palette_entries()
            .into_iter()
            .filter(|entry| !entry.accel.is_empty())
            .collect();
        // メニューに無い操作（打鍵だけで使うもの）。**同じ打鍵がメニューにあれば出さない**
        let mut extra = Vec::new();
        for command in Command::ALL {
            let accel = self.keymap.accel(command);
            if accel.is_empty() || out.iter().any(|entry| entry.accel == accel) {
                continue;
            }
            let title = format!("ショートカットキーのみ › {}", command.label());
            extra.push(Entry {
                key: title.clone(),
                title,
                accel,
                message: command.message(),
                enabled: true,
                reference: false,
            });
        }
        out.extend(extra);
        out.extend(DIRECT.iter().map(|(title, key)| Entry {
            title: (*title).to_owned(),
            key: (*title).to_owned(),
            accel: (*key).to_owned(),
            message: Message::Noop,
            enabled: false,
            reference: true,
        }));
        out
    }

    /// `F1`: 打鍵のモードで開く。打鍵のモードで開いていれば閉じる（ほかのモードなら切り替える）
    pub(super) fn toggle_key_list(&mut self) -> Task<Message> {
        if self.command_palette.is_some() && self.palette_keys {
            return self.close_command_palette();
        }
        self.open_palette(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        app
    }

    fn pairs(entries: &[Entry]) -> Vec<(&str, &str)> {
        entries
            .iter()
            .map(|e| (e.title.as_str(), e.accel.as_str()))
            .collect()
    }

    /// メニューの順で、打鍵のあるものだけ。割り当てを変えたらその打鍵で出る
    #[test]
    fn the_list_follows_the_keymap() {
        let mut app = app();
        let entries = app.key_list_entries();
        assert!(entries.iter().all(|e| !e.accel.is_empty()));
        let shown = pairs(&entries);
        let save = shown
            .iter()
            .position(|(title, _)| *title == "ファイル › 上書き保存");
        let bold = shown.iter().position(|(title, _)| title.ends_with("太字"));
        assert!(
            save.is_some() && bold.is_some() && save < bold,
            "メニューの順でない"
        );
        // 直に効く打鍵は参照用（押せない）で最後
        let direct = entries
            .iter()
            .find(|e| e.title.contains("単語を選択範囲に追加"))
            .unwrap();
        assert!(direct.reference && !direct.enabled && direct.accel.contains("Ctrl"));
        assert!(entries.last().unwrap().reference);

        let mut keys = std::collections::BTreeMap::new();
        keys.insert("save".to_owned(), "Ctrl+Alt+S".to_owned());
        app.keymap = super::super::keymap::Keymap::new(&keys);
        let entries = app.key_list_entries();
        let save = entries
            .iter()
            .find(|e| e.title == "ファイル › 上書き保存")
            .unwrap();
        assert!(
            save.accel.contains("Alt"),
            "変えたショートカットキーが出ない: {}",
            save.accel
        );
    }

    /// F1 で打鍵のモードのパレットを出し、もう一度で閉じる。名前でも打鍵でも絞り込める。
    /// 普通のパレットを開いているときの F1 は打鍵のモードへ切り替える
    #[test]
    fn filtering_and_toggling() {
        let mut app = app();
        let _ = app.update(Message::ToggleKeyList);
        assert!(app.command_palette.is_some() && app.palette_keys);
        for query in ["保存", "ctrl+s"] {
            assert!(
                app.palette_shown(query)
                    .iter()
                    .any(|e| e.title == "ファイル › 上書き保存"),
                "{query} で引けない"
            );
        }
        // 打鍵の無い操作は出ない
        assert!(app.palette_shown("").iter().all(|e| !e.accel.is_empty()));
        let _ = app.update(Message::ToggleKeyList);
        assert!(app.command_palette.is_none());

        let _ = app.update(Message::OpenCommandPalette);
        assert!(!app.palette_keys);
        let _ = app.update(Message::ToggleKeyList);
        assert!(app.command_palette.is_some() && app.palette_keys);
    }
}

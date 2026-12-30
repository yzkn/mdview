//! 打鍵の一覧（v3 R-16。`F1`）。**v3.5.1 からコマンドパレットの 1 つのモード**。
//!
//! 打鍵のあるものだけに絞ったパレットを開く。**並びはメニューの順**（折りたたみの中も。最近使ったものを上に寄せない）。
//! キー割り当てを変えていれば、その打鍵で出る（メニューの併記と同じものを使う）。
//! メニューに無い操作の打鍵を続けて並べ、編集画面で直に効く打鍵（`Esc`・`Ctrl` + クリックなど）は
//! **参照用の行**として最後に置く（押しても何もしない）。

use std::collections::HashMap;

use iced::Task;

use super::command_palette::Entry;
use super::keymap::{Command, Keymap};
use super::menu::{self, Item, Menu};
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
    /// キー割り当ての画面の並び（v5.3.0）。**メニューと同じ順に、メニューごとに分ける**。
    ///
    /// 上の階層の項目を先に、下の階層（`編集 › 書式` など）を後に置く。文書や設定の状態で並びを変えない。
    /// メニューに無い操作は、比較画面のものと残りに分けて最後に置く
    pub(super) fn key_sections(&self) -> Vec<(String, Vec<Command>)> {
        let probe = Keymap::probe();
        let mut context = menu::Context {
            keymap: &probe,
            table_format: true,
            recent: &[],
            macros: &[],
            open_submenu: None,
            ..self.menu_context()
        };
        let by_accel: HashMap<String, Command> = Command::ALL
            .into_iter()
            .map(|command| (probe.accel(command), command))
            .collect();
        let mut left: Vec<Command> = Command::ALL.to_vec();
        // 1 つの操作は 1 か所だけに出す（先に出たほう）
        let mut take = |item: &Item| match item {
            Item::Action { accel, .. } => {
                let command = *by_accel.get(accel)?;
                let at = left.iter().position(|other| *other == command)?;
                Some(left.remove(at))
            }
            _ => None,
        };
        let mut out: Vec<(String, Vec<Command>)> = Vec::new();
        for heading in Menu::ALL {
            // プラグインの打鍵は、プラグインの側で決める
            if heading == Menu::Plugins {
                continue;
            }
            let items = menu::items(heading, context);
            out.push((
                heading.label().to_owned(),
                items.iter().filter_map(&mut take).collect(),
            ));
            for item in &items {
                if let Item::Fold {
                    label,
                    message: Message::ToggleSubmenu(which),
                    ..
                } = item
                {
                    context.open_submenu = Some(*which);
                    let inside = menu::submenu_items(*which, context);
                    context.open_submenu = None;
                    out.push((
                        format!("{} › {label}", heading.label()),
                        inside.iter().filter_map(&mut take).collect(),
                    ));
                }
            }
        }
        let (diff, rest): (Vec<Command>, Vec<Command>) = left.into_iter().partition(|command| {
            matches!(
                command,
                Command::DiffNext
                    | Command::DiffPrevious
                    | Command::DiffCopyRight
                    | Command::DiffCopyLeft
                    | Command::DiffSwap
                    | Command::MakePatch
            )
        });
        out.push(("比較画面".to_owned(), diff));
        out.push(("メニューにない操作".to_owned(), rest));
        out.retain(|(_, commands)| !commands.is_empty());
        out
    }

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

    /// 操作は 1 回ずつ、すべて出る。文書や設定の状態で並びが変わらない
    #[test]
    fn the_settings_list_follows_the_menus() {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        let sections = app.key_sections();
        let mut all: Vec<Command> = sections.iter().flat_map(|s| s.1.clone()).collect();
        assert_eq!(all.len(), Command::ALL.len());
        all.sort();
        all.dedup();
        assert_eq!(all.len(), Command::ALL.len());
        let of = |command: Command| {
            let found = sections.iter().find(|s| s.1.contains(&command)).unwrap();
            found.0.as_str()
        };
        assert_eq!(sections[0].0, "ファイル");
        assert_eq!(of(Command::Save), "ファイル");
        assert_eq!(of(Command::Bold), "編集 › 書式");
        assert_eq!(of(Command::DiffNext), "比較画面");
        assert_eq!(of(Command::MakePatch), "比較画面");
        // メニューに無い操作は、いまは比較画面のものだけ。増えたら、置き場所を決めてからここを直す
        assert!(sections.iter().all(|s| s.0 != "メニューにない操作"));
        app.settings.table_format = false;
        app.settings.wysiwyg = false;
        app.read_only = true;
        app.document = crate::document::Document::plain_text("x".to_owned(), false);
        assert_eq!(app.key_sections(), sections);
    }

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

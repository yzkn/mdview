//! 設定画面の v3.5.0 の手助けの項目（要件定義書 §2）。
//!
//! **部品は表から作る**（`AidSettings::kind`）: 入り切りはチェック、選ぶものは選択欄、数と色は入力欄。
//! 値の変更は `SettingChange::Aid(鍵, 値)` 1 つで運び、`AidSettings::set` で当てる。
//! 「既定」ボタンは、ほかの項目と同じく設定ファイルの行で比べる（`reset_change`）

use iced::widget::column;
use iced::{Element, Length};

use super::settings_view::{
    heading, line, reset_change, with_reset, SettingChange, SettingsScreen,
};
use super::{fluent, App};
use crate::io::aid_settings::{AidKind, AidSettings};
use crate::render::Message;

/// 「エディタ」に出す項目（表示に関わるもの）
pub(super) const EDITOR_KEYS: [&str; 10] = [
    "highlight_occurrences",
    "status_count",
    "count_skip_spaces",
    "caret_scroll",
    "dim_paragraphs",
    "sticky_headings",
    "sticky_headings_max",
    "sticky_headings_color",
    "sticky_headings_opacity",
    "notice_timeout",
];

/// 「編集補助」に出す項目（打鍵・貼り付けに関わるもの）
pub(super) const ASSIST_KEYS: [&str; 16] = [
    "auto_indent",
    "auto_indent_brackets",
    "smart_home",
    "indent_style",
    "indent_size",
    "expand_selection_blocks",
    "split_lines_keep",
    "paste_html",
    "rich_copy_style",
    "path_complete",
    "emoji_complete",
    "slash_insert",
    "reflow_column",
    "clipboard_history",
    "clipboard_history_limit",
    "sort_ignore_case",
];

/// 「プレビュー」に出す項目（v5.1.0）
pub(super) const PREVIEW_KEYS: [&str; 4] = [
    "code_variables",
    "link_preview",
    "mask_secrets",
    "mask_secret_names",
];

/// 「ウィンドウ」に出す項目（常駐とクイックメモ。v5.2.0 R-12）。**Windows だけに出す**
pub(super) const RESIDENT_KEYS: [&str; 5] = [
    "resident",
    "resident_at_sign_in",
    "hotkey_memo",
    "hotkey_show",
    "memo_folder",
];

/// 「ファイル」に出す項目（保存に関わるもの）
pub(super) const FILE_KEYS: [&str; 10] = [
    "external_change_marks",
    "file_lock",
    "backup",
    "local_history",
    "local_history_limit",
    "local_history_max_kb",
    "save_copy_open",
    "clipboard_compare_left",
    "folder_search_ignore",
    "folder_search_extensions",
];

/// 選択欄の 1 つ（設定ファイルの字・名前）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Choice {
    id: &'static str,
    label: &'static str,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label)
    }
}

/// 表の鍵を `'static` の字にする（画面の部品が持つ）
pub(super) fn static_key(key: &str) -> Option<&'static str> {
    AidSettings::KEYS
        .iter()
        .copied()
        .find(|known| *known == key)
}

impl App {
    /// 項目を並べた節（見出しと、項目ごとの部品と「既定」ボタン）
    pub(super) fn aid_section<'a>(
        &'a self,
        screen: &'a SettingsScreen,
        title: &'a str,
        keys: &'static [&'static str],
    ) -> Element<'a, Message> {
        let mut out = column![heading(title)].spacing(10);
        for &key in keys {
            out = out.push(with_reset(
                self.aid_control(screen, key),
                reset_change(key, &self.settings),
            ));
        }
        out.into()
    }

    fn aid_control<'a>(
        &'a self,
        screen: &'a SettingsScreen,
        key: &'static str,
    ) -> Element<'a, Message> {
        let label = AidSettings::label(key).unwrap_or(key);
        let now = self.settings.aid.get(key).unwrap_or_default();
        let change = move |value: String| Message::Setting(SettingChange::Aid(key, value));
        match AidSettings::kind(key) {
            Some(AidKind::Choice(choices)) => {
                let options: Vec<Choice> = choices
                    .iter()
                    .map(|(id, label)| Choice { id, label })
                    .collect();
                let selected = options.iter().copied().find(|choice| choice.id == now);
                line(
                    label,
                    fluent::pick_list(options, selected, move |choice: Choice| {
                        change(choice.id.to_owned())
                    })
                    .text_size(12),
                )
            }
            Some(AidKind::Number(range)) => {
                // **打ちかけの字を保つ**（範囲の外の途中の値でも消さない）
                let typed = screen
                    .aid_inputs
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| now.clone());
                let row = iced::widget::row![
                    fluent::field("", &typed)
                        .on_input(change)
                        .size(12)
                        .width(Length::Fixed(100.0)),
                    iced::widget::text(format!("（{}〜{}）", range.start(), range.end())).size(11),
                ]
                .spacing(6)
                .align_y(iced::Alignment::Center);
                line(label, row)
            }
            // 色（`#rrggbb`。空なら配色に合わせる）。**打ちかけの字を保つ**
            Some(AidKind::Color) => {
                let typed = screen
                    .aid_inputs
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| now.clone());
                line(
                    label,
                    fluent::field("#rrggbb", &typed)
                        .on_input(change)
                        .size(12)
                        .width(Length::Fixed(100.0)),
                )
            }
            // 1 行の文字（v5.1.0）
            Some(AidKind::Text) => {
                let typed = screen
                    .aid_inputs
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| now.clone());
                line(
                    label,
                    fluent::field("", &typed)
                        .on_input(change)
                        .size(12)
                        .width(Length::Fixed(360.0)),
                )
            }
            // フォルダー（v5.2.0）
            Some(AidKind::Folder) => {
                let typed = screen
                    .aid_inputs
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| now.clone());
                let row = iced::widget::row![
                    fluent::field("", &typed)
                        .on_input(change)
                        .size(12)
                        .width(Length::Fixed(360.0)),
                    iced::widget::button(iced::widget::text("参照").size(12))
                        .padding([4, 10])
                        .on_press(Message::Aid(super::aids::Aid::PickFolder(key))),
                ]
                .spacing(6)
                .align_y(iced::Alignment::Center);
                line(label, row)
            }
            _ => fluent::checkbox(now == "true")
                .label(label)
                .text_size(12)
                .on_toggle(move |on| change(on.to_string()))
                .into(),
        }
    }

    /// 項目を変えた（`SettingChange::Aid`）。**読めない値は当てない**（数の欄は打ちかけの字だけ保つ）
    pub(super) fn apply_aid_setting(&mut self, key: &'static str, value: String) {
        if let Some(screen) = self.settings_screen.as_mut() {
            if matches!(
                AidSettings::kind(key),
                Some(AidKind::Number(_) | AidKind::Color | AidKind::Text | AidKind::Folder)
            ) {
                screen.aid_inputs.insert(key, value.clone());
            }
        }
        if self.settings.aid.set(key, &value) {
            self.aid_setting_changed(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 表の項目は、どれかの分類にちょうど 1 度だけ出る
    #[test]
    fn every_key_is_on_exactly_one_page() {
        let mut shown: Vec<&str> = EDITOR_KEYS
            .iter()
            .chain(ASSIST_KEYS.iter())
            .chain(PREVIEW_KEYS.iter())
            .chain(FILE_KEYS.iter())
            .chain(RESIDENT_KEYS.iter())
            .copied()
            .collect();
        shown.sort_unstable();
        let mut keys = AidSettings::KEYS.to_vec();
        keys.sort_unstable();
        assert_eq!(shown, keys);
    }

    /// 試験の口が読む並び（`page_items`）にも同じ項目が出る
    #[test]
    fn the_automation_list_has_the_same_items() {
        use super::super::settings_view::{page_items, SettingsPage};
        let settings = crate::io::settings::Settings::default();
        for (page, keys) in [
            (SettingsPage::Editor, &EDITOR_KEYS[..]),
            (SettingsPage::Assist, &ASSIST_KEYS[..]),
            (SettingsPage::Preview, &PREVIEW_KEYS[..]),
            (SettingsPage::File, &FILE_KEYS[..]),
            #[cfg(windows)]
            (SettingsPage::Window, &RESIDENT_KEYS[..]),
        ] {
            let items = page_items(page, &settings);
            for key in keys {
                assert!(items.contains(key), "{key}");
            }
        }
    }
}

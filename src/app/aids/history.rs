//! 保存時のバックアップとローカル履歴（v3.5.0 R-10）。中身の読み書きは `crate::io::history`。
//!
//! **試験では設定のフォルダーに書かない**（利用者の履歴を汚さないため。試験は置き場を自分で渡す）

use std::path::{Path, PathBuf};

use iced::widget::{button, column, container, row, text};
use iced::{Element, Length, Task};

use super::super::{fluent, notice::Notice, App};
use super::Aid;
use crate::io::aid_settings::Backup;
use crate::render::Message;

/// 浮かせて出す一覧（ローカル履歴の版）
#[derive(Debug, Clone)]
pub(in crate::app) struct AidList {
    pub title: String,
    /// 一覧に出す名前と、添える説明
    pub items: Vec<(String, String)>,
    /// 選んだら開くファイル（`items` と同じ並び）
    paths: Vec<PathBuf>,
}

impl App {
    /// バックアップと履歴の置き場（設定のフォルダー）
    pub(in crate::app) fn data_root(&self) -> Option<PathBuf> {
        if let Some(root) = &self.aids.data_root {
            return Some(root.clone());
        }
        if cfg!(test) {
            return None;
        }
        crate::io::settings::settings_path()?
            .parent()
            .map(Path::to_path_buf)
    }

    /// 書く前（`write_to`）。設定ならいまのファイルを残す。**残せなくても書くのは止めない**（知らせだけ）
    pub(in crate::app) fn backup_before_write(&mut self, path: &Path) {
        let beside = match self.settings.aid.backup {
            Backup::Off => return,
            Backup::Beside => true,
            Backup::Folder => false,
        };
        let root = self.data_root();
        if !beside && root.is_none() {
            return;
        }
        if let Err(error) = crate::io::history::backup(path, beside, root.as_deref()) {
            self.notice = Some(Notice::plain(format!(
                "バックアップを残せませんでした（保存は続けます）: {error}"
            )));
        }
    }

    /// 書けたあと（`write_to`）。設定なら版として残す
    pub(in crate::app) fn record_history(&mut self, path: &Path, text: &str) {
        if !self.settings.aid.local_history {
            return;
        }
        let Some(root) = self.data_root() else {
            return;
        };
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f").to_string();
        let limit = self.settings.aid.local_history_limit as usize;
        let max = self.settings.aid.local_history_max_kb as usize * 1024;
        if let Err(error) = crate::io::history::record(&root, path, text, &stamp, limit, max) {
            self.notice = Some(Notice::plain(format!(
                "ローカル履歴を残せませんでした: {error}"
            )));
        }
    }

    /// 「ローカル履歴…」。残した版を一覧に出す
    pub(super) fn open_local_history(&mut self) {
        let Some(path) = self.meta.path.clone().filter(|_| self.meta.url.is_none()) else {
            self.notice = Some(Notice::plain(
                "保存していない文書には、ローカル履歴がありません".to_owned(),
            ));
            return;
        };
        let versions = self
            .data_root()
            .map(|root| crate::io::history::versions(&root, &path))
            .unwrap_or_default();
        if versions.is_empty() {
            self.notice = Some(Notice::plain(if self.settings.aid.local_history {
                "この文書の版はまだありません（保存するたびに残します）".to_owned()
            } else {
                "ローカル履歴はオフです（設定の「ファイル」でオンにできます）".to_owned()
            }));
            return;
        }
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.aids.list = Some(AidList {
            title: format!("{name} のローカル履歴（選択すると編集中の文書と比較します）"),
            items: versions
                .iter()
                .map(|version| {
                    (
                        crate::io::history::display_stamp(&version.stamp),
                        format!("{} バイト", version.bytes),
                    )
                })
                .collect(),
            paths: versions.into_iter().map(|version| version.path).collect(),
        });
    }

    /// 一覧から選んだ。版を読んで比べる画面で開く（版は左・読むだけ）
    pub(super) fn pick_from_list(&mut self, index: usize) -> Task<Message> {
        let Some(list) = self.aids.list.take() else {
            return Task::none();
        };
        let (Some(path), Some((label, _))) = (list.paths.get(index), list.items.get(index)) else {
            return Task::none();
        };
        match std::fs::read(path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                self.open_text_diff(text, format!("{label} の版（読み取り専用）"), false)
            }
            Err(error) => {
                self.notice = Some(Notice::plain(format!(
                    "版を読み込めません: {}: {error}",
                    path.display()
                )));
                Task::none()
            }
        }
    }

    /// 浮かせて出す一覧
    pub(in crate::app) fn aid_list_view<'a>(&self, list: &'a AidList) -> Element<'a, Message> {
        let items = column(
            list.items
                .iter()
                .enumerate()
                .map(|(index, (label, detail))| {
                    button(
                        row![
                            text(label.as_str()).size(12).width(Length::Fill),
                            text(detail.as_str()).size(11),
                        ]
                        .spacing(12),
                    )
                    .padding([2, 6])
                    .width(Length::Fill)
                    .style(button::text)
                    .on_press(Message::Aid(Aid::ListPick(index)))
                    .into()
                }),
        );
        container(
            column![
                row![
                    text(list.title.as_str()).size(12).width(Length::Fill),
                    button(text("閉じる").size(12))
                        .padding([4, 10])
                        .on_press(Message::Aid(Aid::ListClose)),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center),
                fluent::scrollable(items).height(Length::Fixed(220.0)),
            ]
            .spacing(6),
        )
        .padding(6)
        .into()
    }
}

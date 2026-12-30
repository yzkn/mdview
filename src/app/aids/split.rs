//! 編集画面を上下に分ける（v3.4.0 R-15）。
//!
//! **押した面を `self.editor` と入れ替える。** 打鍵・選択・取り消しなど、編集の道はどれも
//! `self.editor` を見ているので、操作の相手の面を `self.editor` に置けば道を分けずに済む。
//! もう片方の面の状態は [`Split::other`] が持ち、キャレットは編集に合わせてずらす。
//! 折り返しの表は左右の幅が同じなので共有する

use super::super::App;
use crate::render::{Action, EditorState, ImeAction};

/// 分けている間の、操作の相手でない面
#[derive(Debug, Clone)]
pub(in crate::app) struct Split {
    pub other: EditorState,
    /// 操作の相手が上の面か
    pub active_top: bool,
    /// 編集の前に控えた、もう片方の面のキャレットと掴んだ所（バイト。編集のあとで行・桁に戻す）
    pending: Option<(usize, Option<usize>)>,
}

/// 押した面を相手にしない（入れ替えない）知らせ。**ホイール・つまみ・キャレットへの追従**
fn passive(action: &Action) -> bool {
    matches!(
        action,
        Action::Scrolled { .. }
            | Action::ScrolledX { .. }
            | Action::ScrollTo { .. }
            | Action::ScrollToRow { .. }
            | Action::FollowEnd { .. }
            | Action::EndShown
            | Action::ScrollXTo { .. }
            | Action::WrapColumns(_)
            | Action::HoverLink(_)
            | Action::Ime(ImeAction::Opened | ImeAction::Closed)
    )
}

impl App {
    /// 分ける・戻す
    pub(super) fn toggle_split(&mut self) {
        if self.aids.split.take().is_some() {
            return;
        }
        let mut other = self.editor.clone();
        other.extra.clear();
        other.rect = None;
        other.preedit = None;
        other.caret_visible = false;
        self.aids.split = Some(Split {
            other,
            active_top: true,
            pending: None,
        });
    }

    /// 操作の相手でない面からの知らせ
    pub(super) fn other_pane(&mut self, action: Action) -> iced::Task<crate::render::Message> {
        let Some(split) = self.aids.split.as_mut() else {
            return iced::Task::none();
        };
        std::mem::swap(&mut self.editor, &mut split.other);
        if passive(&action) {
            // その面だけ動かして、相手は替えない
            let task = self.apply(action);
            if let Some(split) = self.aids.split.as_mut() {
                std::mem::swap(&mut self.editor, &mut split.other);
            }
            return task;
        }
        split.active_top = !split.active_top;
        split.other.caret_visible = false;
        split.other.preedit = None;
        self.editor.caret_visible = true;
        self.apply(action)
    }

    /// 編集の前: もう片方の面の位置を控える（`shift_aids` から 1 つの編集ごとに）
    pub(super) fn shift_split(&mut self, edit: &crate::document::history::Edit) {
        let Some(split) = self.aids.split.as_mut() else {
            return;
        };
        let (caret, anchor) = *split.pending.get_or_insert_with(|| {
            (
                self.document
                    .byte_at(split.other.cursor_line, split.other.cursor_column),
                split.other.anchor,
            )
        });
        let moved = |at: usize| super::shift::byte(at, edit).unwrap_or(edit.at);
        split.pending = Some((moved(caret), anchor.map(moved)));
    }

    /// 編集のあと: 控えた位置を行・桁へ戻す（`apply_edits` の終わりで呼ぶ）
    pub(in crate::app) fn settle_split(&mut self) {
        let Some(split) = self.aids.split.as_mut() else {
            return;
        };
        let Some((caret, anchor)) = split.pending.take() else {
            return;
        };
        let len = self.document.text().len_bytes();
        let (line, column) = self.document.position_at(caret.min(len));
        split.other.place_caret(line, column);
        split.other.anchor = anchor.map(|at| at.min(len)).filter(|at| *at != caret);
        split.other.extra.clear();
        split.other.rect = None;
        let last = self.document.text().len_lines().saturating_sub(1);
        split.other.top_line = split.other.top_line.min(last);
    }
}

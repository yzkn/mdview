//! 位置の印（v3.4.0）: ブックマーク（R-12）・移動の履歴（R-13）・変えた行の印（R-14）。
//!
//! **どれも保存しない**（窓を閉じると消える）。位置はバイトで持ち、編集に合わせてずらす（`shift_aids`）。
//! 文書を差し替えたら捨てる（`reset_aids`）

use iced::Task;

use super::super::App;
use super::{shift, Aid};
use crate::render::{ChangeKind, Message};

/// 移動の履歴に残す数（R-13）
const NAVIGATION_LIMIT: usize = 50;
/// 「遠くへ飛んだ」とみなす行の差（R-13）
const FAR_LINES: usize = 10;
/// 変えた行の印を出す文書の大きさの上限（R-14。バイト）
const CHANGE_MARKS_LIMIT: usize = 2 * 1024 * 1024;
/// 打鍵が止まってから比べ始めるまで（R-14）
const CHANGE_MARKS_IDLE: std::time::Duration = std::time::Duration::from_millis(400);

/// 保存してある元と今の本文を比べて、行ごとの印にする（R-14）。行の順に並ぶ
pub(super) fn change_marks(saved: &str, now: &str) -> Vec<(usize, ChangeKind)> {
    let diff = crate::diff::Diff::compute(saved, now, crate::diff::Options::default());
    let mut marks = Vec::new();
    for block in diff.changes() {
        let (left, right) = (block.left(), block.right());
        if right.is_empty() {
            marks.push((right.start, ChangeKind::Deleted));
        } else {
            let kind = if left.is_empty() {
                ChangeKind::Added
            } else {
                ChangeKind::Changed
            };
            marks.extend(right.clone().map(|line| (line, kind)));
        }
    }
    marks
}

/// 移動の履歴に積むか（R-13）。**打鍵・矢印・ページ送りによる移動と、取り消し・貼り付けは積まない**
pub(in crate::app) fn records_jump(message: &Message) -> bool {
    use crate::render::{Action, CursorMove};
    match message {
        Message::Editor(Action::Move {
            movement: CursorMove::To { .. },
            ..
        })
        | Message::Editor(Action::OpenLinkAt { .. }) => true,
        Message::Editor(_)
        | Message::Undo
        | Message::Redo
        | Message::Paste
        | Message::Pasted(_)
        | Message::Cut
        | Message::BlinkCaret => false,
        Message::Aid(aid) => aid.records_jump(),
        _ => true,
    }
}

/// 移動の前の位置（R-13。`update` の入口で控え、出口で比べる）
#[derive(Debug, Clone, Copy)]
pub(in crate::app) struct JumpOrigin {
    byte: usize,
    line: usize,
    generation: u64,
}

impl App {
    /// 文書を差し替えた（開いた・新規）。印と履歴を捨て、保存してある元を控える
    pub(in crate::app) fn reset_aids(&mut self) {
        self.aids.generation += 1;
        self.aids.bookmarks.clear();
        self.aids.back.clear();
        self.aids.forward.clear();
        self.aids.auto_closed.clear();
        self.aids.changes.clear();
        self.aids.changes_version = None;
        self.aids.changes_pending = None;
        // 無題の文書には保存してある元が無い（印を出さない）
        let saved = self.meta.path.is_some() && self.meta.url.is_none();
        self.aids.baseline = saved.then(|| self.document.text().clone());
        self.aids.baseline_version = Some(self.document.version());
        if let Some(split) = self.aids.split.as_mut() {
            split.other = crate::render::EditorState::default();
        }
        self.search.scope = None;
        // 字下げの種類を判定し直す（v3.5.0 R-20）
        self.detect_indent();
        self.reset_aids_v35();
    }

    /// 保存した。いまの本文を「保存してある元」にする（R-14）
    pub(in crate::app) fn saved_aids(&mut self) {
        self.aids.baseline = Some(self.document.text().clone());
        self.aids.baseline_version = Some(self.document.version());
        self.aids.changes.clear();
        self.aids.changes_version = Some(self.document.version());
    }

    /// 保存してある元（v5.0.0 R-01。無題の文書には無い）
    pub(in crate::app) fn saved_text(&self) -> Option<&ropey::Rope> {
        self.aids.baseline.as_ref()
    }

    /// 保存してある元が、いまの本文と違うとき（控えの復元・権限を上げて書いている間の編集）
    pub(in crate::app) fn set_saved_text(&mut self, text: ropey::Rope) {
        self.aids.baseline = Some(text);
        self.aids.baseline_version = None;
        self.aids.changes_version = None;
        self.aids.changes_pending = None;
    }

    // --- ブックマーク（R-12） ---

    pub(super) fn toggle_bookmark(&mut self) {
        let start = self.document.byte_at(self.editor.cursor_line, 0);
        match self.aids.bookmarks.binary_search(&start) {
            Ok(index) => {
                self.aids.bookmarks.remove(index);
            }
            Err(index) => self.aids.bookmarks.insert(index, start),
        }
    }

    /// 次・前の印へ（端で回る）
    pub(super) fn step_bookmark(&mut self, forward: bool) {
        if self.aids.bookmarks.is_empty() {
            self.notice = Some(super::super::notice::Notice::plain(
                "ブックマークがありません（Ctrl + F2 で付けます）".to_owned(),
            ));
            return;
        }
        let here = self.document.byte_at(self.editor.cursor_line, 0);
        let marks = &self.aids.bookmarks;
        let target = if forward {
            marks
                .iter()
                .find(|at| **at > here)
                .or_else(|| marks.first())
        } else {
            marks
                .iter()
                .rev()
                .find(|at| **at < here)
                .or_else(|| marks.last())
        };
        if let Some(&at) = target {
            self.move_caret_to_byte(at);
            self.follow_cursor();
        }
    }

    pub(super) fn clear_bookmarks(&mut self) {
        self.aids.bookmarks.clear();
    }

    // --- 移動の履歴（R-13） ---

    /// `update` の入口で、いまの位置を控える（積む操作のときだけ）
    pub(in crate::app) fn jump_origin(&self, message: &Message) -> Option<JumpOrigin> {
        records_jump(message).then(|| JumpOrigin {
            byte: self.caret_byte(),
            line: self.editor.cursor_line,
            generation: self.aids.generation,
        })
    }

    /// `update` の出口で、遠くへ飛んでいたら元の位置を積む
    pub(in crate::app) fn note_jump(&mut self, origin: Option<JumpOrigin>) {
        let Some(origin) = origin else {
            return;
        };
        if origin.generation != self.aids.generation
            || self.editor.cursor_line.abs_diff(origin.line) < FAR_LINES
        {
            return;
        }
        self.aids.back.push(origin.byte);
        if self.aids.back.len() > NAVIGATION_LIMIT {
            self.aids.back.remove(0);
        }
        self.aids.forward.clear();
    }

    /// 戻る（`back`）・進む
    pub(super) fn navigate(&mut self, back: bool) {
        let here = self.caret_byte();
        let (from, to) = if back {
            (&mut self.aids.back, &mut self.aids.forward)
        } else {
            (&mut self.aids.forward, &mut self.aids.back)
        };
        let Some(target) = from.pop() else {
            return;
        };
        to.push(here);
        let target = target.min(self.document.text().len_bytes());
        self.move_caret_to_byte(target);
        self.follow_cursor();
    }

    // --- 変えた行の印（R-14） ---

    /// 比べ直すか見る（キャレットの点滅の刻みで呼ぶ）。**打鍵が止まってから**裏で比べる
    pub(in crate::app) fn poll_change_marks(&mut self) -> Task<Message> {
        let version = self.document.version();
        let wanted = self.settings.change_marks
            && self.diff_screen.is_none()
            && self.document.text().len_bytes() <= CHANGE_MARKS_LIMIT;
        if !wanted {
            self.aids.changes.clear();
            self.aids.changes_version = None;
            return Task::none();
        }
        if self.aids.changes_version == Some(version) || self.aids.changes_pending == Some(version)
        {
            return Task::none();
        }
        if self
            .aids
            .edited_at
            .is_some_and(|at| at.elapsed() < CHANGE_MARKS_IDLE)
        {
            return Task::none();
        }
        let Some(saved) = self.aids.baseline.clone() else {
            return Task::none();
        };
        // 保存してある元のままなら、比べるまでもない
        if self.aids.baseline_version == Some(version) {
            self.aids.changes.clear();
            self.aids.changes_version = Some(version);
            return Task::none();
        }
        self.aids.changes_pending = Some(version);
        // **ロープの複製は安い**（木を共有する）
        let now = self.document.text().clone();
        let (sender, receiver) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let marks = change_marks(&saved.to_string(), &now.to_string());
            let _ = sender.send(marks);
        });
        Task::perform(
            async move { receiver.await.unwrap_or_default() },
            move |marks| Message::Aid(Aid::ChangeMarks { version, marks }),
        )
    }

    /// 比べ終わった。**古い版の結果は捨てる**
    pub(super) fn accept_change_marks(&mut self, version: u64, marks: Vec<(usize, ChangeKind)>) {
        if self.aids.changes_pending == Some(version) {
            self.aids.changes_pending = None;
        }
        if version != self.document.version() {
            return;
        }
        self.aids.changes = marks;
        self.aids.changes_version = Some(version);
    }

    /// 行番号の欄の印を作り直す（`update` の出口）
    pub(super) fn sync_gutter_marks(&mut self) {
        let rope = self.document.text();
        let len = rope.len_bytes();
        // 印は行の頭に揃え、重なったら 1 つにする
        let mut marks: Vec<usize> = self
            .aids
            .bookmarks
            .iter()
            .map(|at| rope.line_to_byte(rope.byte_to_line((*at).min(len))))
            .collect();
        marks.dedup();
        self.aids.bookmarks = marks;
        let lines: Vec<usize> = self
            .aids
            .bookmarks
            .iter()
            .map(|at| rope.byte_to_line(*at))
            .collect();
        // 変えた行の印は、比べた版のときだけ出す（打っている間は前の印を出さない）
        let mut changes = if self.aids.changes_version == Some(self.document.version()) {
            self.aids.changes.clone()
        } else {
            Vec::new()
        };
        // 外で変わった行（v5.0.0 R-03）。しばらくしたら消える（キャレットの点滅の刻みで見直す）
        let version = self.document.version();
        if let Some(marks) = self.external_marks.take_if(|marks| !marks.shown(version)) {
            drop(marks);
        }
        if let Some(marks) = &self.external_marks {
            changes.extend(marks.lines.iter().map(|line| (*line, ChangeKind::Changed)));
            changes.sort_unstable();
            changes.dedup();
        }
        if self.aids.gutter.bookmarks != lines || self.aids.gutter.changes != changes {
            self.aids.gutter = crate::render::GutterMarks {
                bookmarks: lines,
                changes,
            };
        }
    }

    /// 編集で印をずらす（`shift_aids` から 1 つの編集ごとに）
    pub(super) fn shift_marks(&mut self, edit: &crate::document::history::Edit) {
        self.aids
            .bookmarks
            .retain_mut(|at| match shift::line_mark(*at, edit) {
                Some(moved) => {
                    *at = moved;
                    true
                }
                None => false,
            });
        for at in self
            .aids
            .back
            .iter_mut()
            .chain(self.aids.forward.iter_mut())
        {
            *at = shift::byte(*at, edit).unwrap_or(edit.at);
        }
        self.aids.edited_at = Some(std::time::Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_added_and_deleted_lines_are_marked() {
        let saved = "a\nb\nc\nd\n";
        let now = "a\nB\nc\nx\ny\n";
        let marks = change_marks(saved, now);
        assert!(marks.contains(&(1, ChangeKind::Changed)), "{marks:?}");
        assert!(marks.iter().any(|(line, _)| *line == 3), "{marks:?}");
        assert!(!marks.iter().any(|(line, _)| *line == 0 || *line == 2));
    }

    #[test]
    fn a_deleted_line_is_marked_before_the_next_line() {
        let marks = change_marks("a\nb\nc\n", "a\nc\n");
        assert_eq!(marks, vec![(1, ChangeKind::Deleted)]);
    }

    #[test]
    fn an_added_line_is_marked_as_added() {
        let marks = change_marks("a\nc\n", "a\nb\nc\n");
        assert_eq!(marks, vec![(1, ChangeKind::Added)]);
    }

    #[test]
    fn typing_moves_are_not_jumps() {
        use crate::render::{Action, CursorMove};
        assert!(!records_jump(&Message::Editor(Action::Move {
            movement: CursorMove::Down,
            select: false
        })));
        assert!(records_jump(&Message::Editor(Action::Move {
            movement: CursorMove::To { line: 1, column: 0 },
            select: false
        })));
        assert!(records_jump(&Message::OpenGoto));
        assert!(!records_jump(&Message::Undo));
    }
}

//! キーボードマクロ（v3.4.0 R-19）。
//!
//! **流れてきたメッセージをそのまま覚え、そのまま流し直す。** 打鍵（`Message::Editor`）も、割り当てのある操作
//! （`Message::DuplicateLine` など）も、`update` を通るので 1 か所で拾える。
//!
//! - **1 回の利用者の操作につき 1 つだけ覚える。** 打鍵の割り当て（`KeyChord`）やメニューは、`update` の中から
//!   もう一度 `update` を呼んで操作のメッセージを流す。いちばん外の `update` から数えて、最初に出会った
//!   「覚えるもの」だけを覚える（中で呼ばれる操作を二重に覚えない）
//! - **マウス・ダイアログ・検索欄への入力は覚えない**（要件定義書 §0.2）
//! - 再生は 1 手ずつ `Task` でつなぐ。貼り付けのようにクリップボードを読む操作の結果が、次の手より先に届く

use iced::Task;

use super::super::App;
use super::{Aid, AidCommand};
use crate::render::{Action, CursorMove, ImeAction, Message};

/// 覚える手の上限
pub(super) const LIMIT: usize = 10_000;

/// マクロの状態
#[derive(Debug, Default)]
pub(in crate::app) struct MacroState {
    /// 記録中なら、覚えた手
    recording: Option<Vec<Message>>,
    /// 最後に記録したもの
    last: Vec<Message>,
    /// `update` の深さ（いちばん外が 0）
    pub depth: usize,
    /// いまの利用者の操作で、もう 1 つ覚えたか
    taken: bool,
    /// 再生中か（再生中は記録を始めない）
    playing: bool,
}

impl MacroState {
    pub(in crate::app) fn recording(&self) -> bool {
        self.recording.is_some()
    }

    pub(in crate::app) fn has_macro(&self) -> bool {
        !self.last.is_empty()
    }
}

/// 覚えるメッセージか（R-19）。**本文を書き換える・キャレットを動かすものだけ**
pub(super) fn recordable(message: &Message) -> bool {
    match message {
        Message::Editor(action) => match action {
            Action::Insert(_)
            | Action::Backspace
            | Action::Delete
            | Action::DeleteWord { .. }
            | Action::Tab { .. }
            | Action::Cut
            | Action::Copy
            | Action::Paste
            | Action::Ime(ImeAction::Commit(_)) => true,
            // クリック（行・桁へ飛ぶ）はマウスの操作
            Action::Move { movement, .. } => !matches!(movement, CursorMove::To { .. }),
            _ => false,
        },
        Message::Cut
        | Message::Copy
        | Message::Paste
        | Message::SelectAll
        | Message::AddCaret(_)
        | Message::SelectOccurrence(_)
        | Message::Transform(_)
        | Message::Indent(_)
        | Message::DuplicateLine
        | Message::DeleteLine
        | Message::JoinLines
        | Message::InsertStamp(_)
        | Message::MatchBracket
        | Message::ClosingBracket
        | Message::HeadingStep(_)
        | Message::Undo
        | Message::Redo
        | Message::ToggleComment { .. }
        | Message::Format(_)
        | Message::FormatTable
        | Message::TableAddRow
        | Message::TableAddColumn
        | Message::TableEdit(_)
        | Message::Restructure(_)
        | Message::SearchStep(_)
        | Message::ReplaceOne
        | Message::ReplaceAll => true,
        Message::Aid(Aid::Run(command)) => matches!(
            command,
            AidCommand::MoveLineUp
                | AidCommand::MoveLineDown
                | AidCommand::ToggleBookmark
                | AidCommand::NextBookmark
                | AidCommand::PreviousBookmark
                | AidCommand::NavigateBack
                | AidCommand::NavigateForward
                | AidCommand::ToggleOverwrite
                | AidCommand::TrimTrailing
        ),
        _ => false,
    }
}

impl App {
    /// `update` の入口で呼ぶ。記録中なら、この操作の最初の「覚えるもの」を覚える
    pub(in crate::app) fn macro_enter(&mut self, message: &Message) {
        let state = &mut self.aids.macros;
        if state.depth == 0 {
            state.taken = false;
        }
        state.depth += 1;
        let Some(steps) = state.recording.as_mut() else {
            return;
        };
        if state.taken || !recordable(message) {
            return;
        }
        state.taken = true;
        steps.push(message.clone());
        if steps.len() >= LIMIT {
            state.last = state.recording.take().unwrap_or_default();
            self.notice = Some(super::super::notice::Notice::plain(format!(
                "マクロは {LIMIT} 手までです。ここで記録を終えました"
            )));
        }
    }

    /// `update` の出口で呼ぶ
    pub(in crate::app) fn macro_leave(&mut self) {
        let state = &mut self.aids.macros;
        state.depth = state.depth.saturating_sub(1);
    }

    /// 記録を始める・終える
    pub(super) fn toggle_macro_recording(&mut self) {
        let state = &mut self.aids.macros;
        if state.playing {
            return;
        }
        let message = match state.recording.take() {
            Some(steps) => {
                let count = steps.len();
                // 何も覚えなかったら、前のマクロを残す
                if count > 0 {
                    state.last = steps;
                }
                format!("マクロの記録を終えました（{count} 手）")
            }
            None => {
                state.recording = Some(Vec::new());
                // 記録を始める操作そのものは覚えない
                state.taken = true;
                "マクロを記録しています（Ctrl + Shift + R で終える）".to_owned()
            }
        };
        self.notice = Some(super::super::notice::Notice::plain(message));
    }

    /// 最後に記録したものを再生する
    pub(super) fn play_macro(&mut self) -> Task<Message> {
        let state = &self.aids.macros;
        if state.recording.is_some() || state.playing {
            return Task::none();
        }
        if state.last.is_empty() {
            self.notice = Some(super::super::notice::Notice::plain(
                "再生するマクロがありません（Ctrl + Shift + R で記録します）".to_owned(),
            ));
            return Task::none();
        }
        self.aids.macros.playing = true;
        self.macro_step(0)
    }

    /// `index` 手目を流し、次の手をそのあとにつなぐ
    pub(super) fn macro_step(&mut self, index: usize) -> Task<Message> {
        let Some(message) = self.aids.macros.last.get(index).cloned() else {
            self.aids.macros.playing = false;
            return Task::none();
        };
        let task = self.update(message);
        task.chain(Task::done(Message::Aid(Aid::MacroStep(index + 1))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_and_line_commands_are_recorded() {
        assert!(recordable(&Message::Editor(Action::Insert("a".to_owned()))));
        assert!(recordable(&Message::Editor(Action::Move {
            movement: CursorMove::Down,
            select: true
        })));
        assert!(recordable(&Message::DuplicateLine));
        assert!(recordable(&AidCommand::MoveLineUp.message()));
    }

    #[test]
    fn mouse_dialogs_and_the_macro_itself_are_not_recorded() {
        assert!(!recordable(&Message::Editor(Action::Move {
            movement: CursorMove::To { line: 0, column: 0 },
            select: false
        })));
        assert!(!recordable(&Message::Editor(Action::SelectWord {
            line: 0,
            column: 0
        })));
        assert!(!recordable(&Message::SearchInput("a".to_owned())));
        assert!(!recordable(&Message::OpenGoto));
        assert!(!recordable(&AidCommand::MacroRecord.message()));
        assert!(!recordable(&AidCommand::MacroPlay.message()));
        // 貼り付けの中身は、再生するときに読み直す
        assert!(!recordable(&Message::Pasted(None)));
    }
}

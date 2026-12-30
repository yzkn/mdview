//! キーボードマクロ（v3.4.0 R-19。v3.5.1 で名前を付けて保存できるようにした）。
//!
//! **流れてきたメッセージをそのまま覚え、そのまま流し直す。** 打鍵（`Message::Editor`）も、割り当てのある操作
//! （`Message::DuplicateLine` など）も、`update` を通るので 1 か所で拾える。
//!
//! - **1 回の利用者の操作につき 1 つだけ覚える。** 打鍵の割り当て（`KeyChord`）やメニューは、`update` の中から
//!   もう一度 `update` を呼んで操作のメッセージを流す。いちばん外の `update` から数えて、最初に出会った
//!   「覚えるもの」だけを覚える（中で呼ばれる操作を二重に覚えない）
//! - **マウス・ダイアログ・検索欄への入力は覚えない**（要件定義書 §0.2）
//! - 再生は 1 手ずつ `Task` でつなぐ。貼り付けのようにクリップボードを読む操作の結果が、次の手より先に届く
//! - **記録を終えたら、タイトルと説明を聞いて設定ファイルに保存する**（v3.5.1）。手は 1 手ずつ文字にする
//!   （`encode_step`）。編集の打鍵はそのまま、ほかは割り当ての名前（`command:<id>`）か、メニューの道筋（`menu:<道筋>`）。
//!   文字にできない手があれば保存せず、この起動の間だけ再生できる

use iced::widget::{button, column, row, text};
use iced::{Element, Length, Task};

use super::super::{fluent, App};
use super::{Aid, AidCommand};
use crate::edit::macros::{SavedMacro, MACRO_MAX};
use crate::render::{Action, CursorMove, ImeAction, Message};

/// 覚える手の上限
pub(super) const LIMIT: usize = 10_000;

/// マクロの状態
#[derive(Debug, Default)]
pub(in crate::app) struct MacroState {
    /// 記録中なら、覚えた手
    recording: Option<Vec<Message>>,
    /// 最後に記録・再生したもの（`Ctrl + Shift + E` で流す）
    last: Vec<Message>,
    /// `update` の深さ（いちばん外が 0）
    pub depth: usize,
    /// いまの利用者の操作で、もう 1 つ覚えたか
    taken: bool,
    /// 再生中か（再生中は記録を始めない）
    playing: bool,
    /// 記録を終えて、名前を聞いているもの（v3.5.1）
    pub naming: Option<Naming>,
}

/// 名前を聞いている間の中身
#[derive(Debug, Clone, Default)]
pub(in crate::app) struct Naming {
    pub title: String,
    pub description: String,
    /// 記録を終えた日時
    pub recorded: String,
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

/// キャレットの動きの名前（保存する形。`Page` と `To` は別に扱う）
const MOVES: [(CursorMove, &str); 10] = [
    (CursorMove::Left, "left"),
    (CursorMove::Right, "right"),
    (CursorMove::Up, "up"),
    (CursorMove::Down, "down"),
    (CursorMove::LineStart, "line_start"),
    (CursorMove::LineEnd, "line_end"),
    (CursorMove::DocumentStart, "document_start"),
    (CursorMove::DocumentEnd, "document_end"),
    (CursorMove::WordLeft, "word_left"),
    (CursorMove::WordRight, "word_right"),
];

/// 編集の打鍵を文字にする（v3.5.1）。編集の打鍵でなければ `None`
fn encode_editor(action: &Action) -> Option<String> {
    Some(match action {
        Action::Insert(text) => format!("insert:{text}"),
        Action::Ime(ImeAction::Commit(text)) => format!("ime:{text}"),
        Action::Backspace => "key:backspace".to_owned(),
        Action::Delete => "key:delete".to_owned(),
        Action::DeleteWord { forward } => if *forward {
            "key:delete_word_forward"
        } else {
            "key:delete_word"
        }
        .to_owned(),
        Action::Tab { shift } => if *shift { "key:shift_tab" } else { "key:tab" }.to_owned(),
        Action::Cut => "key:cut".to_owned(),
        Action::Copy => "key:copy".to_owned(),
        Action::Paste => "key:paste".to_owned(),
        Action::Move { movement, select } => {
            let name = match movement {
                CursorMove::Page { down, rows } => {
                    format!("page_{}:{rows}", if *down { "down" } else { "up" })
                }
                CursorMove::To { .. } => return None,
                other => MOVES
                    .iter()
                    .find(|(m, _)| m == other)
                    .map(|(_, name)| (*name).to_owned())?,
            };
            let select = if *select { "+select" } else { "" };
            format!("move:{name}{select}")
        }
        _ => return None,
    })
}

/// `encode_editor` の逆
fn decode_editor(step: &str) -> Option<Action> {
    if let Some(text) = step.strip_prefix("insert:") {
        return Some(Action::Insert(text.to_owned()));
    }
    if let Some(text) = step.strip_prefix("ime:") {
        return Some(Action::Ime(ImeAction::Commit(text.to_owned())));
    }
    if let Some(key) = step.strip_prefix("key:") {
        return Some(match key {
            "backspace" => Action::Backspace,
            "delete" => Action::Delete,
            "delete_word" => Action::DeleteWord { forward: false },
            "delete_word_forward" => Action::DeleteWord { forward: true },
            "tab" => Action::Tab { shift: false },
            "shift_tab" => Action::Tab { shift: true },
            "cut" => Action::Cut,
            "copy" => Action::Copy,
            "paste" => Action::Paste,
            _ => return None,
        });
    }
    let rest = step.strip_prefix("move:")?;
    let (name, select) = match rest.strip_suffix("+select") {
        Some(name) => (name, true),
        None => (rest, false),
    };
    let movement = if let Some((page, rows)) = name.split_once(':') {
        let rows = rows.parse().ok()?;
        match page {
            "page_down" => CursorMove::Page { down: true, rows },
            "page_up" => CursorMove::Page { down: false, rows },
            _ => return None,
        }
    } else {
        MOVES.iter().find(|(_, n)| *n == name)?.0
    };
    Some(Action::Move { movement, select })
}

/// 同じメッセージか（`Message` は `PartialEq` を持たないので、Debug の形で比べる）
fn same(a: &Message, b: &Message) -> bool {
    format!("{a:?}") == format!("{b:?}")
}

/// 名前の入力欄
pub(in crate::app) fn macro_title_id() -> iced::widget::Id {
    iced::widget::Id::new("macro-title")
}

/// 記録した日時の形
fn now_text() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

/// メニュー・パレットに出す名前（`タイトル（記録日時）`。タイトルが空なら無題）
pub(in crate::app) fn display_name(saved: &SavedMacro) -> String {
    let title = if saved.title.trim().is_empty() {
        "（無題）"
    } else {
        saved.title.trim()
    };
    format!("{title}（{}）", saved.recorded)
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
            let steps = state.recording.take().unwrap_or_default();
            self.notice = Some(super::super::notice::Notice::plain(format!(
                "マクロは {LIMIT} 操作までです。ここで記録を終了しました"
            )));
            let _ = self.finish_recording(steps);
        }
    }

    /// `update` の出口で呼ぶ
    pub(in crate::app) fn macro_leave(&mut self) {
        let state = &mut self.aids.macros;
        state.depth = state.depth.saturating_sub(1);
    }

    /// 記録を始める・終える
    pub(super) fn toggle_macro_recording(&mut self) -> Task<Message> {
        let state = &mut self.aids.macros;
        if state.playing || state.naming.is_some() {
            return Task::none();
        }
        match state.recording.take() {
            Some(steps) => self.finish_recording(steps),
            None => {
                state.recording = Some(Vec::new());
                // 記録を始める操作そのものは覚えない
                state.taken = true;
                self.notice = Some(super::super::notice::Notice::plain(
                    "マクロを記録しています（Ctrl + Shift + R で終了）",
                ));
                Task::none()
            }
        }
    }

    /// 記録を終えた。**何か覚えていれば、タイトルと説明を聞く**（v3.5.1）。何も覚えなかったら前のマクロを残す
    fn finish_recording(&mut self, steps: Vec<Message>) -> Task<Message> {
        let count = steps.len();
        if count == 0 {
            self.notice = Some(super::super::notice::Notice::plain(
                "マクロの記録を終了しました（0 操作。前のマクロを残します）",
            ));
            return Task::none();
        }
        self.aids.macros.last = steps;
        self.aids.macros.naming = Some(Naming {
            title: format!("マクロ {}", self.settings.macros.len() + 1),
            description: String::new(),
            recorded: now_text(),
        });
        self.notice = Some(super::super::notice::Notice::plain(format!(
            "マクロの記録を終了しました（{count} 操作）"
        )));
        self.open_menu = None;
        iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::focus(
            macro_title_id(),
        ))
    }

    /// 1 手を文字にする（v3.5.1）。編集の打鍵 → 割り当ての名前 → メニューの道筋の順に探す
    pub(super) fn encode_step(&self, message: &Message) -> Option<String> {
        if let Message::Editor(action) = message {
            return encode_editor(action);
        }
        // 置換は打鍵・メニューを通っても、中で流れるのはこちら
        match message {
            Message::ReplaceOne => return Some("replace:one".to_owned()),
            Message::ReplaceAll => return Some("replace:all".to_owned()),
            _ => {}
        }
        if let Some(command) = super::super::keymap::Command::ALL
            .into_iter()
            .find(|command| same(&command.message(), message))
        {
            return Some(format!("command:{}", command.id()));
        }
        self.palette_entries()
            .into_iter()
            .find(|entry| same(&entry.message, message))
            .map(|entry| format!("menu:{}", entry.key))
    }

    /// `encode_step` の逆。**分からない手があれば `None`**（版が変わって操作が無くなったときなど）
    pub(super) fn decode_steps(&self, steps: &[String]) -> Option<Vec<Message>> {
        let mut menu: Option<Vec<super::super::command_palette::Entry>> = None;
        steps
            .iter()
            .map(|step| {
                match step.as_str() {
                    "replace:one" => return Some(Message::ReplaceOne),
                    "replace:all" => return Some(Message::ReplaceAll),
                    _ => {}
                }
                if let Some(id) = step.strip_prefix("command:") {
                    return super::super::keymap::Command::from_id(id).map(|c| c.message());
                }
                if let Some(key) = step.strip_prefix("menu:") {
                    let entries = menu.get_or_insert_with(|| self.palette_entries());
                    return entries
                        .iter()
                        .find(|entry| entry.key == key)
                        .map(|entry| entry.message.clone());
                }
                decode_editor(step).map(Message::Editor)
            })
            .collect()
    }

    /// 名前の欄に打った
    pub(super) fn macro_title_input(&mut self, title: String) {
        if let Some(naming) = self.aids.macros.naming.as_mut() {
            naming.title = title;
        }
    }

    pub(super) fn macro_description_input(&mut self, description: String) {
        if let Some(naming) = self.aids.macros.naming.as_mut() {
            naming.description = description;
        }
    }

    /// 名前を付けて保存する。**文字にできない手があれば保存しない**（この起動の間は再生できる）
    pub(super) fn save_macro(&mut self) -> Task<Message> {
        let Some(naming) = self.aids.macros.naming.take() else {
            return Task::none();
        };
        let steps: Option<Vec<String>> = self
            .aids
            .macros
            .last
            .iter()
            .map(|step| self.encode_step(step))
            .collect();
        let message = match steps {
            Some(steps) => {
                let saved = SavedMacro {
                    title: naming.title.trim().to_owned(),
                    description: naming.description.trim().to_owned(),
                    recorded: naming.recorded,
                    steps,
                };
                let name = display_name(&saved);
                self.settings.macros.insert(0, saved);
                self.settings.macros.truncate(MACRO_MAX);
                self.touch_settings();
                format!("マクロ「{name}」を保存しました（編集 → マクロを再生）")
            }
            None => "保存できない操作を含むため、保存しませんでした（アプリを終了するまでは Ctrl + Shift + E で再生できます）"
                .to_owned(),
        };
        self.notice = Some(super::super::notice::Notice::plain(message));
        self.focus_editor_now()
    }

    /// 保存しない（この起動の間は `Ctrl + Shift + E` で再生できる）
    pub(super) fn discard_macro(&mut self) -> Task<Message> {
        if self.aids.macros.naming.take().is_some() {
            self.notice = Some(super::super::notice::Notice::plain(
                "マクロを保存しませんでした（アプリを終了するまでは Ctrl + Shift + E で再生できます）",
            ));
        }
        self.focus_editor_now()
    }

    /// 最後に記録・再生したものを再生する。無ければ、保存したうちの最も新しいもの
    pub(super) fn play_macro(&mut self) -> Task<Message> {
        if self.aids.macros.last.is_empty() && !self.settings.macros.is_empty() {
            return self.play_saved_macro(0);
        }
        let state = &self.aids.macros;
        if state.recording.is_some() || state.playing || state.naming.is_some() {
            return Task::none();
        }
        if state.last.is_empty() {
            self.notice = Some(super::super::notice::Notice::plain(
                "再生するマクロがありません（Ctrl + Shift + R で記録します）",
            ));
            return Task::none();
        }
        self.aids.macros.playing = true;
        self.macro_step(0)
    }

    /// 保存したマクロを再生する（v3.5.1。番号は `settings.macros` の並び）
    pub(super) fn play_saved_macro(&mut self, index: usize) -> Task<Message> {
        let state = &self.aids.macros;
        if state.recording.is_some() || state.playing || state.naming.is_some() {
            return Task::none();
        }
        let Some(saved) = self.settings.macros.get(index) else {
            return Task::none();
        };
        let Some(steps) = self.decode_steps(&saved.steps) else {
            self.notice = Some(super::super::notice::Notice::plain(format!(
                "マクロ「{}」には、この版で使えない手があるため再生できません",
                display_name(saved)
            )));
            return Task::none();
        };
        self.aids.macros.last = steps;
        self.aids.macros.playing = true;
        self.macro_step(0)
    }

    /// 保存したマクロを消す（v3.5.1）
    pub(super) fn delete_saved_macro(&mut self, index: usize) {
        if index >= self.settings.macros.len() {
            return;
        }
        let removed = self.settings.macros.remove(index);
        self.touch_settings();
        self.notice = Some(super::super::notice::Notice::plain(format!(
            "マクロ「{}」を削除しました",
            display_name(&removed)
        )));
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

    /// 記録を終えたときに名前を聞く欄（v3.5.1）
    pub(in crate::app) fn macro_naming_view<'a>(
        &'a self,
        naming: &'a Naming,
    ) -> Element<'a, Message> {
        column![
            text(format!(
                "マクロを保存する（{} 手・{}）",
                self.aids.macros.last.len(),
                naming.recorded
            ))
            .size(12),
            row![
                text("タイトル").size(12).width(Length::Fixed(56.0)),
                fluent::text_input("メニューに表示する名前", &naming.title)
                    .id(macro_title_id())
                    .on_input(|v| Message::Aid(Aid::MacroTitle(v)))
                    .on_submit(Message::Aid(Aid::MacroSave))
                    .size(13)
                    .width(Length::Fixed(360.0)),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
            row![
                text("説明").size(12).width(Length::Fixed(56.0)),
                fluent::text_input(
                    "メニューでポインターを合わせたときに表示（省略可）",
                    &naming.description
                )
                .on_input(|v| Message::Aid(Aid::MacroDescription(v)))
                .on_submit(Message::Aid(Aid::MacroSave))
                .size(13)
                .width(Length::Fixed(360.0)),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
            row![
                button(text("保存").size(12))
                    .padding([4, 10])
                    .on_press(Message::Aid(Aid::MacroSave)),
                button(text("保存しない").size(12))
                    .padding([4, 10])
                    .on_press(Message::Aid(Aid::MacroDiscard)),
                text("保存しなくても、この起動の間は Ctrl + Shift + E で再生できます").size(11),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
        ]
        .spacing(6)
        .into()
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

    /// 編集の打鍵は文字にして戻せる（区切りの字を含む文字も）
    #[test]
    fn editor_steps_round_trip() {
        let actions = [
            Action::Insert("a|b:c".to_owned()),
            Action::Ime(ImeAction::Commit("漢字".to_owned())),
            Action::Backspace,
            Action::DeleteWord { forward: true },
            Action::Tab { shift: true },
            Action::Paste,
            Action::Move {
                movement: CursorMove::WordRight,
                select: true,
            },
            Action::Move {
                movement: CursorMove::Page {
                    down: false,
                    rows: 37,
                },
                select: false,
            },
        ];
        for action in actions {
            let step = encode_editor(&action).expect("文字にできない");
            let back = decode_editor(&step).expect("戻せない");
            assert_eq!(format!("{back:?}"), format!("{action:?}"), "{step}");
        }
        assert!(encode_editor(&Action::Move {
            movement: CursorMove::To { line: 1, column: 2 },
            select: false
        })
        .is_none());
        assert!(decode_editor("move:sideways").is_none());
    }
}

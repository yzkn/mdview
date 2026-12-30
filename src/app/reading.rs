//! 手順書を読むときの助け（v5.1.0 R-05〜R-07）。
//!
//! - コードブロックの変数に値を入れてコピーする（R-05）
//! - 機密値を伏せ字にする・値だけを写す・伏せて出力する（R-06）
//! - リンクにポインターを置いたら、リンク先の頭を小さい枠に出す（R-07）
//!
//! 状態は [`ReadingState`] 1 つ、知らせは `Message::Reading` 1 つにまとめる。

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use iced::widget::{button, column, container, row, text};
use iced::{Element, Length, Task};

use super::{fluent, notice, App};
use crate::code_vars::{self, CodeVar, VarKind};
use crate::document::Document;
use crate::edit::navigate::{self, Target};
use crate::mask::{Masker, MASK};
use crate::parse::BlockKind;
use crate::render::{Message, PreviewAction, PreviewState, PreviewView, ViewMode};

/// リンク先のプレビューに出す行の数（R-07）
const PEEK_LINES: usize = 40;
/// リンク先のファイルから読む大きさの上限（R-07）
const PEEK_BYTES: usize = 1024 * 1024;
const PEEK_WIDTH: f32 = 520.0;
const PEEK_HEIGHT: f32 = 320.0;
/// 題名の行の高さ
const PEEK_HEAD: f32 = 26.0;

/// `Message::Reading` が運ぶもの
#[derive(Debug, Clone)]
pub enum Reading {
    /// 変数の欄に打った・選んだ（欄の番号と値）
    VarInput(usize, String),
    /// 次・前の欄へ。どの欄に焦点があるかは聞いてから決める
    VarTab {
        back: bool,
    },
    VarFocused {
        id: Option<iced::widget::Id>,
        back: bool,
    },
    VarCopy,
    VarCopyRaw,
    VarClose,
    /// 伏せ字の元の値を写す（右クリックのメニュー）
    CopyValue,
    /// 出力で伏せるか（出力のダイアログ）
    ExportMask(bool),
    /// リンク先を読み終えた（頼んだ番号と結果）
    PeekLoaded(u64, Box<Result<Excerpt, String>>),
    PeekInside(bool),
    PeekPreview(PreviewAction),
    PeekClose,
}

/// 変数の欄 1 つ
#[derive(Debug, Clone)]
pub(super) struct VarField {
    pub name: String,
    pub kind: VarKind,
    pub value: String,
    /// 機密値の項目名か（値を覚えない・クリップボードの履歴に残さない）
    pub secret: bool,
}

/// 変数の入力欄
#[derive(Debug, Clone)]
pub(super) struct VarForm {
    text: String,
    vars: Vec<CodeVar>,
    pub fields: Vec<VarField>,
}

impl VarForm {
    fn filled(&self, value: impl Fn(&VarField) -> String) -> String {
        code_vars::fill(&self.text, &self.vars, |name| {
            self.fields
                .iter()
                .find(|field| field.name == name)
                .map(&value)
        })
    }

    /// 写す文字
    pub fn result(&self) -> String {
        self.filled(|field| field.value.clone())
    }
}

/// リンク先から抜き出したもの
#[derive(Debug, Clone)]
pub struct Excerpt {
    pub text: String,
    /// 続きがあるか
    pub more: bool,
}

/// リンク先のプレビュー
pub(super) struct Peek {
    pub title: String,
    area: iced::Rectangle,
    /// 出したときの本文の版（変わったら閉じる）
    version: u64,
    mode: ViewMode,
    pub state: PeekState,
    inside: bool,
}

pub(super) enum PeekState {
    Loading,
    Shown {
        document: Box<Document>,
        preview: PreviewState,
        more: bool,
    },
    Failed(String),
}

/// 枠の中では、図・数式・画像を描かない（リンクに乗っただけで画像のファイルを読みに行かない）
struct NoEmbeds;

impl crate::layout::EmbedLookup for NoEmbeds {
    fn state(&self, _key: &crate::embed::EmbedKey) -> Option<crate::embed::JobState> {
        Some(crate::embed::JobState::Failed(
            crate::embed::EmbedError::Failed("この枠では表示しません".to_owned()),
        ))
    }
}

#[derive(Default)]
pub(super) struct ReadingState {
    masker: Option<Masker>,
    /// `masker` を作ったときの設定
    masked_by: (bool, String),
    pub vars: Option<VarForm>,
    /// 名前ごとの値（ウィンドウを閉じるまで。ファイルに残さない）
    values: HashMap<String, String>,
    /// 右クリックした伏せ字の、元の値の範囲（本文の版と、文書の頭からのバイト）
    pub value: Option<(u64, Range<usize>)>,
    pub peek: Option<Peek>,
    /// リンク先を読む頼みの番号（古い結果を捨てる）
    peek_serial: u64,
}

fn field_id(index: usize) -> iced::widget::Id {
    iced::widget::Id::from(format!("reading-var-{index}"))
}

fn send(message: Reading) -> Message {
    Message::Reading(message)
}

impl App {
    // --- 機密値のマスク（R-06） ---

    /// 伏せるときの判定（オフなら `None`）
    pub(super) fn mask(&self) -> Option<&Masker> {
        self.reading.masker.as_ref()
    }

    /// 設定に合わせて判定を作り直す（`update` の出口と起動時）
    pub(super) fn sync_reading(&mut self) {
        let aid = &self.settings.aid;
        let (on, names) = &self.reading.masked_by;
        if *on != aid.mask_secrets || *names != aid.mask_secret_names.0 {
            self.reading.masked_by = (aid.mask_secrets, aid.mask_secret_names.0.clone());
            self.reading.masker = aid
                .mask_secrets
                .then(|| Masker::new(&aid.mask_secret_names.0))
                .filter(|masker| !masker.is_empty());
            // 伏せる前に選んだ文字を写させない
            self.preview_selection = None;
            self.reading.value = None;
        }
        let (version, mode) = (self.document.version(), self.mode);
        if self
            .reading
            .peek
            .as_ref()
            .is_some_and(|peek| peek.version != version || peek.mode != mode)
        {
            self.close_peek();
        }
    }

    pub(super) fn toggle_mask(&mut self) {
        self.settings.aid.mask_secrets = !self.settings.aid.mask_secrets;
        self.touch_settings_now();
        if self.settings.aid.mask_secrets
            && Masker::new(&self.settings.aid.mask_secret_names.0).is_empty()
        {
            self.notice = Some(notice::Notice::plain(
                "マスクする項目名が設定されていません（設定の「プレビュー」で追加できます）"
                    .to_owned(),
            ));
        }
    }

    /// 画面に出しているとおりの原文（WYSIWYG で伏せているときだけ伏せ字にする）。伏せたかも返す
    fn shown_slice(&self, range: Range<usize>) -> (String, bool) {
        let rope = self.document.text();
        let mask = self.mask().filter(|_| self.mode == ViewMode::Wysiwyg);
        let Some(mask) = mask else {
            return (rope.byte_slice(range).to_string(), false);
        };
        let mut out = String::new();
        let mut at = range.start;
        let blocks = self.document.blocks();
        let first = blocks.partition_point(|block| block.bytes.end <= range.start);
        for block in blocks[first..]
            .iter()
            .take_while(|block| block.bytes.start < range.end)
        {
            let source = rope.byte_slice(block.bytes.clone()).to_string();
            let Some(masked) = mask.mask_block(block, &source) else {
                continue;
            };
            for value in masked.values() {
                let (from, to) = (
                    block.bytes.start + value.start,
                    block.bytes.start + value.end,
                );
                if to <= range.start || from >= range.end {
                    continue;
                }
                out.push_str(&rope.byte_slice(at..from.max(at)).to_string());
                out.push_str(MASK);
                at = to.min(range.end);
            }
        }
        let hidden = !out.is_empty();
        out.push_str(&rope.byte_slice(at..range.end).to_string());
        (out, hidden)
    }

    /// WYSIWYG で伏せた値を含む所を写すときの文字。含まなければ `None`（ふだんの道で写す）
    pub(super) fn masked_copy(&self) -> Option<String> {
        self.mask().filter(|_| self.mode == ViewMode::Wysiwyg)?;
        let range = match self.selected() {
            Some(range) => range,
            None if self.settings.line_copy => {
                let rope = self.document.text();
                let line = self
                    .editor
                    .cursor_line
                    .min(rope.len_lines().saturating_sub(1));
                let start = rope.line_to_byte(line);
                start..start + rope.line(line).len_bytes()
            }
            None => return None,
        };
        let (text, hidden) = self.shown_slice(range);
        hidden.then_some(text)
    }

    /// 切り取りを断る（伏せ字を写して元の値を消すと、値が失われる）
    pub(super) fn refuse_masked_cut(&mut self) -> bool {
        if self.masked_copy().is_none() {
            return false;
        }
        self.notice = Some(notice::Notice::plain(
            "マスクした値を含む範囲は切り取れません。「機密値をマスク」をオフにしてから切り取ってください"
                .to_owned(),
        ));
        true
    }

    /// 伏せ字の元の値だけを写す
    fn copy_value(&mut self) {
        let Some((version, range)) = self.reading.value.take() else {
            return;
        };
        if version != self.document.version() {
            return;
        }
        let value = self.document.text().byte_slice(range).to_string();
        self.notice = Some(notice::Notice::plain(match write_secret(&value) {
            Ok(()) => "値をコピーしました（クリップボードの履歴には残しません）".to_owned(),
            Err(error) => format!("値をコピーできません: {error}"),
        }));
    }

    // --- コードブロックの変数（R-05） ---

    /// コードブロックを写す。変数があれば入力欄を出す
    pub(super) fn copy_code_text(&mut self, code: String) -> Task<Message> {
        let code = match self
            .mask()
            .and_then(|mask| mask.mask(&BlockKind::Code { language: None }, &code))
        {
            Some(masked) => {
                self.notice = Some(notice::Notice::plain(format!(
                    "マスクした値は {MASK} のままコピーします"
                )));
                masked.text
            }
            None => code,
        };
        let vars = if self.settings.aid.code_variables {
            code_vars::find(&code)
        } else {
            Vec::new()
        };
        if vars.is_empty() {
            return iced::clipboard::write(code);
        }
        let names = Masker::new(&self.settings.aid.mask_secret_names.0);
        let fields: Vec<VarField> = code_vars::fields(&vars)
            .into_iter()
            .map(|(name, kind)| {
                let kept = self.reading.values.get(&name).cloned();
                let value = match &kind {
                    VarKind::Free => kept.unwrap_or_default(),
                    VarKind::Default(value) => kept.unwrap_or_else(|| value.clone()),
                    VarKind::Choice(choices) => kept
                        .filter(|kept| choices.contains(kept))
                        .unwrap_or_default(),
                };
                VarField {
                    secret: names.is_name(&name),
                    name,
                    kind,
                    value,
                }
            })
            .collect();
        let first = fields
            .iter()
            .position(|field| !matches!(field.kind, VarKind::Choice(_)));
        self.reading.vars = Some(VarForm {
            text: code,
            vars,
            fields,
        });
        self.close_peek();
        match first {
            Some(index) => focus(index),
            // 打つ欄が無い。本文の Enter を奪わないよう焦点だけ外す
            None => iced::advanced::widget::operate(
                iced::advanced::widget::operation::focusable::unfocus(),
            ),
        }
    }

    fn copy_vars(&mut self, raw: bool) -> Task<Message> {
        let Some(form) = self.reading.vars.take() else {
            return Task::none();
        };
        let back = self.focus_editor();
        if raw {
            return Task::batch([iced::clipboard::write(form.text), back]);
        }
        let result = form.result();
        let mut secret = false;
        for field in form.fields {
            if field.secret {
                secret |= !field.value.is_empty();
            } else if field.value.is_empty() {
                self.reading.values.remove(&field.name);
            } else {
                self.reading.values.insert(field.name, field.value);
            }
        }
        if !secret {
            return Task::batch([iced::clipboard::write(result), back]);
        }
        if let Err(error) = write_secret(&result) {
            self.notice = Some(notice::Notice::plain(format!("コピーできません: {error}")));
        }
        back
    }

    /// 次・前の、打てる欄へ
    fn var_step(&self, id: Option<iced::widget::Id>, back: bool) -> Task<Message> {
        let Some(form) = &self.reading.vars else {
            return Task::none();
        };
        let typed: Vec<usize> = (0..form.fields.len())
            .filter(|index| !matches!(form.fields[*index].kind, VarKind::Choice(_)))
            .collect();
        if typed.is_empty() {
            return Task::none();
        }
        let now = id.and_then(|id| typed.iter().position(|index| field_id(*index) == id));
        let next = match (now, back) {
            (None, false) => 0,
            (None, true) => typed.len() - 1,
            (Some(at), false) => (at + 1) % typed.len(),
            (Some(at), true) => (at + typed.len() - 1) % typed.len(),
        };
        focus(typed[next])
    }

    /// 変数の入力欄（本文の上に浮かべる）
    pub(super) fn vars_view<'a>(&'a self, form: &'a VarForm) -> Element<'a, Message> {
        let mut fields = column![].spacing(8);
        for (index, field) in form.fields.iter().enumerate() {
            let input: Element<'a, Message> = match &field.kind {
                VarKind::Choice(choices) => fluent::pick_list(
                    choices.as_slice(),
                    Some(field.value.clone()).filter(|value| !value.is_empty()),
                    move |value: String| send(Reading::VarInput(index, value)),
                )
                .placeholder("選択してください")
                .text_size(12)
                .into(),
                VarKind::Free | VarKind::Default(_) => {
                    fluent::text_input("空のままなら変数を残します", &field.value)
                        .id(field_id(index))
                        .secure(field.secret && self.mask().is_some())
                        .on_input(move |value| send(Reading::VarInput(index, value)))
                        .on_submit(send(Reading::VarCopy))
                        .size(12)
                        .width(Length::Fill)
                        .into()
                }
            };
            fields = fields.push(
                row![
                    text(field.name.as_str())
                        .size(12)
                        .width(Length::Fixed(140.0)),
                    input
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center),
            );
        }
        let shown = self.vars_shown(form);
        let body = column![
            text("変数に値を入力してコピー").size(13),
            container(fluent::scrollable(
                container(fields).padding(iced::Padding::ZERO.right(14)),
            ))
            .max_height(240.0),
            container(fluent::scrollable(
                container(
                    text(shown)
                        .size(12)
                        .font(iced::Font::MONOSPACE)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                )
                .padding(8)
                .width(Length::Fill),
            ))
            .style(container::bordered_box)
            .width(Length::Fill)
            .max_height(140.0),
            row![
                button(text("コピー").size(12))
                    .padding([4, 14])
                    .style(fluent::accent)
                    .on_press(send(Reading::VarCopy)),
                button(text("そのままコピー").size(12))
                    .padding([4, 10])
                    .style(fluent::standard)
                    .on_press(send(Reading::VarCopyRaw)),
                button(text("キャンセル").size(12))
                    .padding([4, 10])
                    .style(fluent::standard)
                    .on_press(send(Reading::VarClose)),
            ]
            .spacing(8),
        ]
        .spacing(10);
        container(body).padding(10).width(Length::Fill).into()
    }

    /// 入力欄の下に見せる結果（伏せているときは、機密値の欄を伏せ字で）
    pub(super) fn vars_shown(&self, form: &VarForm) -> String {
        let hide = self.mask().is_some();
        form.filled(|field| {
            if hide && field.secret && !field.value.is_empty() {
                MASK.to_owned()
            } else {
                field.value.clone()
            }
        })
    }

    // --- リンク先のプレビュー（R-07） ---

    pub(super) fn close_peek(&mut self) {
        self.reading.peek = None;
        // 読んでいる途中のものも捨てる
        self.reading.peek_serial += 1;
    }

    /// リンクから離れた・別のリンクに乗った。**枠の中か、リンクの行の枠の幅の中にいるなら閉じない**
    pub(super) fn left_link(&mut self) {
        if !self.reading.peek.as_ref().is_some_and(|peek| peek.inside) {
            self.close_peek();
        }
    }

    /// リンクの上で止まった
    pub(super) fn rest_on_link(
        &mut self,
        block: usize,
        clicked: &str,
        area: iced::Rectangle,
    ) -> Task<Message> {
        if !self.settings.aid.link_preview || self.editing_blocked() || self.open_menu.is_some() {
            return Task::none();
        }
        // 同じ行の別のリンクへ移ったときは、枠の層がそのまま残り、`on_enter` は届かない。入っていることを引き継ぐ
        let inside = self.reading.peek.as_ref().is_some_and(|peek| peek.inside);
        self.close_peek();
        if let Some(label) = note_label(clicked) {
            if let Some(note) = self.footnote_text(label) {
                self.show_peek(format!("脚注「^{label}」"), area, Ok(note), inside);
                return Task::none();
            }
        }
        let Some(target) = self.preview_link_target(block, clicked.trim()) else {
            return Task::none();
        };
        let (path, anchor) = match navigate::classify(&target) {
            Target::Anchor(anchor) => (String::new(), Some(anchor)),
            Target::External(_) => return Task::none(),
            Target::File { path, anchor } => (path, anchor),
        };
        let resolved = if path.is_empty() {
            None
        } else {
            match self.resolve_link(&path) {
                Some(resolved) => Some(resolved),
                None => return Task::none(),
            }
        };
        let own = self.meta.path.as_deref();
        match resolved.filter(|resolved| Some(resolved.as_path()) != own) {
            // この文書の見出し（編集中の内容から）
            None => {
                let anchor = anchor.unwrap_or_default();
                if anchor.is_empty() && path.is_empty() {
                    return Task::none();
                }
                let title = if anchor.is_empty() {
                    self.meta.display_title()
                } else {
                    format!("#{anchor}")
                };
                let found = excerpt(
                    &self.document,
                    Some(anchor.as_str()).filter(|a| !a.is_empty()),
                );
                self.show_peek(
                    title,
                    area,
                    found.ok_or_else(|| format!("見出し「#{anchor}」が見つかりません")),
                    inside,
                );
                Task::none()
            }
            Some(resolved) => {
                if !crate::io::is_markdown(&resolved) || !may_read(&resolved, own) {
                    return Task::none();
                }
                let mut title = resolved
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if let Some(anchor) = &anchor {
                    title.push('#');
                    title.push_str(anchor);
                }
                self.reading.peek = Some(self.new_peek(title, area, PeekState::Loading));
                let serial = self.reading.peek_serial;
                let (sender, receiver) = iced::futures::channel::oneshot::channel();
                std::thread::spawn(move || {
                    let _ = sender.send(read_excerpt(&resolved, anchor.as_deref()));
                });
                Task::perform(
                    async move {
                        Box::new(
                            receiver
                                .await
                                .unwrap_or_else(|_| Err("リンク先を読み込めません".to_owned())),
                        )
                    },
                    move |result| send(Reading::PeekLoaded(serial, result)),
                )
            }
        }
    }

    fn new_peek(&self, title: String, area: iced::Rectangle, state: PeekState) -> Peek {
        let title = self.masked_line(&title);
        Peek {
            title,
            area,
            version: self.document.version(),
            mode: self.mode,
            state,
            inside: false,
        }
    }

    fn show_peek(
        &mut self,
        title: String,
        area: iced::Rectangle,
        found: Result<Excerpt, String>,
        inside: bool,
    ) {
        self.reading.peek = Some(Peek {
            inside,
            ..self.new_peek(title, area, peek_state(found))
        });
    }

    /// 1 行の文字を、画面に出すときの形にする（URL の中の `?token=値` など）
    pub(super) fn masked_line(&self, line: &str) -> String {
        self.mask()
            .and_then(|mask| mask.mask(&BlockKind::Paragraph, line))
            .map_or_else(|| line.to_owned(), |masked| masked.text)
    }

    /// 脚注の内容（定義の行と、続く字下げの行・つながった行）
    fn footnote_text(&self, label: &str) -> Option<Excerpt> {
        let first = self.footnote_line(label)?;
        let head = self.line_text(first);
        let mut lines = vec![head.split_once("]:")?.1.trim().to_owned()];
        let total = self.document.text().len_lines();
        let mut blank = false;
        let mut more = false;
        for number in first + 1..total {
            let line = self.line_text(number);
            if line.trim().is_empty() {
                blank = true;
                continue;
            }
            let indented = line.starts_with("    ") || line.starts_with('\t');
            if (blank && !indented) || navigate::definition_in(&line).is_some() {
                break;
            }
            if lines.len() >= PEEK_LINES {
                more = true;
                break;
            }
            if std::mem::take(&mut blank) {
                lines.push(String::new());
            }
            lines.push(
                line.strip_prefix("    ")
                    .or_else(|| line.strip_prefix('\t'))
                    .unwrap_or(&line)
                    .to_owned(),
            );
        }
        Some(Excerpt {
            text: lines.join("\n"),
            more,
        })
    }

    fn peek_height(&self, peek: &Peek) -> f32 {
        let body = match &peek.state {
            PeekState::Shown { document, .. } => document.heights().total() + 12.0,
            _ => 24.0,
        };
        let most = PEEK_HEIGHT.min(self.window_height * 0.45);
        PEEK_HEAD + body.clamp(24.0, most.max(24.0))
    }

    /// 枠（ウィンドウ全体に重ねる層）。読み込み中は出さない
    pub(super) fn peek_layer(&self) -> Option<Element<'_, Message>> {
        let peek = self.reading.peek.as_ref()?;
        let body: Element<'_, Message> = match &peek.state {
            PeekState::Loading => return None,
            PeekState::Failed(reason) => text(reason.as_str()).size(12).into(),
            PeekState::Shown {
                document, preview, ..
            } => PreviewView::new(document, preview, |action| {
                send(Reading::PeekPreview(action))
            })
            .zoom(super::preview_factor(&self.settings) * 0.9)
            .colors(self.preview_colors())
            .embeds(&NoEmbeds)
            .mask(self.mask())
            .into(),
        };
        let more = matches!(peek.state, PeekState::Shown { more: true, .. });
        let width = PEEK_WIDTH.min((self.window_width - 24.0).max(200.0));
        let height = self.peek_height(peek);
        let x = (peek.area.x - 24.0).clamp(4.0, (self.window_width - width - 4.0).max(4.0));
        // **リンクの行に接して置く**（隙間があると、枠へ移る途中で閉じる）
        let below = peek.area.y + peek.area.height;
        let under = below + height <= self.window_height - 4.0;
        // **リンクの行も、枠の幅の分だけ枠のうちとみなす**（v5.3.0）。短いリンクから横へ出て枠へ下りても閉じない。
        // 何も描かず、押下も下の本文へ通す
        let strip = iced::widget::Space::new()
            .width(Length::Fixed(width))
            .height(Length::Fixed(peek.area.height));
        let y = if under {
            peek.area.y
        } else {
            (peek.area.y - height).max(0.0)
        };
        let title = if more {
            format!("{}（先頭の {PEEK_LINES} 行）", peek.title)
        } else {
            peek.title.clone()
        };
        let card = container(column![
            container(
                text(title)
                    .size(11)
                    .wrapping(iced::widget::text::Wrapping::None)
            )
            .padding([5, 8])
            .height(Length::Fixed(PEEK_HEAD))
            .clip(true),
            container(body)
                .padding([0, 6])
                .width(Length::Fill)
                .height(Length::Fill),
        ])
        .style(fluent::card)
        .width(Length::Fixed(width))
        .height(Length::Fixed(height));
        let card = iced::widget::opaque(card);
        let whole = if under {
            column![strip, card]
        } else {
            column![card, strip]
        };
        Some(
            column![
                iced::widget::Space::new().height(Length::Fixed(y)),
                row![
                    iced::widget::Space::new().width(Length::Fixed(x)),
                    iced::widget::mouse_area(whole)
                        .on_enter(send(Reading::PeekInside(true)))
                        .on_exit(send(Reading::PeekInside(false))),
                ],
            ]
            .into(),
        )
    }

    fn peek_preview(&mut self, action: PreviewAction) {
        let Some(height) = self
            .reading
            .peek
            .as_ref()
            .map(|peek| self.peek_height(peek) - PEEK_HEAD)
        else {
            return;
        };
        let Some(PeekState::Shown {
            document, preview, ..
        }) = self.reading.peek.as_mut().map(|peek| &mut peek.state)
        else {
            return;
        };
        match action {
            PreviewAction::Scrolled(delta) => {
                preview.anchor = preview.anchor.scrolled(delta, document.heights(), height);
            }
            PreviewAction::Measured { updates, .. } => document.set_heights(&updates),
            // **枠の中のリンクは押しても乗っても何もしない**
            _ => {}
        }
    }

    /// `Message::Reading` を受ける
    pub(super) fn reading(&mut self, message: Reading) -> Task<Message> {
        match message {
            Reading::VarInput(index, value) => {
                if let Some(field) = self
                    .reading
                    .vars
                    .as_mut()
                    .and_then(|form| form.fields.get_mut(index))
                {
                    field.value = value
                        .chars()
                        .filter(|c| !matches!(c, '\n' | '\r'))
                        .collect();
                }
            }
            Reading::VarTab { back } => {
                return iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::find_focused(),
                )
                .collect()
                .map(move |found| {
                    send(Reading::VarFocused {
                        id: found.into_iter().next(),
                        back,
                    })
                });
            }
            Reading::VarFocused { id, back } => return self.var_step(id, back),
            Reading::VarCopy => return self.copy_vars(false),
            Reading::VarCopyRaw => return self.copy_vars(true),
            Reading::VarClose => {
                self.reading.vars = None;
                return self.focus_editor();
            }
            Reading::CopyValue => self.copy_value(),
            Reading::ExportMask(on) => {
                if let Some(dialog) = &mut self.export_dialog {
                    dialog.mask = on;
                }
            }
            Reading::PeekLoaded(serial, result) => {
                if serial == self.reading.peek_serial {
                    if let Some(peek) = &mut self.reading.peek {
                        peek.state = peek_state(*result);
                    }
                }
            }
            Reading::PeekInside(true) => {
                if let Some(peek) = &mut self.reading.peek {
                    peek.inside = true;
                }
            }
            Reading::PeekInside(false) | Reading::PeekClose => self.close_peek(),
            Reading::PeekPreview(action) => self.peek_preview(action),
        }
        Task::none()
    }

    /// 入力欄・枠を出している間の打鍵
    pub(super) fn reading_keys(&self) -> iced::Subscription<Message> {
        if self.reading.vars.is_none() {
            return iced::Subscription::none();
        }
        iced::event::listen_with(|event, status, _window| {
            use iced::keyboard::key::Named;
            let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                ref key, modifiers, ..
            }) = event
            else {
                return None;
            };
            match key.as_ref() {
                iced::keyboard::Key::Named(Named::Tab) => Some(send(Reading::VarTab {
                    back: modifiers.shift(),
                })),
                // 欄に焦点があれば、欄が受け取る（`on_submit`）
                iced::keyboard::Key::Named(Named::Enter)
                    if status == iced::event::Status::Ignored =>
                {
                    Some(send(Reading::VarCopy))
                }
                _ => None,
            }
        })
    }
}

fn focus(index: usize) -> Task<Message> {
    iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::focus(
        field_id(index),
    ))
}

fn peek_state(found: Result<Excerpt, String>) -> PeekState {
    match found {
        Ok(found) => PeekState::Shown {
            document: Box::new(Document::from_text(found.text)),
            preview: PreviewState::default(),
            more: found.more,
        },
        Err(reason) => PeekState::Failed(reason),
    }
}

/// 脚注の印（`[^1]`・`^1`）の名前
fn note_label(clicked: &str) -> Option<&str> {
    let inner = clicked.trim();
    let inner = inner
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(inner);
    inner.strip_prefix('^').filter(|label| !label.is_empty())
}

/// 文書の頭か、見出しの節の頭から抜き出す。見出しが無ければ `None`
fn excerpt(document: &Document, anchor: Option<&str>) -> Option<Excerpt> {
    let rope = document.text();
    let line_of = |line: usize| {
        let text = rope.line(line).to_string();
        text.trim_end_matches(['\n', '\r']).to_owned()
    };
    let total = rope.len_lines();
    let (from, end) = match anchor {
        None => (0, total),
        Some(anchor) => {
            let headings: Vec<(usize, u8)> = document
                .headings()
                .map(|(_, level, block)| (block.start_line, level))
                .collect();
            let titles: Vec<String> = headings
                .iter()
                .map(|(line, _)| navigate::heading_title(&line_of(*line)))
                .collect();
            let slugs = navigate::unique_slugs(&titles);
            let (lower, slug) = (anchor.to_lowercase(), navigate::slug(anchor));
            let at = slugs
                .iter()
                .position(|name| *name == lower)
                .or_else(|| slugs.iter().position(|name| *name == slug))?;
            let (from, level) = headings[at];
            let end = headings[at + 1..]
                .iter()
                .find(|(_, next)| *next <= level)
                .map_or(total, |(line, _)| *line);
            (from, end)
        }
    };
    let to = end.min(from + PEEK_LINES);
    let text = (from..to).map(line_of).collect::<Vec<_>>().join("\n");
    let more = (to..end.min(to + 200)).any(|line| !line_of(line).trim().is_empty());
    Some(Excerpt { text, more })
}

/// リンク先のファイルを読んで抜き出す（別スレッド）
fn read_excerpt(path: &Path, anchor: Option<&str>) -> Result<Excerpt, String> {
    let metadata = std::fs::metadata(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            "ファイルが見つかりません".to_owned()
        } else {
            format!("ファイルを読み込めません: {error}")
        }
    })?;
    if !metadata.is_file() {
        return Err("ファイルではありません".to_owned());
    }
    let file = crate::io::load_head(path, None, PEEK_BYTES)
        .map_err(|error| format!("ファイルを読み込めません: {error}"))?;
    let truncated = file.truncated.is_some();
    let anchor = anchor.filter(|anchor| !anchor.is_empty());
    let document = Document::from_text(file.text);
    excerpt(&document, anchor).ok_or_else(|| {
        let anchor = anchor.unwrap_or_default();
        if truncated {
            format!("先頭の 1 MB の範囲に、見出し「#{anchor}」が見つかりません")
        } else {
            format!("見出し「#{anchor}」が見つかりません")
        }
    })
}

/// ファイルのある所
#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    Local,
    /// ネットワークの共有（`\\サーバー\共有` か、割り当てたドライブ）
    Share(String),
    /// デバイスなど、読ませないもの
    Refused,
}

#[cfg(windows)]
fn place_of(path: &Path) -> Place {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Place::Local;
    };
    match prefix.kind() {
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => Place::Share(
            format!(
                r"\\{}\{}",
                server.to_string_lossy(),
                share.to_string_lossy()
            )
            .to_lowercase(),
        ),
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            let root: [u16; 4] = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
            // SAFETY: 終端のある 3 文字のドライブの根を渡すだけ
            let kind =
                unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) };
            // `DRIVE_REMOTE`
            if kind == 4 {
                Place::Share(char::from(letter.to_ascii_lowercase()).to_string())
            } else {
                Place::Local
            }
        }
        Prefix::Verbatim(_) | Prefix::DeviceNS(_) => Place::Refused,
    }
}

#[cfg(not(windows))]
fn place_of(_path: &Path) -> Place {
    Place::Local
}

/// ポインターを置いただけで触ってよいファイルか（R-07）。
///
/// **`\\サーバー名\…` へ接続すると、Windows の認証情報が相手へ送られることがある。** 開いている文書と
/// 同じ共有の中だけを許す。手元のパスでも、途中のシンボリックリンクがネットワークを指していれば断る
pub(super) fn may_read(target: &Path, document: Option<&Path>) -> bool {
    match place_of(target) {
        Place::Refused => false,
        Place::Share(share) => {
            document.is_some_and(|document| place_of(document) == Place::Share(share))
        }
        Place::Local => !target.ancestors().any(|part| {
            std::fs::read_link(part).is_ok_and(|to| {
                let to = part
                    .parent()
                    .map_or_else(|| to.clone(), |dir| dir.join(&to));
                place_of(&to) != Place::Local
            })
        }),
    }
}

/// クリップボードへ書く。**OS のクリップボードの履歴とクラウドの同期に残さない**
fn write_secret(value: &str) -> Result<(), String> {
    thread_local! {
        /// X11 では、置いた側が持ち続けないと中身が消える
        static HOLDER: std::cell::RefCell<Option<arboard::Clipboard>> =
            const { std::cell::RefCell::new(None) };
    }
    HOLDER.with_borrow_mut(|held| {
        let clipboard = match held {
            Some(clipboard) => clipboard,
            None => held.insert(
                super::features::retry_clipboard(arboard::Clipboard::new)
                    .map_err(|error| error.to_string())?,
            ),
        };
        super::features::retry_clipboard(|| {
            #[cfg(target_os = "macos")]
            use arboard::SetExtApple as _;
            #[cfg(all(unix, not(target_os = "macos")))]
            use arboard::SetExtLinux as _;
            #[cfg(windows)]
            use arboard::SetExtWindows as _;
            let set = clipboard.set();
            #[cfg(windows)]
            let set = set.exclude_from_monitoring().exclude_from_cloud();
            set.exclude_from_history().text(value.to_owned())
        })
        .map_err(|error| error.to_string())
    })
}

/// 出力に使う、伏せ字にした文書（R-06）。**元の値を持たない文書を作ってから出力する**ので、
/// 本文・属性・しおり・PDF の文字情報・PPTX のノートのどこにも残らない
pub(super) fn masked_document(document: &Document, masker: &Masker) -> Document {
    Document::plain_text(
        crate::mask::mask_document(document, masker),
        document.is_plain(),
    )
}

/// 伏せる前の文書のブロックの番号を、伏せた文書の番号に直す（行の数は変わらない）
pub(super) fn same_block(from: &Document, to: &Document, block: usize) -> usize {
    let Some(line) = from.blocks().get(block).map(|block| block.start_line) else {
        return block;
    };
    to.blocks()
        .iter()
        .position(|block| block.start_line == line)
        .unwrap_or(block)
}

impl App {
    /// リンクのパスを解決する。文書を保存していない相対パスは `None`
    pub(super) fn resolve_link(&self, path: &str) -> Option<PathBuf> {
        let candidate = PathBuf::from(path);
        let resolved = if candidate.is_absolute() {
            candidate
        } else {
            self.meta.base_dir()?.join(candidate)
        };
        // `./` を落とす
        Some(resolved.components().collect())
    }
}

/// 試験用の操作口に見せるもの
impl App {
    /// 本文のリンク（ブロックの番号・見えている文字）。頭の 200 個まで
    pub(super) fn preview_links(&self) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        for (index, block) in self.document.blocks().iter().enumerate().take(2000) {
            if matches!(block.kind, BlockKind::Code { .. } | BlockKind::Plain) {
                continue;
            }
            for line in block.start_line..block.start_line + block.line_count {
                let content = self.line_text(line);
                for link in navigate::links_in(&content) {
                    let source = &content[link.range.clone()];
                    let shown = if matches!(link.kind, navigate::LinkKind::Footnote { .. }) {
                        source
                    } else {
                        source
                            .strip_prefix('[')
                            .and_then(|rest| rest.split(']').next())
                            .unwrap_or(source)
                    };
                    out.push((index, shown.to_owned()));
                    if out.len() >= 200 {
                        return out;
                    }
                }
            }
        }
        out
    }

    pub(super) fn peek_report(&self) -> serde_json::Value {
        use serde_json::json;
        match &self.reading.peek {
            None => serde_json::Value::Null,
            Some(peek) => match &peek.state {
                PeekState::Loading => json!({ "title": peek.title, "loading": true }),
                PeekState::Failed(reason) => json!({ "title": peek.title, "error": reason }),
                PeekState::Shown { document, more, .. } => json!({
                    "title": peek.title,
                    "text": document.text().to_string(),
                    "more": more,
                }),
            },
        }
    }
}

#[cfg(test)]
mod tests;

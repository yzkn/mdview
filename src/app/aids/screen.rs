//! 編集画面の見え方（v3.5.0）: キャレットの送り方・いまの段落以外を薄くする（R-11）・見出しの固定表示（R-12）

use std::ops::Range;

use iced::widget::{button, column, container, text};
use iced::{Element, Length};

use super::super::fold::Heading;
use super::super::App;
use super::Aid;
use crate::io::aid_settings::{CaretScroll, DimParagraphs};
use crate::render::{Message, ViewMode};

/// 段落を探す幅（行。上下それぞれ）。**空行の無い長い文書で描くたびに全部を見ない**
const PARAGRAPH_SCAN: usize = 2000;
/// 上下に保つ余白（段）
const SCROLL_MARGIN: usize = 3;

/// 画面の上端の行が属する見出しのうち、画面の外（上）にあるもの。外側から順に、深いほう `max` 個
pub(super) fn sticky_chain(headings: &[Heading], top_line: usize, max: usize) -> Vec<Heading> {
    let mut chain: Vec<Heading> = Vec::new();
    for heading in headings {
        if heading.line >= top_line {
            break;
        }
        while chain.last().is_some_and(|last| last.level >= heading.level) {
            chain.pop();
        }
        chain.push(*heading);
    }
    let skip = chain.len().saturating_sub(max);
    chain.split_off(skip)
}

impl App {
    /// キャレットの送り方（R-11）
    pub(in crate::app) fn caret_scroll_mode(&self) -> crate::render::CaretScroll {
        match self.settings.aid.caret_scroll {
            CaretScroll::Edge => crate::render::CaretScroll::Edge,
            CaretScroll::Margin => crate::render::CaretScroll::Margin(SCROLL_MARGIN),
            CaretScroll::Center => crate::render::CaretScroll::Center,
        }
    }

    /// 薄くしない行（キャレットのある段落）。薄くしないなら `None`（R-11）
    pub(in crate::app) fn dim_lines(&self) -> Option<Range<usize>> {
        let on = match self.settings.aid.dim_paragraphs {
            DimParagraphs::Off => false,
            DimParagraphs::Focus => self.focus_mode,
            DimParagraphs::Always => true,
        };
        if !on || self.is_multi() {
            return None;
        }
        let rope = self.document.text();
        let total = rope.len_lines();
        let line = self.editor.cursor_line.min(total.saturating_sub(1));
        let blank = |line: usize| rope.line(line).chars().all(char::is_whitespace);
        if blank(line) {
            return Some(line..line + 1);
        }
        let mut top = line;
        while top > 0 && line - top < PARAGRAPH_SCAN && !blank(top - 1) {
            top -= 1;
        }
        let mut bottom = line;
        while bottom + 1 < total && bottom - line < PARAGRAPH_SCAN && !blank(bottom + 1) {
            bottom += 1;
        }
        Some(top..bottom + 1)
    }

    /// 上端に出す見出し（R-12。Markdown の編集画面だけ）
    fn sticky_headings(&self) -> Vec<Heading> {
        if !self.settings.aid.sticky_headings
            || self.document.is_plain()
            || self.mode == ViewMode::Wysiwyg
        {
            return Vec::new();
        }
        let max = self.settings.aid.sticky_headings_max.clamp(1, 6) as usize;
        sticky_chain(&self.fold_headings, self.editor.top_line, max)
    }

    /// 編集画面の上端に重ねる見出しの帯（R-12）。出すものが無ければ `None`
    pub(in crate::app) fn sticky_view(&self) -> Option<Element<'_, Message>> {
        let chain = self.sticky_headings();
        if chain.is_empty() {
            return None;
        }
        let size = self.editor_sizes().0;
        let rows = column(chain.iter().map(|heading| {
            let title = self.line_text(heading.line);
            let indent = f32::from(heading.level.saturating_sub(1)) * 12.0;
            button(
                text(title.trim().to_owned())
                    .size(size)
                    .font(self.editor_font()),
            )
            .padding(iced::Padding {
                top: 1.0,
                bottom: 1.0,
                left: 8.0 + indent,
                right: 8.0,
            })
            .width(Length::Fill)
            .style(button::text)
            .on_press(Message::Aid(Aid::StickyJump(heading.line)))
            .into()
        }));
        Some(
            container(rows)
                .width(Length::Fill)
                .style(|theme: &iced::Theme| {
                    let palette = theme.extended_palette();
                    container::Style {
                        background: Some(palette.background.weak.color.into()),
                        border: iced::Border {
                            color: palette.background.strong.color,
                            width: 1.0,
                            radius: 0.0.into(),
                        },
                        ..container::Style::default()
                    }
                })
                .into(),
        )
    }

    /// 固定表示の見出しを押した。その見出しを画面のいちばん上にする（R-12）
    pub(super) fn sticky_jump(&mut self, line: usize) {
        self.go_to(line, 0);
        self.set_top_line(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heading(line: usize, level: u8) -> Heading {
        Heading {
            line,
            level,
            revision: line as u64,
        }
    }

    #[test]
    fn the_chain_holds_the_headings_above_the_screen() {
        let headings = [
            heading(0, 1),
            heading(5, 2),
            heading(10, 3),
            heading(20, 2),
            heading(30, 3),
        ];
        let lines = |chain: Vec<Heading>| chain.iter().map(|h| h.line).collect::<Vec<_>>();
        assert_eq!(lines(sticky_chain(&headings, 0, 3)), Vec::<usize>::new());
        assert_eq!(lines(sticky_chain(&headings, 12, 3)), vec![0, 5, 10]);
        // 同じ深さの次の見出しで入れ替わる
        assert_eq!(lines(sticky_chain(&headings, 25, 3)), vec![0, 20]);
        // 出す数を超えたら深いほうを残す
        assert_eq!(lines(sticky_chain(&headings, 12, 2)), vec![5, 10]);
    }
}

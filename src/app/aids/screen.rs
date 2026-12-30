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

/// 帯の 1 段の上下の余白
const BAND_PADDING: f32 = 1.0;
/// 帯に隠れない位置を探すときの、上へ送る段の上限（帯は 6 段まで。行間が狭いと段が増える）
const BAND_ROWS_MAX: usize = 16;

/// `count` 個の見出しの帯が隠す、本文の段の数。**1 段の 1 割までのはみ出しは数えない**（行の余白に収まる）
fn band_rows(count: usize, text_size: f32, line_height: f32) -> usize {
    let row = iced::widget::text::LineHeight::default()
        .to_absolute(text_size.into())
        .0
        + BAND_PADDING * 2.0;
    (count as f32 * row / line_height.max(text_size) - 0.1)
        .ceil()
        .max(0.0) as usize
}

/// 見出しの帯の地の色。`base` を `background` に `percent`（0〜100）だけ混ぜる。
///
/// **透かさずに淡くする。** 帯は本文の上に重ねるので、本当に透かすと下の行の字が
/// 見出しの字と重なって読めなくなる。地の色と混ぜれば、透かしたのと同じ淡さで不透明のまま出せる
pub(super) fn band_color(base: iced::Color, background: iced::Color, percent: u32) -> iced::Color {
    let t = percent.min(100) as f32 / 100.0;
    let mix = |under: f32, over: f32| under + (over - under) * t;
    iced::Color::from_rgb(
        mix(background.r, base.r),
        mix(background.g, base.g),
        mix(background.b, base.b),
    )
}

/// 編集画面に見出しの帯を重ねる（R-12）。**帯が無くても同じ形（`stack`）で返す。**
///
/// 帯の有無で `editor` と `stack![editor, 帯]` を出し分けると、先頭の見出しをまたいで
/// スクロールするたびにエディタの位置のウィジェットの種類が変わる。iced は種類が違うと
/// 状態を作り直すため、キャレットの控え（`last_caret`）が消えて「キャレットが動いた」と
/// みなされ、**キャレットの位置へ飛んでいた**（タッチパッドで上へ送ると末尾へ戻る・少し下へずれる）
pub(in crate::app) fn with_sticky<'a>(
    editor: Element<'a, Message>,
    sticky: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let sticky = sticky.unwrap_or_else(|| iced::widget::Space::new().into());
    iced::widget::stack![editor, column![sticky].width(Length::Fill)].into()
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
    fn sticky_headings(&self, top_line: usize) -> Vec<Heading> {
        if !self.settings.aid.sticky_headings
            || self.document.is_plain()
            || self.mode == ViewMode::Wysiwyg
        {
            return Vec::new();
        }
        let max = self.settings.aid.sticky_headings_max.clamp(1, 6) as usize;
        sticky_chain(&self.fold_headings, top_line, max)
    }

    /// 編集画面の上端に重ねる見出しの帯（R-12）。出すものが無ければ `None`
    pub(in crate::app) fn sticky_view(&self) -> Option<Element<'_, Message>> {
        let chain = self.sticky_headings(self.editor.top_line);
        if chain.is_empty() {
            return None;
        }
        let size = self.editor_sizes().0;
        // 色は設定から。空・読めなければ配色の強調色（ボタンの色）
        let chosen = crate::io::palette::parse_hex(&self.settings.aid.sticky_headings_color);
        let percent = self.settings.aid.sticky_headings_opacity;
        let rows = column(chain.iter().map(|heading| {
            let title = self.line_text(heading.line);
            let indent = f32::from(heading.level.saturating_sub(1)) * 12.0;
            button(
                text(title.trim().to_owned())
                    .size(size)
                    .font(self.editor_font()),
            )
            .padding(iced::Padding {
                top: BAND_PADDING,
                bottom: BAND_PADDING,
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
                .style(move |theme: &iced::Theme| {
                    let palette = theme.extended_palette();
                    let base = chosen.unwrap_or(palette.primary.base.color);
                    let background = palette.background.base.color;
                    container::Style {
                        background: Some(band_color(base, background, percent).into()),
                        border: iced::Border {
                            // 縁は地より一段濃く（帯の下端が本文と見分けられるように）
                            color: band_color(base, background, (percent * 2).clamp(30, 100)),
                            width: 1.0,
                            radius: 0.0.into(),
                        },
                        ..container::Style::default()
                    }
                })
                .into(),
        )
    }

    /// 固定表示の見出しを押した。その見出しを、上に残る見出しの帯のすぐ下に出す（R-12）
    pub(super) fn sticky_jump(&mut self, line: usize) {
        self.go_to(line, 0);
        self.set_top_line(line);
        self.scroll_below_sticky(line, 0);
    }

    /// `line` 行目を、上端から `margin` 段より下で、**見出しの帯に隠れない**いちばん上に出す。
    ///
    /// 帯に出る見出しは先頭の行で変わるので、1 段ずつ上へ送って確かめる。
    /// **プレビューは動かさない**（呼ぶ側が `line` に合わせる。帯はエディタにしか無い）
    pub(in crate::app) fn scroll_below_sticky(&mut self, line: usize, margin: usize) {
        // 畳み込みが変わった直後でも、いまの段の数で数える
        self.sync_wrap();
        let (size, line_height) = self.editor_sizes();
        let total = self.document.text().len_lines();
        let above = |rows: usize| match &self.wrap {
            Some(wrap) => wrap.position(wrap.row_of(line, 0).saturating_sub(rows)),
            None => (self.folds.step(line, -(rows as i64), total), 0),
        };
        let rows = (margin..BAND_ROWS_MAX)
            .find(|&rows| {
                let count = self.sticky_headings(above(rows).0).len();
                band_rows(count, size, line_height) <= rows
            })
            .unwrap_or(BAND_ROWS_MAX);
        let top = above(rows);
        self.editor.top_line = top.0;
        self.editor.top_segment = top;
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

    /// 飛んだ先の行は、上に重なる見出しの帯のすぐ下に出る（v5.3.0）
    #[test]
    fn the_target_line_is_not_under_the_band() {
        let body = "本文\n".repeat(30);
        let text = format!("# 一\n{body}## 二\n{body}### 三\n{body}");
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        app.replace_document(text, super::super::super::DocumentMeta::untitled());
        let hidden = |app: &App| {
            let (size, height) = app.editor_sizes();
            band_rows(app.sticky_headings(app.editor.top_line).len(), size, height)
        };
        // 帯は 3 段（一・二・三）。80 行目はその下
        app.open_at_line(80);
        assert_eq!((app.editor.cursor_line, app.editor.top_line), (79, 76));
        assert_eq!(hidden(&app), 3);
        // 見出しへ飛ぶと、上位の見出しだけが帯に残る
        app.sticky_jump(31);
        assert_eq!((app.editor.cursor_line, app.editor.top_line), (31, 30));
        assert_eq!(hidden(&app), 1);
        // 文書の先頭には帯が無い
        app.open_at_line(1);
        assert_eq!(app.editor.top_line, 0);
        // 帯を出さなければ、これまでどおり先頭に出す
        app.settings.aid.sticky_headings = false;
        app.open_at_line(80);
        assert_eq!(app.editor.top_line, 79);
        // 折り返しているときは、段で数える（前の行の途中が先頭になる）
        app.settings.aid.sticky_headings = true;
        let long = "あ".repeat(200);
        app.replace_document(
            format!("# 一\n{long}\n目印\n"),
            super::super::super::DocumentMeta::untitled(),
        );
        app.settings.soft_wrap = true;
        app.wrap_columns = Some(40);
        app.open_at_line(3);
        assert_eq!(app.editor.top_line, 1);
        assert_eq!(app.editor.top_segment, (1, 9));
    }

    /// 濃さ 0 は地の色、100 は選んだ色そのもの、間はその間
    #[test]
    fn the_band_mixes_the_color_into_the_background() {
        let base = iced::Color::from_rgb(1.0, 0.0, 0.0);
        let background = iced::Color::from_rgb(0.0, 0.0, 1.0);
        assert_eq!(band_color(base, background, 0), background);
        assert_eq!(band_color(base, background, 100), base);
        assert_eq!(band_color(base, background, 250), base);
        let half = band_color(base, background, 50);
        assert!((half.r - 0.5).abs() < 1e-6 && (half.b - 0.5).abs() < 1e-6);
        assert_eq!(half.a, 1.0);
    }

    /// 帯の有無でエディタの位置のウィジェットの種類と並びが変わらない（変わると状態が作り直される）
    #[test]
    fn the_editor_keeps_its_place_with_or_without_the_sticky_band() {
        let shape = |element: Element<'static, Message>| {
            let widget = element.as_widget();
            let children: Vec<_> = widget.children().iter().map(|child| child.tag).collect();
            (widget.tag(), children)
        };
        let without = shape(with_sticky(text("本文").into(), None));
        let with = shape(with_sticky(
            text("本文").into(),
            Some(text("# 見出し").into()),
        ));
        assert_eq!(without.0, with.0);
        // 0 番目（エディタ）は同じ種類のまま
        assert_eq!(without.1.first(), with.1.first());
    }
}

//! 字下げ（v3.5.0）: 自動字下げ（R-01）・スマート Home（R-02）・字下げの種類の判定（R-20）。
//!
//! **1 段の字は 1 か所で決める**（[`App::indent_text`]）。`Tab`・選んだ行の字下げ・`Enter` の字下げ・
//! 段落の詰め直しが同じ字を使う。判定は文書を差し替えたとき（`reset_aids`）に 1 回だけ行う

use super::super::App;
use crate::io::aid_settings::IndentStyle;
use crate::render::CursorMove;

/// 判定に見る行の数（頭から）
const DETECT_LINES: usize = 5000;

/// 1 段の字下げ
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum IndentUnit {
    Tab,
    Spaces(u8),
}

/// 行の頭の字下げから、タブか空白か・空白なら何桁かを決める（R-20）。**字下げした行が無ければ `None`**。
///
/// 空白は、前の行との字下げの差を数え、いちばん多い差を 1 段とする（1 桁の差は揃えのことが多いので、
/// ほかに無いときだけ採る）
pub(in crate::app) fn detect<'a>(lines: impl Iterator<Item = &'a str>) -> Option<IndentUnit> {
    let mut tabs = 0usize;
    let mut spaced = 0usize;
    let mut deltas = [0usize; 9];
    let mut previous: Option<usize> = Some(0);
    for line in lines.take(DETECT_LINES) {
        let line = line.trim_end_matches(['\n', '\r']);
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with('\t') {
            tabs += 1;
            previous = None;
            continue;
        }
        let spaces = line.len() - line.trim_start_matches(' ').len();
        // 空白のあとにタブが続く行は混ぜた字下げ（数えない）
        if line[spaces..].starts_with('\t') {
            previous = None;
            continue;
        }
        if spaces > 0 {
            spaced += 1;
        }
        if let Some(before) = previous {
            let delta = spaces.abs_diff(before);
            if (1..=8).contains(&delta) {
                deltas[delta] += 1;
            }
        }
        previous = Some(spaces);
    }
    if tabs == 0 && spaced == 0 {
        return None;
    }
    if tabs > spaced {
        return Some(IndentUnit::Tab);
    }
    let best = (2..=8)
        .filter(|delta| deltas[*delta] > 0)
        .max_by_key(|delta| (deltas[*delta], std::cmp::Reverse(*delta)));
    match best {
        Some(delta) => Some(IndentUnit::Spaces(delta as u8)),
        None if deltas[1] > 0 => Some(IndentUnit::Spaces(1)),
        None => None,
    }
}

/// `Enter` で入れる字（R-01）。`line` はキャレットの行、`caret` は行の中のキャレット（バイト）。
///
/// 戻りは「入れる字」と「入れたあとにキャレットを置く、入れた字の中の位置」。**引き継ぐものが無ければ `None`**（ふつうの改行）
pub(in crate::app) fn enter_text(
    line: &str,
    caret: usize,
    unit: &str,
    brackets: bool,
) -> Option<(String, usize)> {
    let caret = caret.min(line.len());
    let lead = line.len() - line.trim_start_matches([' ', '\t']).len();
    // キャレットが頭の空白の中なら引き継がない（空白を 2 倍にしない）
    if caret < lead {
        return None;
    }
    let indent = &line[..lead];
    let before = line[..caret].trim_end();
    let opened = brackets
        && before
            .chars()
            .last()
            .is_some_and(|ch| matches!(ch, '{' | '[' | '('));
    if !opened {
        if indent.is_empty() {
            return None;
        }
        let text = format!("\n{indent}");
        let at = text.len();
        return Some((text, at));
    }
    let open = before.chars().last().unwrap_or('{');
    let close = match open {
        '{' => '}',
        '[' => ']',
        _ => ')',
    };
    let first = format!("\n{indent}{unit}");
    let at = first.len();
    // 直後が閉じ括弧なら、閉じ括弧を次の行へ送って元の深さにそろえる
    if line[caret..].trim_start().starts_with(close) {
        return Some((format!("{first}\n{indent}"), at));
    }
    Some((first, at))
}

/// スマート Home の行き先（R-02。桁は文字単位）。字下げの後ろに居れば行頭、それ以外は字下げの後ろ
pub(in crate::app) fn smart_home_column(line: &str, column: usize) -> usize {
    let first = line
        .chars()
        .position(|ch| ch != ' ' && ch != '\t')
        .unwrap_or(0);
    if column == first {
        0
    } else {
        first
    }
}

impl App {
    /// 1 段の字下げ（R-20）
    pub(in crate::app) fn indent_unit(&self) -> IndentUnit {
        let size = self.settings.aid.indent_size.clamp(1, 8) as u8;
        match self.settings.aid.indent_style {
            IndentStyle::Tab => IndentUnit::Tab,
            IndentStyle::Spaces => IndentUnit::Spaces(size),
            // 判定できなかった文書はタブ（v3.4.0 までと同じ）
            IndentStyle::Auto => self.aids.detected_indent.unwrap_or(IndentUnit::Tab),
        }
    }

    /// 1 段の字下げの字
    pub(in crate::app) fn indent_text(&self) -> String {
        match self.indent_unit() {
            IndentUnit::Tab => "\t".to_owned(),
            IndentUnit::Spaces(size) => " ".repeat(usize::from(size)),
        }
    }

    /// 字下げを戻すときにはがす空白の数
    pub(in crate::app) fn indent_width(&self) -> usize {
        match self.indent_unit() {
            IndentUnit::Tab => self.tab_width(),
            IndentUnit::Spaces(size) => usize::from(size),
        }
    }

    /// 字下げの種類を判定し直す（文書を差し替えたとき）
    pub(super) fn detect_indent(&mut self) {
        let text = self.document.text();
        let lines = text.lines().take(DETECT_LINES).map(|line| line.to_string());
        let lines: Vec<String> = lines.collect();
        self.aids.detected_indent = detect(lines.iter().map(String::as_str));
    }

    /// `Enter` で字下げを引き継ぐ（R-01）。**扱ったら `true`**（呼ぶ側はふつうの改行を入れない）
    pub(in crate::app) fn auto_indent_enter(&mut self) -> bool {
        if !self.settings.aid.auto_indent || self.is_multi() {
            return false;
        }
        let start = self
            .selected()
            .map_or(self.caret_byte(), |range| range.start);
        let (line, _) = self.document.position_at(start);
        let content = self.line_text(line);
        let line_start = self.document.byte_at(line, 0);
        let unit = self.indent_text();
        let Some((text, at)) = enter_text(
            &content,
            start - line_start,
            &unit,
            self.settings.aid.auto_indent_brackets,
        ) else {
            return false;
        };
        self.insert(&text);
        if at < text.len() {
            self.move_caret_to_byte(start + at);
            self.editor.anchor = None;
        }
        true
    }

    /// `Home` をスマート Home に読み替える（R-02）。行頭へ行く移動だけ
    pub(in crate::app) fn smart_home(&self, movement: CursorMove) -> CursorMove {
        if movement != CursorMove::LineStart || !self.settings.aid.smart_home {
            return movement;
        }
        let line = self.editor.cursor_line;
        let column = smart_home_column(&self.line_text(line), self.editor.cursor_column);
        CursorMove::To { line, column }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_are_detected_by_the_most_common_step() {
        let text = "a\n  b\n    c\n  d\ne\n";
        assert_eq!(detect(text.lines()), Some(IndentUnit::Spaces(2)));
        let text = "fn a() {\n    b();\n    if c {\n        d();\n    }\n}\n";
        assert_eq!(detect(text.lines()), Some(IndentUnit::Spaces(4)));
    }

    #[test]
    fn tabs_win_when_more_lines_use_them() {
        assert_eq!(
            detect("a\n\tb\n\t\tc\n  d\n".lines()),
            Some(IndentUnit::Tab)
        );
    }

    #[test]
    fn no_indented_line_means_unknown() {
        assert_eq!(detect("a\nb\n\nc\n".lines()), None);
    }

    #[test]
    fn enter_copies_the_indent() {
        assert_eq!(
            enter_text("    let a = 1;", 14, "    ", true),
            Some(("\n    ".to_owned(), 5))
        );
        // 字下げの無い行はふつうの改行
        assert_eq!(enter_text("abc", 3, "    ", true), None);
        // キャレットが頭の空白の中なら引き継がない。ちょうど後ろなら引き継ぐ（字を次の行へ送る）
        assert_eq!(enter_text("    abc", 2, "    ", true), None);
        assert_eq!(
            enter_text("    abc", 4, "    ", true),
            Some(("\n    ".to_owned(), 5))
        );
    }

    #[test]
    fn an_open_bracket_adds_a_level_and_moves_the_close_down() {
        let (text, at) = enter_text("  if a {}", 8, "  ", true).unwrap();
        assert_eq!(text, "\n    \n  ");
        assert_eq!(at, "\n    ".len());
        let (text, _) = enter_text("call(", 5, "\t", true).unwrap();
        assert_eq!(text, "\n\t");
        // 設定で切れば括弧を見ない
        assert_eq!(enter_text("call(", 5, "\t", false), None);
    }

    #[test]
    fn home_goes_to_the_text_then_to_the_line_start() {
        assert_eq!(smart_home_column("    abc", 6), 4);
        assert_eq!(smart_home_column("    abc", 4), 0);
        assert_eq!(smart_home_column("    abc", 0), 4);
        assert_eq!(smart_home_column("abc", 2), 0);
        assert_eq!(smart_home_column("   ", 3), 0);
    }
}

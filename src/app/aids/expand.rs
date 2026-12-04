//! 選択範囲の拡大・縮小（v3.5.0 R-04）。
//!
//! 広げる先の候補（語・引用符と括弧の中・その外・行の中身・行・段落・見出しの節・文書）を並べ、
//! **いまの選択をはみ出さずに含む、いちばん小さいもの**を選ぶ。狭めるのは広げる前へ戻すだけで、
//! キャレットを動かすか本文を変えたら戻す先を捨てる

use std::ops::Range;

use super::super::App;

/// 括弧と引用符を探す幅（バイト。選択の前後）
const WINDOW: usize = 64 * 1024;

/// 開き括弧と閉じ括弧
const PAIRS: [(char, char); 8] = [
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('（', '）'),
    ('「', '」'),
    ('『', '』'),
    ('【', '】'),
    ('<', '>'),
];
/// 引用符（同じ行の中で組にする）
const QUOTES: [char; 3] = ['"', '\'', '`'];

/// `text` の中で `sel` を含む、語・引用符と括弧の中と外・行の中身・行の候補
pub(super) fn text_candidates(text: &str, sel: Range<usize>) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let line_start = text[..sel.start].rfind('\n').map_or(0, |at| at + 1);
    // 選択が改行で終わっていれば、その改行の行までを見る（次の行へはみ出さない）
    let probe = if sel.end > sel.start && text[..sel.end].ends_with('\n') {
        sel.end - 1
    } else {
        sel.end
    };
    let line_end = text[probe..].find('\n').map_or(text.len(), |at| probe + at);
    let line = &text[line_start..line_end];
    // 語（選択が 1 行の中のとき）
    if sel.end <= line_end {
        let column = line[..sel.start - line_start].chars().count();
        let word = crate::app::selection::word_at(line, column);
        let to_byte = |chars: usize| {
            line.char_indices()
                .nth(chars)
                .map_or(line.len(), |(at, _)| at)
        };
        out.push(line_start + to_byte(word.start)..line_start + to_byte(word.end));
    }
    // 引用符（同じ行の中）
    if sel.end <= line_end {
        for quote in QUOTES {
            let before = text[line_start..sel.start].rfind(quote);
            let after = text[sel.end..line_end].find(quote);
            if let (Some(open), Some(close)) = (before, after) {
                let open = line_start + open;
                let close = sel.end + close;
                out.push(open + quote.len_utf8()..close);
                out.push(open..close + quote.len_utf8());
            }
        }
    }
    // 括弧（前へ戻りながら、閉じが選択の後ろにある開き括弧を探す。いちばん内側から）
    let mut depth = [0usize; PAIRS.len()];
    for (at, ch) in text[..sel.start].char_indices().rev() {
        if let Some(kind) = PAIRS.iter().position(|(_, close)| *close == ch) {
            depth[kind] += 1;
            continue;
        }
        let Some(kind) = PAIRS.iter().position(|(open, _)| *open == ch) else {
            continue;
        };
        if depth[kind] > 0 {
            depth[kind] -= 1;
            continue;
        }
        if let Some(close) = closing(text, at + ch.len_utf8(), PAIRS[kind]) {
            if close >= sel.end {
                out.push(at + ch.len_utf8()..close);
                out.push(at..close + PAIRS[kind].1.len_utf8());
                break;
            }
        }
    }
    // 行の中身と行
    let lead = line.len() - line.trim_start().len();
    let trail = line.len() - line.trim_end().len();
    if lead + trail < line.len() {
        out.push(line_start + lead..line_end - trail);
    }
    let with_newline = if line_end < text.len() {
        line_end + 1
    } else {
        line_end
    };
    out.push(line_start..with_newline);
    out
}

/// `from` から後ろで、組の閉じ括弧（入れ子を数える）
fn closing(text: &str, from: usize, (open, close): (char, char)) -> Option<usize> {
    let mut depth = 0usize;
    for (at, ch) in text[from..].char_indices() {
        if ch == open {
            depth += 1;
        } else if ch == close {
            if depth == 0 {
                return Some(from + at);
            }
            depth -= 1;
        }
    }
    None
}

/// 候補のうち、`sel` をはみ出さずに含み、より大きいもののうちいちばん小さいもの
pub(super) fn next_range(candidates: &[Range<usize>], sel: &Range<usize>) -> Option<Range<usize>> {
    candidates
        .iter()
        .filter(|range| range.start <= sel.start && range.end >= sel.end && range.len() > sel.len())
        .min_by_key(|range| range.len())
        .cloned()
}

impl App {
    /// 選択範囲を広げる
    pub(super) fn expand_selection(&mut self) {
        if self.is_multi() {
            return;
        }
        let sel = self
            .selected()
            .unwrap_or_else(|| self.caret_byte()..self.caret_byte());
        // 前に広げた結果でなければ、戻す先を捨てる
        if self.aids.expand_key != Some((self.document.version(), sel.start, sel.end)) {
            self.aids.expand_stack.clear();
        }
        let mut candidates = Vec::new();
        let rope = self.document.text();
        let start = rope.char_to_byte(rope.byte_to_char(sel.start.saturating_sub(WINDOW)));
        let end = rope
            .char_to_byte(rope.byte_to_char(sel.end.saturating_add(WINDOW).min(rope.len_bytes())));
        let window = rope.byte_slice(start..end).to_string();
        candidates.extend(
            text_candidates(&window, sel.start - start..sel.end - start)
                .into_iter()
                .map(|range| range.start + start..range.end + start),
        );
        if self.settings.aid.expand_selection_blocks {
            candidates.extend(self.block_candidates(&sel));
        }
        candidates.push(0..rope.len_bytes());
        let Some(next) = next_range(&candidates, &sel) else {
            return;
        };
        self.aids.expand_stack.push(sel);
        self.select_bytes(next);
    }

    /// 選択範囲を狭める（広げる前へ戻す）
    pub(super) fn shrink_selection(&mut self) {
        let sel = self
            .selected()
            .unwrap_or_else(|| self.caret_byte()..self.caret_byte());
        if self.aids.expand_key != Some((self.document.version(), sel.start, sel.end)) {
            self.aids.expand_stack.clear();
            return;
        }
        let Some(previous) = self.aids.expand_stack.pop() else {
            return;
        };
        self.select_bytes(previous);
    }

    /// 段落（空行で区切る）と見出しの節の候補
    fn block_candidates(&self, sel: &Range<usize>) -> Vec<Range<usize>> {
        let rope = self.document.text();
        let total = rope.len_lines();
        let blank = |line: usize| rope.line(line).chars().all(char::is_whitespace);
        let first = rope.byte_to_line(sel.start);
        let last = rope.byte_to_line(sel.end.saturating_sub(1).max(sel.start));
        let mut out = Vec::new();
        let mut top = first;
        while top > 0 && !blank(top - 1) {
            top -= 1;
        }
        let mut bottom = last;
        while bottom + 1 < total && !blank(bottom + 1) {
            bottom += 1;
        }
        let line_end = |line: usize| {
            if line + 1 < total {
                rope.line_to_byte(line + 1)
            } else {
                rope.len_bytes()
            }
        };
        out.push(rope.line_to_byte(top)..line_end(bottom));
        // 見出しの節（見出しの行から、同じ深さ以上の次の見出しの手前まで）。外側の節も候補にする
        let headings = &self.fold_headings;
        for (index, heading) in headings.iter().enumerate() {
            if heading.line > first {
                break;
            }
            let section = crate::app::fold::section(headings, index, total);
            let end_line = section.end.max(heading.line + 1);
            if end_line > last {
                let end = if end_line < total {
                    rope.line_to_byte(end_line)
                } else {
                    rope.len_bytes()
                };
                out.push(rope.line_to_byte(heading.line)..end);
            }
        }
        out
    }

    /// バイトの範囲を選ぶ（キャレットは後ろ）。広げた結果として覚える
    fn select_bytes(&mut self, range: Range<usize>) {
        self.move_caret_to_byte(range.end);
        self.editor.anchor = (range.start != range.end).then_some(range.start);
        self.aids.expand_key = Some((self.document.version(), range.start, range.end));
        self.follow_cursor();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grow(text: &str, mut sel: Range<usize>, steps: usize) -> &str {
        for _ in 0..steps {
            let candidates = text_candidates(text, sel.clone());
            sel = next_range(&candidates, &sel).unwrap_or(sel);
        }
        &text[sel]
    }

    #[test]
    fn the_selection_grows_word_quote_bracket_line() {
        let text = "x = call(\"hello world\", 2);\nnext";
        let caret = text.find("world").unwrap() + 1;
        assert_eq!(grow(text, caret..caret, 1), "world");
        assert_eq!(grow(text, caret..caret, 2), "hello world");
        assert_eq!(grow(text, caret..caret, 3), "\"hello world\"");
        assert_eq!(grow(text, caret..caret, 4), "\"hello world\", 2");
        assert_eq!(grow(text, caret..caret, 5), "(\"hello world\", 2)");
        assert_eq!(grow(text, caret..caret, 6), "x = call(\"hello world\", 2);");
        assert_eq!(
            grow(text, caret..caret, 7),
            "x = call(\"hello world\", 2);\n"
        );
    }

    #[test]
    fn nested_brackets_pick_the_inner_one_first() {
        let text = "f(a, g(b), c)";
        let caret = text.find('b').unwrap();
        assert_eq!(grow(text, caret..caret + 1, 1), "(b)");
        assert_eq!(grow(text, caret..caret + 1, 2), "a, g(b), c");
    }

    #[test]
    fn full_width_brackets_count() {
        let text = "これは「大事な話」です";
        let at = text.find("大事").unwrap();
        assert_eq!(grow(text, at..at + "大事".len(), 1), "大事な話");
    }
}

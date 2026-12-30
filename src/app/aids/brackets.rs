//! 対応する括弧の強調（v3.4.0 R-02）。
//!
//! **キャレットの前後 64 KB だけを見る。** 打鍵のたびに文書の全体を写すと、大きな文書で打鍵が遅れる。
//! 探し直すのは本文の版かキャレットが変わったときだけ（`update` の出口）

use super::super::App;

/// 前後に見る幅（バイト）
const WINDOW: usize = 64 * 1024;

/// `text` の `caret`（バイト）の直後、無ければ直前の括弧と、その相手（どちらも `text` の中のバイト位置。前から順）
pub(super) fn pair_at(text: &str, caret: usize) -> Option<(usize, usize)> {
    let after = text.get(caret..).and_then(|rest| rest.chars().next());
    let before = text.get(..caret).and_then(|head| head.chars().next_back());
    let candidates = [after.map(|_| caret), before.map(|ch| caret - ch.len_utf8())];
    candidates.into_iter().flatten().find_map(|at| {
        crate::edit::matching_bracket(text, at).map(|partner| (at.min(partner), at.max(partner)))
    })
}

/// 文字境界へ寄せる（`up` なら後ろへ）
fn boundary(rope: &ropey::Rope, byte: usize, up: bool) -> usize {
    let byte = byte.min(rope.len_bytes());
    let char_index = rope.byte_to_char(byte);
    let aligned = rope.char_to_byte(char_index);
    if aligned < byte && up {
        rope.char_to_byte((char_index + 1).min(rope.len_chars()))
    } else {
        aligned
    }
}

impl App {
    pub(super) fn sync_brackets(&mut self) {
        if !self.settings.highlight_brackets {
            self.aids.brackets = None;
            self.aids.bracket_key = None;
            return;
        }
        let key = (
            self.document.version(),
            self.editor.cursor_line,
            self.editor.cursor_column,
        );
        if self.aids.bracket_key == Some(key) {
            return;
        }
        self.aids.bracket_key = Some(key);
        let rope = self.document.text();
        let caret = self.caret_byte();
        let start = boundary(rope, caret.saturating_sub(WINDOW), false);
        let end = boundary(rope, caret.saturating_add(WINDOW), true);
        let window = rope.byte_slice(start..end).to_string();
        self.aids.brackets =
            pair_at(&window, caret - start).map(|(open, close)| (open + start, close + start));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bracket_after_the_caret_is_used_first() {
        assert_eq!(pair_at("a(b)c", 1), Some((1, 3)));
    }

    #[test]
    fn the_bracket_before_the_caret_is_used_next() {
        assert_eq!(pair_at("a(b)c", 4), Some((1, 3)));
    }

    #[test]
    fn full_width_brackets_are_paired() {
        let text = "「あ」";
        assert_eq!(pair_at(text, 0), Some((0, "「あ".len())));
    }

    #[test]
    fn no_bracket_means_nothing() {
        assert_eq!(pair_at("abc", 1), None);
        assert_eq!(pair_at("(abc", 0), None);
    }
}

//! 本文を書き換える手助け（v3.4.0）: 行の上下移動（R-07）・括弧と引用符を自動で閉じる（R-06）・
//! 選んだ文字のドラッグ移動（R-11）。
//!
//! どれも **1 回の取り消しで戻る**（1 つの `Transaction` として積む）

use super::super::App;
use crate::document::history;

/// 自動で閉じる組（R-06）。引用符は開きと閉じが同じ字
const PAIRS: [(char, char); 10] = [
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('"', '"'),
    ('\'', '\''),
    ('`', '`'),
    ('（', '）'),
    ('「', '」'),
    ('『', '』'),
    ('【', '】'),
];

fn closer_of(open: char) -> Option<char> {
    PAIRS
        .iter()
        .find(|(o, _)| *o == open)
        .map(|(_, close)| *close)
}

/// `byte` の直前の字
fn char_before(rope: &ropey::Rope, byte: usize) -> Option<char> {
    let index = rope.byte_to_char(byte);
    (index > 0).then(|| rope.char(index - 1))
}

fn is_quote(ch: char) -> bool {
    matches!(ch, '"' | '\'' | '`')
}

/// 開きを打ったときに閉じを足すか（R-06）。`before` / `after` はキャレットの前後の字
pub(super) fn should_close(open: char, before: Option<char>, after: Option<char>) -> bool {
    if closer_of(open).is_none() {
        return false;
    }
    // **直後に英数字があれば閉じない**（語の前に括弧を打ち足すとき）
    if after.is_some_and(char::is_alphanumeric) {
        return false;
    }
    if is_quote(open) {
        // `don't` のような語の中の引用符と、続けて打つ ``` は閉じない
        if before.is_some_and(|ch| ch.is_alphanumeric() || ch == open) {
            return false;
        }
    }
    true
}

/// 行末の空白（R-18）の長さ（バイト）。**Markdown では、字のあとのちょうど 2 つの空白（改行の印）は残す**
pub(super) fn trailing_blank(line: &str, markdown: bool) -> usize {
    let kept = line.trim_end_matches([' ', '\t', '\u{3000}']);
    let tail = &line[kept.len()..];
    if markdown && tail == "  " && !kept.is_empty() {
        return 0;
    }
    tail.len()
}

/// 行の並びを入れ替えた結果（R-07）。`region` は動かす行と入れ替える相手の行を合わせた本文。
/// 返すのは `(入れ替えたあとの本文, 動かした行の頭が region の頭から何バイトの所へ行ったか)`
pub(super) fn swap_lines(region: &str, up: bool) -> (String, usize) {
    // 行ごとに分ける（改行を除く）。最後に改行があったかは保つ
    let trailing = region.ends_with('\n');
    let body = region.strip_suffix('\n').unwrap_or(region);
    let lines: Vec<&str> = body.split('\n').collect();
    // `up` なら頭の 1 行が相手、それ以外は尻の 1 行が相手
    let (partner, moved): (&str, &[&str]) = if up {
        (lines[0], &lines[1..])
    } else {
        (lines[lines.len() - 1], &lines[..lines.len() - 1])
    };
    let moved_text = moved.join("\n");
    let mut out = String::with_capacity(region.len());
    let offset;
    if up {
        out.push_str(&moved_text);
        out.push('\n');
        out.push_str(partner);
        offset = 0;
    } else {
        out.push_str(partner);
        out.push('\n');
        offset = out.len();
        out.push_str(&moved_text);
    }
    if trailing {
        out.push('\n');
    }
    (out, offset)
}

impl App {
    /// 打った文字を、手助け（上書き・自動で閉じる）を通して入れる。**扱ったら `true`**
    ///
    /// エディタの打鍵（`Action::Insert`）と IME の確定から呼ぶ。貼り付けは通さない
    pub(in crate::app) fn typed(&mut self, text: &str) -> bool {
        if self.is_multi() || self.editor.rect.is_some() || self.refuse_edit() {
            return false;
        }
        // **上書きモードなら、キャレットの右の字を置き換える**（R-17。行末と改行は置き換えない）
        if self.aids.overwrite && self.selected().is_none() && !text.contains(['\n', '\r']) {
            return self.overwrite(text);
        }
        let mut chars = text.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else {
            return false;
        };
        if !self.settings.auto_close {
            return false;
        }
        let caret = self.caret_byte();
        let rope = self.document.text();
        let after = rope.byte_slice(caret..).chars().next();
        let before = char_before(rope, caret);

        // **自動で入れた閉じの前で同じ閉じを打ったら、足さずに進む**
        if self.selected().is_none() && after == Some(ch) && self.aids.auto_closed.contains(&caret)
        {
            self.aids.auto_closed.retain(|at| *at != caret);
            self.move_caret_to_byte(caret + ch.len_utf8());
            return true;
        }
        let Some(close) = closer_of(ch) else {
            return false;
        };
        // **選んでいれば囲む**（選んだまま）
        if let Some(range) = self.selected() {
            let inner = rope.byte_slice(range.clone()).to_string();
            let wrapped = format!("{ch}{inner}{close}");
            let start = range.start;
            self.replace_range(range, inner.clone(), wrapped);
            let inner_start = start + ch.len_utf8();
            self.move_caret_to_byte(inner_start + inner.len());
            self.editor.anchor = Some(inner_start);
            return true;
        }
        if !should_close(ch, before, after) {
            return false;
        }
        let pair = format!("{ch}{close}");
        let middle = caret + ch.len_utf8();
        self.apply_and_record(history::Edit::new(caret, "", &pair), caret, middle);
        self.move_caret_to_byte(middle);
        // 比べる画面の面の文書では覚えない（位置が編集中の文書と食い違う）
        if !self.diff_own {
            self.aids.auto_closed.push(middle);
        }
        true
    }

    /// 打った字の数だけ、キャレットの右の字を置き換える（R-17）。**置き換える字が無ければ普通に入れる**
    fn overwrite(&mut self, text: &str) -> bool {
        let caret = self.caret_byte();
        let count = text.chars().count();
        let removed: String = self
            .document
            .text()
            .byte_slice(caret..)
            .chars()
            .take_while(|ch| *ch != '\n' && *ch != '\r')
            .take(count)
            .collect();
        if removed.is_empty() {
            return false;
        }
        let after = caret + text.len();
        self.apply_and_record(history::Edit::new(caret, removed, text), caret, after);
        self.move_caret_to_byte(after);
        self.follow_cursor();
        true
    }

    /// 行末の空白・タブ・全角空白を消す（R-18）。選んでいれば選んだ行、無ければ文書全体。1 回の取り消しで戻る
    pub(super) fn trim_trailing(&mut self) {
        if self.is_multi() || self.refuse_edit() {
            return;
        }
        let rope = self.document.text();
        let (first, last) = match self.selected() {
            Some(range) => (
                rope.byte_to_line(range.start),
                rope.byte_to_line(range.end.saturating_sub(1).max(range.start)),
            ),
            None => (0, rope.len_lines().saturating_sub(1)),
        };
        let markdown = !self.document.is_plain();
        // **後ろの行から並べる**（前を先に当てると後ろの位置がずれる）
        let mut edits = Vec::new();
        for line in (first..=last).rev() {
            let content = rope.line(line).to_string();
            let body = content.trim_end_matches(['\n', '\r']);
            let cut = trailing_blank(body, markdown);
            if cut > 0 {
                let at = rope.line_to_byte(line) + body.len() - cut;
                edits.push(history::Edit::new(at, &body[body.len() - cut..], ""));
            }
        }
        if edits.is_empty() {
            self.notice = Some(super::super::notice::Notice::plain(
                "行末の空白はありません".to_owned(),
            ));
            return;
        }
        let caret = self.caret_byte();
        let after = edits.iter().fold(caret, |at, edit| {
            super::shift::byte(at, edit).unwrap_or(edit.at)
        });
        let count = edits.len();
        if !self.apply_edits(&edits) {
            return;
        }
        self.history.push(history::Transaction {
            edits,
            cursor_before: caret,
            cursor_after: after,
        });
        self.move_caret_to_byte(after);
        self.notice = Some(super::super::notice::Notice::plain(format!(
            "{count} 行の行末の空白を削除しました"
        )));
    }

    /// 空の組の間で後退キーを押したら、両方を消す（R-06）。**扱ったら `true`**
    pub(in crate::app) fn backspace_pair(&mut self) -> bool {
        if !self.settings.auto_close
            || self.is_multi()
            || self.editor.rect.is_some()
            || self.selected().is_some()
            || self.refuse_edit()
        {
            return false;
        }
        let caret = self.caret_byte();
        let rope = self.document.text();
        let (Some(before), Some(after)) = (
            char_before(rope, caret),
            rope.byte_slice(caret..).chars().next(),
        ) else {
            return false;
        };
        if closer_of(before) != Some(after) {
            return false;
        }
        let from = caret - before.len_utf8();
        let removed = format!("{before}{after}");
        self.apply_and_record(history::Edit::new(from, removed, ""), caret, from);
        self.move_caret_to_byte(from);
        true
    }

    /// キャレットを離れた行の「自動で入れた閉じ」は忘れる（VS Code と同じ）
    pub(super) fn forget_auto_closed(&mut self) {
        if self.aids.auto_closed.is_empty() {
            return;
        }
        let rope = self.document.text();
        let line = self.editor.cursor_line;
        let len = rope.len_bytes();
        self.aids
            .auto_closed
            .retain(|at| *at <= len && rope.byte_to_line(*at) == line);
    }

    /// 行を上・下へ動かす（R-07）。選んでいれば選んだ行すべて。**選択は保つ**
    pub(super) fn move_lines(&mut self, up: bool) {
        if self.is_multi() || self.refuse_edit() {
            return;
        }
        let rope = self.document.text();
        let total = rope.len_lines();
        let (first, last) = match self.selected() {
            Some(range) => {
                let first = rope.byte_to_line(range.start);
                // 終わりが行頭なら、その行は動かさない
                let last = rope.byte_to_line(range.end.saturating_sub(1).max(range.start));
                (first, last)
            }
            None => (self.editor.cursor_line, self.editor.cursor_line),
        };
        if (up && first == 0) || (!up && last + 1 >= total) {
            return;
        }
        let region_first = if up { first - 1 } else { first };
        let region_last = if up { last } else { last + 1 };
        let start = rope.line_to_byte(region_first);
        let end = if region_last + 1 >= total {
            rope.len_bytes()
        } else {
            rope.line_to_byte(region_last + 1)
        };
        let block_start = rope.line_to_byte(first);
        let region = rope.byte_slice(start..end).to_string();
        let (swapped, offset) = swap_lines(&region, up);
        // 動かした行の頭がどれだけずれたか
        let moved_to = start + offset;
        let shift = |at: usize| moved_to + (at - block_start);
        let caret = self.caret_byte();
        let anchor = self.editor.anchor;
        let after = shift(caret);
        self.apply_and_record(history::Edit::new(start, region, &swapped), caret, after);
        self.move_caret_to_byte(after);
        self.editor.anchor = anchor.map(shift);
        self.follow_cursor();
    }

    /// 選んだ文字を落とした（R-11）。`copy` なら写す。**範囲の中へ落としたら何もしない**
    pub(in crate::app) fn drag_move(&mut self, line: usize, column: usize, copy: bool) {
        let Some(range) = self.selected() else {
            return;
        };
        if self.is_multi() || self.refuse_edit() {
            return;
        }
        let target = self.document.byte_at(line, column);
        if range.start <= target && target <= range.end {
            return;
        }
        let moved = self.document.text().byte_slice(range.clone()).to_string();
        let len = moved.len();
        let caret = self.caret_byte();
        // **後ろの編集から当てる。** 前を先に当てると、後ろの位置がずれる
        let (edits, new_start) = if copy {
            (vec![history::Edit::new(target, "", &moved)], target)
        } else if target < range.start {
            (
                vec![
                    history::Edit::new(range.start, moved.as_str(), ""),
                    history::Edit::new(target, "", &moved),
                ],
                target,
            )
        } else {
            (
                vec![
                    history::Edit::new(target, "", &moved),
                    history::Edit::new(range.start, moved.as_str(), ""),
                ],
                target - len,
            )
        };
        if !self.apply_edits(&edits) {
            return;
        }
        self.history.push(history::Transaction {
            edits,
            cursor_before: caret,
            cursor_after: new_start + len,
        });
        // 落とした文字を選んだままにする
        self.move_caret_to_byte(new_start + len);
        self.editor.anchor = Some(new_start);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brackets_close_before_spaces_and_line_ends() {
        assert!(should_close('(', Some('a'), None));
        assert!(should_close('(', None, Some(' ')));
        assert!(should_close('「', None, Some(')')));
    }

    #[test]
    fn nothing_closes_before_a_word() {
        assert!(!should_close('(', None, Some('a')));
        assert!(!should_close('"', None, Some('x')));
    }

    /// `don't` と、続けて打つ ``` は閉じない
    #[test]
    fn quotes_inside_words_and_repeated_quotes_do_not_close() {
        assert!(!should_close('\'', Some('n'), Some(' ')));
        assert!(!should_close('`', Some('`'), None));
        assert!(should_close('`', Some(' '), None));
    }

    #[test]
    fn other_characters_do_not_close() {
        assert!(!should_close('a', None, None));
        assert!(!should_close(')', None, None));
    }

    #[test]
    fn trailing_blanks_are_measured() {
        assert_eq!(trailing_blank("abc \t", false), 2);
        assert_eq!(trailing_blank("abc\u{3000}", false), 3);
        assert_eq!(trailing_blank("abc", false), 0);
        assert_eq!(trailing_blank("   ", true), 3);
    }

    /// Markdown の改行の印（ちょうど 2 つの空白）は残す
    #[test]
    fn a_markdown_line_break_is_kept() {
        assert_eq!(trailing_blank("abc  ", true), 0);
        assert_eq!(trailing_blank("abc  ", false), 2);
        assert_eq!(trailing_blank("abc   ", true), 3);
    }

    #[test]
    fn a_line_moves_up() {
        let (out, offset) = swap_lines("a\nb\n", true);
        assert_eq!(out, "b\na\n");
        assert_eq!(offset, 0);
    }

    #[test]
    fn a_line_moves_down() {
        let (out, offset) = swap_lines("a\nbb\n", false);
        assert_eq!(out, "bb\na\n");
        assert_eq!(offset, 3);
    }

    /// 最後の行（改行が無い）を上へ動かしても、改行の数は変わらない
    #[test]
    fn the_last_line_without_a_newline_moves_up() {
        let (out, _) = swap_lines("a\nb", true);
        assert_eq!(out, "b\na");
    }

    #[test]
    fn several_lines_move_together() {
        let (out, offset) = swap_lines("x\na\nb\n", true);
        assert_eq!(out, "a\nb\nx\n");
        assert_eq!(offset, 0);
        let (out, offset) = swap_lines("a\nb\nx", false);
        assert_eq!(out, "x\na\nb");
        assert_eq!(offset, 2);
    }
}

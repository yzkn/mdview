//! 選んだ文字と同じ所の強調（v3.5.0 R-03）。
//!
//! **キャレットの前後 256 KB だけを見て、1,000 か所で止める**（括弧の強調と同じく、打鍵を遅らせない）。
//! 探し直すのは本文の版・キャレット・選択・設定が変わったときだけ（`update` の出口）

use super::super::App;
use crate::io::aid_settings::Occurrences;
use crate::search::word::{kind_of, Kind};
use crate::search::Match;

/// 前後に見る幅（バイト）
const WINDOW: usize = 256 * 1024;
/// 塗る数の上限
const LIMIT: usize = 1000;
/// 探す文字の長さの上限（バイト。長い選択は探さない）
const NEEDLE_MAX: usize = 256;

/// `text` の中の `needle` の出現（`skip` は選んでいる所。塗らない）。`whole` なら語の切れ目にあるものだけ
pub(super) fn find_all(text: &str, needle: &str, skip: usize, whole: bool) -> Vec<Match> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    for (at, _) in text.match_indices(needle) {
        if at == skip {
            continue;
        }
        let end = at + needle.len();
        if whole && !(boundary_before(text, at) && boundary_after(text, end)) {
            continue;
        }
        out.push(Match { start: at, end });
        if out.len() >= LIMIT {
            break;
        }
    }
    out
}

fn kind(ch: char) -> Kind {
    if ch == '_' {
        Kind::Alnum
    } else {
        kind_of(ch)
    }
}

fn boundary_before(text: &str, at: usize) -> bool {
    let (Some(before), Some(first)) = (text[..at].chars().next_back(), text[at..].chars().next())
    else {
        return true;
    };
    kind(before) != kind(first)
}

fn boundary_after(text: &str, end: usize) -> bool {
    let (Some(last), Some(after)) = (text[..end].chars().next_back(), text[end..].chars().next())
    else {
        return true;
    };
    kind(last) != kind(after)
}

/// 文字境界へ寄せる（`up` なら後ろへ）
fn boundary(rope: &ropey::Rope, byte: usize, up: bool) -> usize {
    let byte = byte.min(rope.len_bytes());
    let index = rope.byte_to_char(byte);
    let aligned = rope.char_to_byte(index);
    if aligned < byte && up {
        rope.char_to_byte((index + 1).min(rope.len_chars()))
    } else {
        aligned
    }
}

impl App {
    /// 塗る所を決め直す（`update` の出口）
    pub(super) fn sync_occurrences(&mut self) {
        let mode = self.settings.aid.highlight_occurrences;
        let key = (
            self.document.version(),
            self.editor.cursor_line,
            self.editor.cursor_column,
            self.editor.anchor,
            mode,
        );
        if self.aids.occurrence_key == Some(key) {
            return;
        }
        self.aids.occurrence_key = Some(key);
        self.aids.occurrences = self.find_occurrences(mode).unwrap_or_default();
    }

    fn find_occurrences(&self, mode: Occurrences) -> Option<Vec<Match>> {
        if mode == Occurrences::Off || self.is_multi() || self.diff_own {
            return None;
        }
        let rope = self.document.text();
        // 探す文字と、その位置
        let (needle, at, whole) = match self.selected() {
            Some(range) => {
                if range.len() > NEEDLE_MAX {
                    return None;
                }
                let text = rope.byte_slice(range.clone()).to_string();
                if text.contains('\n') || text.trim().is_empty() {
                    return None;
                }
                (text, range.start, false)
            }
            None if mode == Occurrences::Word => {
                let content = self.line_text(self.editor.cursor_line);
                let chars: Vec<char> = content.chars().collect();
                let column = self.editor.cursor_column;
                // キャレットの直後（無ければ直前）の字が語を作るときだけ
                let probe = if column < chars.len() && is_word(chars[column]) {
                    column
                } else if column > 0 && is_word(chars[column - 1]) {
                    column - 1
                } else {
                    return None;
                };
                let word = crate::app::selection::word_at(&content, probe);
                let text: String = chars[word.clone()].iter().collect();
                let start = self.document.byte_at(self.editor.cursor_line, word.start);
                (text, start, true)
            }
            None => return None,
        };
        let start = boundary(rope, at.saturating_sub(WINDOW), false);
        let end = boundary(rope, at.saturating_add(WINDOW), true);
        let window = rope.byte_slice(start..end).to_string();
        let found = find_all(&window, &needle, at - start, whole);
        Some(
            found
                .into_iter()
                .map(|found| Match {
                    start: found.start + start,
                    end: found.end + start,
                })
                .collect(),
        )
    }
}

fn is_word(ch: char) -> bool {
    !matches!(kind(ch), Kind::Space | Kind::Symbol)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_selected_text_itself_is_not_painted() {
        let found = find_all("ab ab ab", "ab", 3, false);
        assert_eq!(
            found,
            vec![Match { start: 0, end: 2 }, Match { start: 6, end: 8 }]
        );
    }

    #[test]
    fn whole_words_skip_parts_of_longer_words() {
        let found = find_all("foo food foo_bar foo", "foo", 0, true);
        assert_eq!(found, vec![Match { start: 17, end: 20 }]);
    }

    #[test]
    fn japanese_words_break_on_the_kind_of_character() {
        // 漢字の「変換」はひらがなの前後で切れる
        let found = find_all("変換する変換", "変換", 0, true);
        assert_eq!(found.len(), 1);
    }
}

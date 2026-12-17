//! 単語の補完（v3.4.0 R-05）。
//!
//! キャレットの前の語の続きになる語を、文書（キャレットの前後 2 MB）から集める。
//! **近い所にある語を先に並べる**（VS Code の「文書の中の語」と同じ考え）。一覧と選び方は
//! Marp の候補（`marp_assist`）をそのまま使う

use super::super::marp_assist::Completion;
use super::super::App;
use crate::marp::assist::{Candidate, Suggestion};
use crate::search::word::{kind_of, Kind};

/// 前後に見る幅（バイト）
const WINDOW: usize = 2 * 1024 * 1024;
/// 出す候補の数
const LIMIT: usize = 50;

/// 語を作る字の種類。**`_` は英数字に入れる**（`snake_case` を 1 語にする）。記号と空白は語を作らない
fn word_kind(ch: char) -> Option<Kind> {
    if ch == '_' {
        return Some(Kind::Alnum);
    }
    match kind_of(ch) {
        Kind::Space | Kind::Symbol => None,
        kind => Some(kind),
    }
}

/// `before`（キャレットの前の行の中身）の尻にある、打ちかけの語（バイトの長さ）
pub(super) fn prefix_len(before: &str) -> usize {
    let mut chars = before.chars().rev();
    let Some(last) = chars.next() else {
        return 0;
    };
    let Some(kind) = word_kind(last) else {
        return 0;
    };
    let mut len = last.len_utf8();
    for ch in chars {
        if word_kind(ch) != Some(kind) {
            break;
        }
        len += ch.len_utf8();
    }
    len
}

/// `text` から `prefix` で始まる語を集める。`caret` は `text` の中のキャレット（近い順に並べる）。
/// **打ちかけの語そのもの（キャレットに掛かる語）は出さない**
pub(super) fn candidates(text: &str, caret: usize, prefix: &str) -> Vec<String> {
    let mut found: Vec<(usize, &str)> = Vec::new();
    let mut start: Option<(usize, Kind)> = None;
    let mut push = |from: usize, to: usize| {
        let word = &text[from..to];
        // キャレットに掛かる語は、いま打っている語
        if from <= caret && caret <= to {
            return;
        }
        if word.len() > prefix.len() && word.starts_with(prefix) {
            let distance = if to <= caret {
                caret - to
            } else {
                from - caret
            };
            found.push((distance, word));
        }
    };
    for (at, ch) in text.char_indices() {
        let kind = word_kind(ch);
        match (start, kind) {
            (Some((_, current)), Some(kind)) if current == kind => {}
            (Some((from, _)), _) => {
                push(from, at);
                start = kind.map(|kind| (at, kind));
            }
            (None, Some(kind)) => start = Some((at, kind)),
            (None, None) => {}
        }
    }
    if let Some((from, _)) = start {
        push(from, text.len());
    }
    found.sort_by_key(|(distance, _)| *distance);
    let mut out: Vec<String> = Vec::new();
    for (_, word) in found {
        if !out.iter().any(|seen| seen == word) {
            out.push(word.to_owned());
            if out.len() >= LIMIT {
                break;
            }
        }
    }
    out
}

impl App {
    /// 候補を出す（`Ctrl + Space`）
    pub(super) fn complete_word(&mut self) {
        if self.is_multi() || self.editor.rect.is_some() || self.refuse_edit() {
            return;
        }
        // リンクのパスを打っていれば、パスの候補（v3.5.0 R-09）
        if let Some(found) = self.path_suggestion(true) {
            self.completion = Some(found);
            self.completion_key = Some((
                self.document.version(),
                self.editor.cursor_line,
                self.editor.cursor_column,
            ));
            return;
        }
        match self.word_suggestion() {
            Ok(suggestion) => {
                self.completion = Some(Completion::words(suggestion, self.editor.cursor_line));
                // 出口の決め直しで消されないよう、いまの目印を控える
                self.completion_key = Some((
                    self.document.version(),
                    self.editor.cursor_line,
                    self.editor.cursor_column,
                ));
            }
            Err(reason) => self.notice = Some(super::super::notice::Notice::plain(reason)),
        }
    }

    /// 打ち進めた・戻したら、候補を絞り直す。**語の外へ出たら閉じる**（`sync_completion` から呼ぶ）
    pub(in crate::app) fn refine_word_completion(&mut self) {
        let line = self.editor.cursor_line;
        let same_line = self
            .completion
            .as_ref()
            .is_some_and(|completion| completion.line_of() == line);
        let refined = same_line.then(|| self.word_suggestion().ok()).flatten();
        self.completion = refined.map(|suggestion| Completion::words(suggestion, line));
    }

    /// いまのキャレットで出す候補。出せなければ理由
    fn word_suggestion(&self) -> Result<Suggestion, String> {
        let content = self.line_text(self.editor.cursor_line);
        let column_byte = content
            .char_indices()
            .nth(self.editor.cursor_column)
            .map_or(content.len(), |(at, _)| at);
        let before = &content[..column_byte];
        let prefix_len = prefix_len(before);
        if prefix_len == 0 || self.editor.anchor.is_some() {
            return Err("補完する単語がありません（単語の途中で押してください）".to_owned());
        }
        let prefix = &before[column_byte - prefix_len..];
        let rope = self.document.text();
        let caret = self.caret_byte();
        let start = rope.char_to_byte(rope.byte_to_char(caret.saturating_sub(WINDOW)));
        let end = rope
            .char_to_byte(rope.byte_to_char(caret.saturating_add(WINDOW).min(rope.len_bytes())));
        let window = rope.byte_slice(start..end).to_string();
        let words = candidates(&window, caret - start, prefix);
        if words.is_empty() {
            return Err(format!("「{prefix}」で始まる語が文書にありません"));
        }
        Ok(Suggestion {
            from: column_byte - prefix_len,
            to: column_byte,
            items: words
                .into_iter()
                .map(|word| Candidate {
                    label: word.clone(),
                    insert: word,
                    detail: "",
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prefix_is_the_word_before_the_caret() {
        assert_eq!(prefix_len("let foo_ba"), "foo_ba".len());
        assert_eq!(prefix_len("これは漢字"), "漢字".len());
        assert_eq!(prefix_len("a + "), 0);
        assert_eq!(prefix_len(""), 0);
    }

    #[test]
    fn nearer_words_come_first() {
        let text = "apple apricot xx ap yy append";
        let caret = text.find("ap yy").unwrap() + 2;
        assert_eq!(
            candidates(text, caret, "ap"),
            vec!["append", "apricot", "apple"]
        );
    }

    #[test]
    fn the_word_being_typed_and_duplicates_are_left_out() {
        let text = "beta beta be";
        assert_eq!(candidates(text, text.len(), "be"), vec!["beta"]);
    }

    #[test]
    fn words_are_cut_by_character_kind() {
        // 漢字とひらがなは別の語
        let text = "変換する 変数 変";
        assert_eq!(candidates(text, text.len(), "変"), vec!["変数", "変換"]);
    }
}

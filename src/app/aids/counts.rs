//! 文書全体の字数（v3.5.0 R-05）。ステータスバーの `{count}` と「文書の統計」。
//!
//! **打鍵が止まってから裏で数える**（10 MB を数えても打鍵を遅らせない）。古い版の結果は捨てる

use iced::Task;

use super::super::App;
use super::Aid;
use crate::io::aid_settings::StatusCount;
use crate::render::Message;
use crate::search::word::{kind_of, Kind};

/// 打鍵が止まってから数えるまで
const IDLE: std::time::Duration = std::time::Duration::from_millis(400);
/// 原稿用紙 1 枚の行と桁
const SHEET_COLUMNS: usize = 20;
const SHEET_ROWS: usize = 20;

/// 数えた結果
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// 字数（空白と改行を含む）
    pub chars: usize,
    /// 字数（空白と改行を除く）
    pub visible: usize,
    /// 語数（英数字の続きを 1 語、漢字・かなは 1 字を 1 語）
    pub words: usize,
    pub lines: usize,
    /// 段落（空行で区切る）
    pub paragraphs: usize,
    /// 原稿用紙（400 字詰め）の枚数。改行も 1 行と数える目安
    pub sheets: usize,
}

/// 数える
pub fn count(text: &str) -> Counts {
    let mut counts = Counts::default();
    let mut rows = 0usize;
    let mut in_paragraph = false;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        counts.lines += 1;
        if line.trim().is_empty() {
            in_paragraph = false;
        } else if !in_paragraph {
            in_paragraph = true;
            counts.paragraphs += 1;
        }
        let mut length = 0usize;
        let mut in_word = false;
        for ch in line.chars() {
            length += 1;
            let kind = kind_of(ch);
            if kind != Kind::Space {
                counts.visible += 1;
            }
            match kind {
                Kind::Alnum => {
                    if !in_word {
                        counts.words += 1;
                    }
                    in_word = true;
                }
                Kind::Hiragana | Kind::Katakana | Kind::Han => {
                    counts.words += 1;
                    in_word = false;
                }
                Kind::Space | Kind::Symbol => in_word = in_word && ch == '_',
            }
        }
        counts.chars += length;
        rows += length.div_ceil(SHEET_COLUMNS).max(1);
    }
    // 改行も 1 字と数える（空白を含む字数）
    counts.chars += counts.lines - 1;
    // 末尾の改行の後ろの空の行は数えない
    if text.ends_with('\n') {
        counts.lines -= 1;
        rows -= 1;
    }
    counts.sheets = if counts.visible == 0 {
        0
    } else {
        rows.div_ceil(SHEET_ROWS)
    };
    counts
}

/// 3 桁ごとに区切る
pub fn grouped(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// `{count}` の中身（頭の ` ・ ` 込み。出さないなら空）
pub fn status_text(counts: &Counts, mode: StatusCount, skip_spaces: bool) -> String {
    let chars = grouped(if skip_spaces {
        counts.visible
    } else {
        counts.chars
    });
    match mode {
        StatusCount::Off => String::new(),
        StatusCount::Chars => format!(" ・ {chars} 字"),
        StatusCount::Words => format!(" ・ {chars} 字 {} 語", grouped(counts.words)),
        StatusCount::Manuscript => {
            format!(" ・ {chars} 字（原稿用紙 {} 枚）", grouped(counts.sheets))
        }
    }
}

impl App {
    /// ステータスバーの `{count}`（数え終わっていなければ前の結果）
    pub(in crate::app) fn status_count(&self) -> String {
        let mode = self.settings.aid.status_count;
        match self.aids.counts {
            Some((_, counts)) => status_text(&counts, mode, self.settings.aid.count_skip_spaces),
            None => String::new(),
        }
    }

    /// 数え直す（キャレットの点滅の刻み。打鍵が止まってから）
    pub(in crate::app) fn poll_counts(&mut self) -> Task<Message> {
        if self.settings.aid.status_count == StatusCount::Off {
            return Task::none();
        }
        let version = self.document.version();
        let done = self.aids.counts.map(|(at, _)| at);
        if done == Some(version) || self.aids.counts_pending == Some(version) {
            return Task::none();
        }
        // 一度も数えていなければ待たない（開いた直後に出す）
        if done.is_some() && self.aids.edited_at.is_some_and(|at| at.elapsed() < IDLE) {
            return Task::none();
        }
        self.aids.counts_pending = Some(version);
        let text = self.document.text().clone();
        let (sender, receiver) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = sender.send(count(&text.to_string()));
        });
        Task::perform(
            async move { receiver.await.unwrap_or_default() },
            move |counts| Message::Aid(Aid::Counts { version, counts }),
        )
    }

    /// 数え終わった。**古い版の結果も出す**（次に数え直すまで前の値を残すより近い）
    pub(super) fn accept_counts(&mut self, version: u64, counts: Counts) {
        if self.aids.counts_pending == Some(version) {
            self.aids.counts_pending = None;
        }
        self.aids.counts = Some((version, counts));
    }

    /// 「文書の統計」を知らせに出す
    pub(super) fn document_stats(&mut self) {
        let counts = count(&self.document.text().to_string());
        self.aids.counts = Some((self.document.version(), counts));
        self.notice = Some(crate::app::notice::Notice::plain(format!(
            "文字数 {}（空白・改行を除く {}） ・ 単語数 {} ・ 行数 {} ・ 段落 {} ・ 原稿用紙 {} 枚",
            grouped(counts.chars),
            grouped(counts.visible),
            grouped(counts.words),
            grouped(counts.lines),
            grouped(counts.paragraphs),
            grouped(counts.sheets),
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_chars_words_lines_and_paragraphs() {
        let counts = count("Hello world\n日本語です\n\nnext_one 2\n");
        assert_eq!(counts.lines, 4);
        assert_eq!(counts.paragraphs, 2);
        // 空行を除く 3 行と改行 4 つ
        assert_eq!(counts.chars, 11 + 5 + 10 + 4);
        assert_eq!(counts.visible, 10 + 5 + 9);
        // Hello・world・日・本・語・で・す・next_one・2
        assert_eq!(counts.words, 9);
    }

    #[test]
    fn manuscript_sheets_count_each_line_as_a_row() {
        assert_eq!(count("").sheets, 0);
        assert_eq!(count("あ").sheets, 1);
        // 20 行で 1 枚、21 行で 2 枚
        assert_eq!(count(&"あ\n".repeat(20)).sheets, 1);
        assert_eq!(count(&"あ\n".repeat(21)).sheets, 2);
        // 21 字の行は 2 行ぶん
        assert_eq!(count(&format!("{}\n", "あ".repeat(21))).sheets, 1);
    }

    #[test]
    fn the_status_text_follows_the_setting() {
        let counts = count("ab cd");
        assert_eq!(status_text(&counts, StatusCount::Off, true), "");
        assert_eq!(status_text(&counts, StatusCount::Chars, true), " ・ 4 字");
        assert_eq!(status_text(&counts, StatusCount::Chars, false), " ・ 5 字");
        assert_eq!(
            status_text(&counts, StatusCount::Words, true),
            " ・ 4 字 2 語"
        );
        assert_eq!(grouped(1234567), "1,234,567");
    }
}

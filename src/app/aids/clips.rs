//! クリップボードの履歴（v3.5.0 R-14）。
//!
//! この窓で切り取り・コピーしたものを新しい順に覚える（**設定ファイルには残さない**。ほかの窓・アプリとは
//! 分け合わない）。「クリップボードの履歴から貼り付け」で、補完と同じ一覧に出して選ばせる

use iced::Task;

use super::super::marp_assist::{Completion, CompletionKind};
use super::super::notice::Notice;
use super::super::App;
use crate::marp::assist::{Candidate, Suggestion};
use crate::render::Message;

/// 覚える 1 つの大きさの上限（バイト）。大きな写しで覚えるものを膨らませない
const CLIP_MAX: usize = 1024 * 1024;
/// 一覧に出す名前の長さ（字）
const LABEL_CHARS: usize = 40;

/// 一覧に出す名前（頭の行を縮め、行の数を添える）
pub(super) fn clip_label(text: &str) -> String {
    let first = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    let first = first.trim();
    let mut label: String = first.chars().take(LABEL_CHARS).collect();
    if first.chars().count() > LABEL_CHARS {
        label.push('…');
    }
    let lines = text.lines().count();
    if lines > 1 {
        label.push_str(&format!("（{lines} 行）"));
    }
    label
}

impl App {
    /// クリップボードへ書き、履歴に覚える（切り取り・コピー）
    pub(in crate::app) fn clip_write(&mut self, text: String) -> Task<Message> {
        self.remember_clip(&text);
        iced::clipboard::write(text)
    }

    fn remember_clip(&mut self, text: &str) {
        if !self.settings.aid.clipboard_history || text.is_empty() || text.len() > CLIP_MAX {
            return;
        }
        let limit = self.settings.aid.clipboard_history_limit.max(1) as usize;
        let clips = &mut self.aids.clips;
        clips.retain(|clip| clip != text);
        clips.insert(0, text.to_owned());
        clips.truncate(limit);
    }

    /// 覚える数を減らした・切った（設定画面）
    pub(super) fn trim_clips(&mut self) {
        if self.settings.aid.clipboard_history {
            let limit = self.settings.aid.clipboard_history_limit.max(1) as usize;
            self.aids.clips.truncate(limit);
        } else {
            self.aids.clips.clear();
        }
    }

    /// 「クリップボードの履歴から貼り付け」。選んでいれば（1 行の中なら）そこを置き換える
    pub(super) fn clipboard_history(&mut self) {
        if self.is_multi() || self.refuse_edit() {
            return;
        }
        if !self.settings.aid.clipboard_history {
            self.notice = Some(Notice::plain(
                "クリップボードの履歴は切ってあります（設定の「編集補助」で入れられます）"
                    .to_owned(),
            ));
            return;
        }
        if self.aids.clips.is_empty() {
            self.notice = Some(Notice::plain(
                "この窓ではまだ切り取り・コピーしていません".to_owned(),
            ));
            return;
        }
        let line = self.editor.cursor_line;
        let line_start = self.document.byte_at(line, 0);
        let caret = self.caret_byte() - line_start;
        let (from, to) = match self.selected() {
            Some(range)
                if self.document.position_at(range.start).0 == line
                    && self.document.position_at(range.end).0 == line =>
            {
                (range.start - line_start, range.end - line_start)
            }
            _ => (caret, caret),
        };
        let items = self
            .aids
            .clips
            .iter()
            .map(|clip| Candidate {
                label: clip_label(clip),
                insert: clip.clone(),
                detail: "",
            })
            .collect();
        self.completion = Some(Completion::of(
            CompletionKind::Clipboard,
            Suggestion { from, to, items },
            line,
        ));
        // 出口の決め直しで消されないよう、いまの目印を控える
        self.completion_key = Some((
            self.document.version(),
            self.editor.cursor_line,
            self.editor.cursor_column,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_short_and_count_lines() {
        assert_eq!(clip_label("abc"), "abc");
        assert_eq!(clip_label("\n  first\nsecond\n"), "first（3 行）");
        let long = "あ".repeat(50);
        assert_eq!(clip_label(&long).chars().count(), LABEL_CHARS + 1);
    }
}

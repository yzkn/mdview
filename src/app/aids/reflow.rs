//! 段落を詰め直す（v3.5.0 R-13。`Alt + Q`）。詰め方は `crate::edit::reflow`。
//!
//! 選んだ範囲の行（無ければキャレットの段落）を、設定の桁で折り返し直す。**1 回の取り消しで戻る**

use super::super::notice::Notice;
use super::super::App;

impl App {
    pub(super) fn reflow_paragraph(&mut self) {
        if self.is_multi() || self.refuse_edit() {
            return;
        }
        let rope = self.document.text();
        let total = rope.len_lines();
        let blank = |line: usize| rope.line(line).chars().all(char::is_whitespace);
        let (first, last) = match self.selected() {
            Some(range) => (
                rope.byte_to_line(range.start),
                rope.byte_to_line(range.end.saturating_sub(1).max(range.start)),
            ),
            None => {
                let line = self.editor.cursor_line.min(total.saturating_sub(1));
                if blank(line) {
                    return;
                }
                let mut top = line;
                while top > 0 && !blank(top - 1) {
                    top -= 1;
                }
                let mut bottom = line;
                while bottom + 1 < total && !blank(bottom + 1) {
                    bottom += 1;
                }
                (top, bottom)
            }
        };
        // コードブロックの中なら触らない（頭からの ``` の数で決める）
        let fences = (0..first)
            .filter(|line| {
                let text = rope.line(*line).to_string();
                let text = text.trim_start();
                text.starts_with("```") || text.starts_with("~~~")
            })
            .count();
        if fences % 2 == 1 {
            self.notice = Some(Notice::plain(
                "コードブロックの中は詰め直しません".to_owned(),
            ));
            return;
        }
        let start = rope.line_to_byte(first);
        let end = if last + 1 < total {
            rope.line_to_byte(last + 1)
        } else {
            rope.len_bytes()
        };
        let source = rope.byte_slice(start..end).to_string();
        let column = self.settings.aid.reflow_column as usize;
        let result = crate::edit::reflow::reflow(&source, column);
        if result == source {
            return;
        }
        let caret = start + result.trim_end_matches('\n').len();
        self.replace_range(start..end, source, result);
        self.move_caret_to_byte(caret);
        self.editor.anchor = None;
    }
}

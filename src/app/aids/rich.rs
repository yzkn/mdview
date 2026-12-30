//! 選んだ範囲を行ごとのキャレットに（v3.5.0 R-06）・HTML を Markdown にして貼る・書式なしで貼る（R-07）・
//! HTML として写す（R-08）。
//!
//! クリップボードは裏で読み書きする（ほかのアプリが掴んでいると待つことがあるため。画像の貼り付けと同じ）

use iced::Task;

use super::super::multi::Sel;
use super::super::{App, ViewMode};
use super::Aid;
use crate::render::Message;

/// クリップボードの HTML を Markdown に直す。**HTML が無い・構造が無ければ `None`**
fn read_html() -> Option<String> {
    let mut clipboard = super::super::features::retry_clipboard(arboard::Clipboard::new).ok()?;
    let html = super::super::features::retry_clipboard(|| clipboard.get().html()).ok()?;
    crate::edit::html_md::to_markdown(&html)
}

/// HTML と文字をクリップボードへ書く。戻りは知らせの文
fn write_html(html: String, text: String) -> String {
    let result = super::super::features::retry_clipboard(arboard::Clipboard::new).and_then(
        |mut clipboard| {
            super::super::features::retry_clipboard(|| {
                clipboard.set().html(html.clone(), Some(text.clone()))
            })
        },
    );
    match result {
        Ok(()) => "HTML としてコピーしました（書式付きで貼れます）".to_owned(),
        Err(error) => format!("クリップボードに書けません: {error}"),
    }
}

/// HTML として写すときの中身（`style` なら見た目の指定を付ける）
pub(super) fn rich_html(body: &str, style: bool) -> String {
    if style {
        format!(
            "<html><head><meta charset=\"utf-8\"><style>{}</style></head><body>{body}</body></html>",
            crate::export::html::stylesheet()
        )
    } else {
        format!("<html><head><meta charset=\"utf-8\"></head><body>{body}</body></html>")
    }
}

impl App {
    /// 選んだ範囲の行ごとにキャレットを置く（R-06）
    pub(super) fn split_into_lines(&mut self) {
        if self.mode == ViewMode::Wysiwyg || self.is_multi() {
            return;
        }
        let Some(range) = self.selected() else {
            return;
        };
        let rope = self.document.text();
        let first = rope.byte_to_line(range.start);
        // 終わりが行頭なら、その行は含めない
        let last = rope.byte_to_line(range.end.saturating_sub(1).max(range.start));
        let keep = self.settings.aid.split_lines_keep;
        let mut all = Vec::with_capacity(last - first + 1);
        for line in first..=last {
            let start = rope.line_to_byte(line);
            let content = rope.line(line).to_string();
            let content_end = start + content.trim_end_matches(['\n', '\r']).len();
            let from = range.start.max(start).min(content_end);
            let to = range.end.min(content_end).max(from);
            all.push(Sel {
                anchor: if keep { from } else { to },
                head: to,
                primary: line == last,
                goal: None,
            });
        }
        self.set_selections(all);
        self.follow_cursor();
    }

    /// 貼り付けで、まず HTML を見に行くか（R-07）。見に行くなら読む仕事を返す
    pub(in crate::app) fn paste_html_task(&self) -> Option<Task<Message>> {
        if !self.settings.aid.paste_html || !self.markdown_assist() {
            return None;
        }
        Some(Task::perform(async { read_html() }, |markdown| {
            Message::Aid(Aid::PastedHtml(markdown))
        }))
    }

    /// HTML を読んだ結果（R-07）。直せなければいつもの貼り付け（画像・文字）へ
    pub(super) fn pasted_html(&mut self, markdown: Option<String>) -> Task<Message> {
        match markdown {
            Some(markdown) => {
                if !self.refuse_edit() {
                    self.paste_text(&markdown);
                }
                Task::none()
            }
            None => self.paste_without_html(),
        }
    }

    /// 書式なしで貼る（R-07）。HTML の変換・画像・URL のリンク化・行ごとの貼り付けをしない
    pub(super) fn paste_plain(&mut self) -> Task<Message> {
        if self.refuse_edit() {
            return Task::none();
        }
        iced::clipboard::read().map(|text| Message::Aid(Aid::PlainText(text)))
    }

    pub(super) fn pasted_plain(&mut self, text: Option<String>) {
        let Some(text) = text.filter(|text| !text.is_empty()) else {
            return;
        };
        if self.refuse_edit() {
            return;
        }
        let text = super::super::normalize_newlines(&text);
        if self.is_multi() {
            self.multi_insert(&text);
        } else {
            self.insert(&text);
        }
    }

    /// HTML として写す（R-08）。選んだ範囲、無ければ文書全体
    pub(super) fn copy_as_html(&mut self) -> Task<Message> {
        let rope = self.document.text();
        let source = match self.selected() {
            Some(range) => rope.byte_slice(range).to_string(),
            None => rope.to_string(),
        };
        // 見ている画面で伏せていれば、伏せて写す（v5.1.0 R-06）
        let source = match self.mask() {
            Some(mask)
                if matches!(
                    self.mode,
                    crate::render::ViewMode::Preview | crate::render::ViewMode::Wysiwyg
                ) =>
            {
                crate::mask::mask_document(&crate::document::Document::from_text(source), mask)
            }
            _ => source,
        };
        let base = self.meta.base_dir().map(std::path::Path::to_path_buf);
        let style = self.settings.aid.rich_copy_style;
        Task::perform(
            async move {
                let body = crate::export::html::fragment(&source, base.as_deref());
                write_html(rich_html(&body, style), source)
            },
            |text| Message::Aid(Aid::Notice(text)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_style_is_added_only_when_asked() {
        assert!(rich_html("<p>a</p>", true).contains("<style>"));
        assert!(!rich_html("<p>a</p>", false).contains("<style>"));
    }
}

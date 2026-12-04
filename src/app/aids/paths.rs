//! リンク・画像のパスの補完（v3.5.0 R-09）。
//!
//! `](`・`<img src="` の後ろを打っているとき、文書の置き場からのフォルダー・ファイルを候補に出す。
//! 一覧は単語の補完と同じもの（`Completion`）。**フォルダーの中身は覚えておき、フォルダーが変わったときだけ読む**
//! （打つたびにディスクを読まない）

use std::path::{Path, PathBuf};

use super::super::marp_assist::{Completion, CompletionKind};
use super::super::App;
use crate::io::aid_settings::PathComplete;
use crate::marp::assist::{Candidate, Suggestion};

/// 出す候補の数
const LIMIT: usize = 200;

/// `before`（キャレットの前の行の中身）の尻で、パスを打っている所の頭（バイト）。打っていなければ `None`
pub(super) fn path_start(before: &str) -> Option<usize> {
    let link = before.rfind("](").map(|at| at + 2);
    let image = before.rfind("src=\"").map(|at| at + 5);
    let start = link.max(image)?;
    let typed = &before[start..];
    // 閉じた・空白を打った・URL・ページの中の印なら出さない
    if typed.contains([')', '"', ' ', '<', '>'])
        || typed.contains("://")
        || typed.starts_with('#')
        || typed.starts_with("mailto:")
    {
        return None;
    }
    Some(start)
}

/// 打ちかけのパスを、フォルダーの部分（`/` まで）と名前の頭に分ける
pub(super) fn split_typed(typed: &str) -> (&str, &str) {
    match typed.rfind('/') {
        Some(at) => (&typed[..=at], &typed[at + 1..]),
        None => ("", typed),
    }
}

/// フォルダーの中身（名前・フォルダーか）。フォルダーを先に、名前の順
fn read_folder(folder: &Path) -> Vec<(String, bool)> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut out: Vec<(String, bool)> = entries
        .filter_map(Result::ok)
        .map(|entry| {
            let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
            (entry.file_name().to_string_lossy().into_owned(), is_dir)
        })
        .collect();
    out.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });
    out
}

/// 候補を絞る（大文字小文字を区別しない。`.` で始まる名前は `.` を打ったときだけ）
pub(super) fn matching(entries: &[(String, bool)], prefix: &str) -> Vec<Candidate> {
    let lower = prefix.to_lowercase();
    entries
        .iter()
        .filter(|(name, _)| !name.starts_with('.') || prefix.starts_with('.'))
        .filter(|(name, _)| name.to_lowercase().starts_with(&lower))
        .take(LIMIT)
        .map(|(name, is_dir)| {
            // 空白は Markdown のリンク先を切るので %20 にする
            let encoded = name.replace(' ', "%20");
            let (label, insert) = if *is_dir {
                (format!("{name}/"), format!("{encoded}/"))
            } else {
                (name.clone(), encoded)
            };
            Candidate {
                label,
                insert,
                detail: if *is_dir { "フォルダー" } else { "" },
            }
        })
        .collect()
}

/// 覚えておくフォルダーの中身
#[derive(Debug, Default)]
pub(in crate::app) struct PathCache {
    folder: Option<PathBuf>,
    entries: Vec<(String, bool)>,
}

impl App {
    /// いまのキャレットで出すパスの候補（設定・文書の種類・置き場を見て）。`by_key` は `Ctrl + Space` で呼んだか
    pub(in crate::app) fn path_suggestion(&mut self, by_key: bool) -> Option<Completion> {
        let mode = self.settings.aid.path_complete;
        let wanted = match mode {
            PathComplete::Off => false,
            PathComplete::Key => by_key,
            PathComplete::Auto => true,
        };
        if !wanted || !self.markdown_assist() || self.editor.anchor.is_some() {
            return None;
        }
        let base = self.meta.base_dir()?.to_path_buf();
        let line = self.editor.cursor_line;
        let content = self.line_text(line);
        let column = content
            .char_indices()
            .nth(self.editor.cursor_column)
            .map_or(content.len(), |(at, _)| at);
        let before = &content[..column];
        let start = path_start(before)?;
        let (folder, prefix) = split_typed(&before[start..]);
        // `/` で始まるパスは置き場からと読む（サイトの根は分からない）
        let relative = folder.trim_start_matches('/').replace("%20", " ");
        let folder_path = base.join(&relative);
        if self.aids.paths.folder.as_deref() != Some(folder_path.as_path()) {
            self.aids.paths.entries = read_folder(&folder_path);
            self.aids.paths.folder = Some(folder_path);
        }
        let items = matching(&self.aids.paths.entries, prefix);
        if items.is_empty() {
            return None;
        }
        Some(Completion::of(
            CompletionKind::Path,
            Suggestion {
                from: start + folder.len(),
                to: column,
                items,
            },
            line,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_starts_after_the_link_or_the_src() {
        assert_eq!(path_start("see [a](img"), Some(8));
        assert_eq!(path_start("![図](images/a"), Some("![図](".len()));
        assert_eq!(path_start("<img src=\"pic"), Some(10));
        // 閉じた・URL・ページの中の印・空白
        assert_eq!(path_start("[a](b) c"), None);
        assert_eq!(path_start("[a](https://x"), None);
        assert_eq!(path_start("[a](#head"), None);
        assert_eq!(path_start("plain text"), None);
    }

    #[test]
    fn the_folder_and_the_name_are_split() {
        assert_eq!(split_typed("images/sub/pi"), ("images/sub/", "pi"));
        assert_eq!(split_typed("pi"), ("", "pi"));
    }

    #[test]
    fn candidates_are_filtered_and_encoded() {
        let entries = vec![
            ("Images".to_owned(), true),
            (".git".to_owned(), true),
            ("my pic.png".to_owned(), false),
            ("notes.md".to_owned(), false),
        ];
        let labels: Vec<_> = matching(&entries, "")
            .into_iter()
            .map(|item| item.insert)
            .collect();
        assert_eq!(labels, vec!["Images/", "my%20pic.png", "notes.md"]);
        assert_eq!(matching(&entries, "im").len(), 1);
        assert_eq!(matching(&entries, ".g").len(), 1);
    }
}

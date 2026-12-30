//! 行の先頭の `/` で、書式を選んで入れる（v5.2.0 R-10）。
//!
//! 一覧の出し方・選び方は、ほかの補完と同じ（`marp_assist`）。中身はスニペットの書き方で持ち、
//! 選んだら `/` と絞り込みの字を消して広げる（[`App::insert_snippet`]）。
//!
//! - **打ったときだけ出す。** `/usr/bin` と書いてある行へキャレットを動かしただけでは出さない
//!   （出すと、Enter で書式が入る）
//! - 英語の名前は頭から合うものだけを出す。途中でも合うと、パスを打っている間に候補が残りやすい

use super::super::marp_assist::{Completion, CompletionKind};
use super::super::App;
use crate::edit::snippet::Snippet;
use crate::marp::assist::{self, Candidate, Suggestion};
use crate::parse::BlockKind;

/// 書式（一覧の名前・添える字・英語の名前・中身）
const FORMATS: [(&str, &str, &[&str], &str); 24] = [
    ("見出し 1", "h1", &["h1", "heading1"], "# $0"),
    ("見出し 2", "h2", &["h2", "heading2"], "## $0"),
    ("見出し 3", "h3", &["h3", "heading3"], "### $0"),
    ("見出し 4", "h4", &["h4", "heading4"], "#### $0"),
    ("見出し 5", "h5", &["h5", "heading5"], "##### $0"),
    ("見出し 6", "h6", &["h6", "heading6"], "###### $0"),
    ("箇条書き", "list", &["list", "ul", "bullet"], "- $0"),
    ("番号付きリスト", "number", &["number", "ol"], "1. $0"),
    (
        "チェックリスト",
        "todo",
        &["todo", "task", "check"],
        "- [ ] $0",
    ),
    ("引用", "quote", &["quote"], "> $0"),
    (
        "アラート（NOTE）",
        "note",
        &["note", "alert"],
        "> [!NOTE]\n> $0",
    ),
    (
        "アラート（TIP）",
        "tip",
        &["tip", "alert"],
        "> [!TIP]\n> $0",
    ),
    (
        "アラート（IMPORTANT）",
        "important",
        &["important", "alert"],
        "> [!IMPORTANT]\n> $0",
    ),
    (
        "アラート（WARNING）",
        "warning",
        &["warning", "alert"],
        "> [!WARNING]\n> $0",
    ),
    (
        "アラート（CAUTION）",
        "caution",
        &["caution", "alert"],
        "> [!CAUTION]\n> $0",
    ),
    ("コードブロック", "code", &["code"], "```$1\n$0\n```"),
    (
        "表",
        "table",
        &["table"],
        "| ${1:列 1} | ${2:列 2} |\n|---|---|\n| $3 | $0 |",
    ),
    ("水平線", "hr", &["hr", "rule"], RULE),
    (
        "リンク",
        "link",
        &["link", "url"],
        "[${1:題名}](${2:https://})$0",
    ),
    (
        "画像",
        "image",
        &["image", "img"],
        "![${1:説明}](${2:images/})$0",
    ),
    (
        "Mermaid の図",
        "mermaid",
        &["mermaid", "diagram"],
        "```mermaid\nflowchart TD\n    A[${1:開始}] --> B[${2:終了}]\n```\n$0",
    ),
    ("数式", "math", &["math"], "$$\n$0\n$$"),
    ("目次", "toc", &["toc"], TOC),
    ("日付", "date", &["date", "today"], "${date}$0"),
];

const RULE: &str = "---\n$0";
/// 目次は、選んだときに文書から作る
const TOC: &str = "<!-- TOC -->";

/// 行の頭から `/` までの、続きの行に付ける字（引用の記号はそのまま、リストの記号は同じ幅の空白）。
/// `before` はキャレットまでの行。行の先頭の `/` でなければ `None`
fn start(before: &str) -> Option<(usize, String)> {
    let mut at = 0;
    let mut carry = String::new();
    loop {
        let rest = &before[at..];
        let blank = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        carry.push_str(&rest[..blank]);
        at += blank;
        let rest = &before[at..];
        if rest.starts_with('/') {
            return Some((at, carry));
        }
        if rest.starts_with('>') {
            carry.push('>');
            at += 1;
            continue;
        }
        let marker = marker(rest)?;
        carry.push_str(&" ".repeat(marker));
        at += marker;
    }
}

/// リストの記号の長さ（後ろの空白 1 つと、チェックの欄を含む）
fn marker(text: &str) -> Option<usize> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let mark = match text.as_bytes().get(digits)? {
        b'-' | b'*' | b'+' if digits == 0 => 1,
        b'.' | b')' if (1..=9).contains(&digits) => digits + 1,
        _ => return None,
    };
    let rest = text[mark..].strip_prefix(' ')?;
    let task = ["[ ] ", "[x] ", "[X] "]
        .iter()
        .any(|task| rest.starts_with(task));
    Some(mark + 1 + if task { 4 } else { 0 })
}

/// 合う書式。`typed` は `/` の後ろに打った字
fn matching<'a>(typed: &str, snippets: impl Iterator<Item = &'a Snippet>) -> Vec<Candidate> {
    let lower = typed.to_lowercase();
    let mut out: Vec<Candidate> = FORMATS
        .iter()
        .filter(|(label, _, names, _)| {
            label.to_lowercase().contains(&lower) && !lower.is_ascii()
                || names.iter().any(|name| name.starts_with(&lower))
        })
        .map(|(label, name, _, body)| Candidate {
            label: (*label).to_owned(),
            insert: (*body).to_owned(),
            detail: name,
        })
        .collect();
    // 初めから入っているスニペットは、上の書式と重なるので出さない（書き換えてあれば出す）
    let built_in = crate::edit::snippet::defaults();
    out.extend(
        snippets
            .filter(|snippet| {
                let same = built_in.contains(snippet)
                    && FORMATS.iter().any(|(label, ..)| *label == snippet.name);
                !same
                    && (snippet.name.to_lowercase().contains(&lower)
                        && (!lower.is_ascii() || lower.is_empty())
                        || (snippet.name.to_lowercase().starts_with(&lower)
                            || !snippet.prefix.is_empty()
                                && snippet.prefix.to_lowercase().starts_with(&lower)))
            })
            .map(|snippet| Candidate {
                label: snippet.name.clone(),
                insert: snippet.body.clone(),
                detail: "スニペット",
            }),
    );
    out
}

impl App {
    /// いまのキャレットで出す書式の候補。`typed` は本文が変わったところか
    pub(in crate::app) fn slash_suggestion(&mut self, typed: bool) -> Option<Completion> {
        if !self.settings.aid.slash_insert
            || !self.markdown_assist()
            || self.editor.anchor.is_some()
        {
            return None;
        }
        let line = self.editor.cursor_line;
        let content = self.line_text(line);
        let column = content
            .char_indices()
            .nth(self.editor.cursor_column)
            .map_or(content.len(), |(at, _)| at);
        let before = &content[..column];
        let Some((from, _)) = start(before) else {
            self.aids.slash_closed = None;
            return None;
        };
        // Esc で閉じた `/` では、もう出さない
        if !typed || self.aids.slash_closed == Some((line, from)) {
            return None;
        }
        let query = &before[from + 1..];
        if query.contains(char::is_whitespace) || self.in_raw_text(line) {
            return None;
        }
        let items = matching(query, self.all_snippets());
        if items.is_empty() {
            return None;
        }
        Some(Completion::of(
            CompletionKind::Slash,
            Suggestion {
                from,
                to: column,
                items,
            },
            line,
        ))
    }

    /// コードブロック・数式・frontmatter の中か（書式が効かない所）
    fn in_raw_text(&self, line: usize) -> bool {
        let rope = self.document.text();
        let head: Vec<String> = rope
            .lines()
            .take((line + 1).min(400))
            .map(|line| line.to_string().trim_end().to_owned())
            .collect();
        if assist::place_of(head.iter().map(String::as_str), line) == assist::Place::Frontmatter {
            return true;
        }
        let start = self.document.byte_at(line, 0);
        let Some(block) = self
            .document
            .block_at_byte(start)
            .and_then(|index| self.document.blocks().get(index))
            .filter(|block| block.bytes.contains(&start))
        else {
            return false;
        };
        if matches!(block.kind, BlockKind::Code { .. }) {
            return true;
        }
        // リスト・引用の中のコードと、`$$` の数式。**この行より前の囲みの数で見る**
        let text = rope.byte_slice(block.bytes.start..start).to_string();
        let mut fence: Option<&str> = None;
        let mut math = false;
        for line in text.lines() {
            let line = line.trim_start_matches([' ', '\t', '>']);
            let line = marker(line).map_or(line, |at| line[at..].trim_start());
            match fence {
                Some(open) if line.starts_with(open) => fence = None,
                Some(_) => {}
                None if line.starts_with("```") => fence = Some("```"),
                None if line.starts_with("~~~") => fence = Some("~~~"),
                None => math ^= line.matches("$$").count() % 2 == 1,
            }
        }
        fence.is_some() || math
    }

    /// 選んだ書式を入れる。`/` と絞り込みの字は消す
    pub(in crate::app) fn accept_slash(&mut self, line: usize, suggestion: &Suggestion, at: usize) {
        let Some(item) = suggestion.items.get(at) else {
            return;
        };
        let head = self.document.byte_at(line, 0);
        let range = head + suggestion.from..head + suggestion.to;
        let content = self.line_text(line);
        let carry = start(&content).map_or_else(String::new, |(_, carry)| carry);
        // 字下げは `insert_snippet` が付けるので、その後ろだけを足す
        let lead = content.len() - content.trim_start_matches([' ', '\t']).len();
        let carry = carry.get(lead..).unwrap_or_default();
        if item.insert == TOC {
            self.insert_toc_at(range);
            return;
        }
        let mut body = item.insert.clone();
        // 段落のすぐ下の `---` は見出しになるので、1 行空ける
        if body == RULE && line > 0 && !self.line_text(line - 1).trim().is_empty() {
            body.insert(0, '\n');
        }
        let snippet = Snippet {
            name: item.label.clone(),
            prefix: String::new(),
            body: body.replace('\n', &format!("\n{carry}")),
        };
        self.insert_snippet(&snippet, Some(range));
    }

    /// 目次を入れる（`/` を消すのと 1 回の編集にする）。もうあれば `/` を消さずに知らせる
    fn insert_toc_at(&mut self, range: std::ops::Range<usize>) {
        use crate::edit::toc;
        let mut text = self.document.text().to_string();
        if toc::has_toc(&text) {
            self.notice = Some(super::super::notice::Notice::plain(
                "目次はすでにあります。更新するときは「目次を更新」を使います".to_owned(),
            ));
            return;
        }
        let removed = text[range.clone()].to_owned();
        text.replace_range(range.clone(), "");
        let block = toc::block(&text, self.settings.toc_depth);
        let end = range.start + block.len();
        self.replace_range(range, removed, block);
        self.move_caret_to_byte(end);
        self.editor.anchor = None;
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{DocumentMeta, Message};
    use super::*;
    use crate::render::Action;

    fn app(text: &str) -> App {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        app.replace_document(text.to_owned(), DocumentMeta::untitled());
        let end = app.document.text().len_bytes();
        app.move_caret_to_byte(end);
        let _ = app.update(Message::MenuTick);
        app
    }

    fn typed(app: &mut App, text: &str) {
        for c in text.chars() {
            let _ = app.update(Message::Editor(Action::Insert(c.to_string())));
        }
    }

    fn labels(app: &App) -> Vec<String> {
        app.completion
            .as_ref()
            .filter(|found| found.kind == CompletionKind::Slash)
            .map(|found| {
                found
                    .suggestion
                    .items
                    .iter()
                    .map(|item| item.label.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn pick(before: &str, query: &str) -> (String, String) {
        let mut app = app(before);
        typed(&mut app, query);
        assert!(!labels(&app).is_empty(), "{query}");
        let _ = app.update(Message::Editor(Action::Insert("\n".to_owned())));
        let text = app.document.text().to_string();
        let after = text[app.caret_byte()..].to_owned();
        let _ = app.update(Message::Undo);
        assert_eq!(
            app.document.text().to_string(),
            format!("{before}{query}"),
            "1 回で戻る"
        );
        (text, after)
    }

    #[test]
    fn a_slash_at_the_start_opens_the_list() {
        let mut app = app("");
        typed(&mut app, "/");
        assert!(labels(&app).len() > FORMATS.len(), "スニペットも出る");
        assert_eq!(
            labels(&app).iter().filter(|label| *label == "表").count(),
            1
        );
        typed(&mut app, "tab");
        assert_eq!(labels(&app), ["表"]);
        for before in ["  ", "- ", "1. ", "- [ ] ", "> ", "> - "] {
            let mut app = self::app(before);
            typed(&mut app, "/");
            assert!(!labels(&app).is_empty(), "{before:?}");
        }
        let mut app = self::app("");
        typed(&mut app, "/見出し");
        assert_eq!(labels(&app).len(), 6);
    }

    /// 起動して最初に打った 1 字でも出る（目印がまだ無い）
    #[test]
    fn the_first_key_after_start_opens_the_list() {
        let mut app = App::new().0;
        app.completion_key = None;
        typed(&mut app, "/");
        assert!(!labels(&app).is_empty());
    }

    /// パス・文の途中・コードなどでは出さない
    #[test]
    fn it_stays_out_of_the_way() {
        let mut app = app("");
        typed(&mut app, "/usr/bin");
        assert!(labels(&app).is_empty());
        typed(&mut app, "\n");
        assert_eq!(app.document.text().to_string(), "/usr/bin\n");
        for before in [
            "a ",
            "```sh\n",
            "$$\n",
            "---\ntitle: x\n",
            "- a\n  ```\n  ",
            "https:/",
        ] {
            let mut app = self::app(before);
            typed(&mut app, "/");
            assert!(labels(&app).is_empty(), "{before:?}");
        }
        // 数式・コードを閉じた後は出す
        for before in ["$$\nx\n$$\n\n", "```\nx\n```\n"] {
            let mut app = self::app(before);
            typed(&mut app, "/");
            assert!(!labels(&app).is_empty(), "{before:?}");
        }
        // 書いてある `/` へ動かしただけでは出さない
        let mut app = self::app("/h1\nx");
        app.move_caret_to_byte(3);
        let _ = app.update(Message::MenuTick);
        assert!(labels(&app).is_empty());
        app.settings.aid.slash_insert = false;
        let mut off = self::app("");
        off.settings.aid.slash_insert = false;
        typed(&mut off, "/");
        assert!(labels(&off).is_empty());
    }

    /// 空白・Esc で閉じ、打った字は残る。閉じた `/` では出し直さない
    #[test]
    fn escape_and_space_close_it() {
        let mut app = app("");
        typed(&mut app, "/t");
        let _ = app.update(Message::CloseCompletion);
        typed(&mut app, "a");
        assert!(labels(&app).is_empty());
        assert_eq!(app.document.text().to_string(), "/ta");
        let mut app = self::app("");
        typed(&mut app, "/t ");
        assert!(labels(&app).is_empty());
        assert_eq!(app.document.text().to_string(), "/t ");
        typed(&mut app, "\n/t");
        assert!(!labels(&app).is_empty(), "別の行では出す");
    }

    #[test]
    fn picking_replaces_what_was_typed() {
        assert_eq!(pick("", "/h2"), ("## ".to_owned(), String::new()));
        assert_eq!(pick("- ", "/code").0, "- ```\n  \n  ```");
        assert_eq!(
            pick("> ", "/note"),
            ("> > [!NOTE]\n> > ".to_owned(), String::new())
        );
        assert_eq!(
            pick("  ", "/math"),
            ("  $$\n  \n  $$".to_owned(), "\n  $$".to_owned())
        );
        assert_eq!(pick("文\n", "/hr").0, "文\n\n---\n");
        assert_eq!(pick("\n", "/hr").0, "\n---\n");
        let (text, _) = pick("# 題\n\n", "/toc");
        assert!(
            text.contains("- [題](#題)") && !text.contains("/toc"),
            "{text}"
        );
    }
}

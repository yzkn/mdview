//! 可視範囲のインライン解析（§12.7）。
//!
//! **ブロック単位で comrak にかける。** 設計は「可視範囲 64KB をまとめて」と
//! 書いているが、ブロック単位のほうがレイアウトキャッシュ（§3.8）の粒度と
//! 一致し、1 ブロックだけ編集されたときに他を作り直さずに済む。
//!
//! ブロックは空行で区切られているため、単体でも Markdown の断片として成立する。
//!
//! **comrak の型を層の外へ出さない**（§6.2）。ここで自前の構造へ写し替える。

use comrak::nodes::{AstNode, ListDelimType, ListType, NodeValue, TableAlignment};
use comrak::{parse_document, Arena, Options};

use super::BlockKind;

/// インライン要素の見た目。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpanStyle {
    #[default]
    Normal,
    /// 斜体（`*text*`）
    Emphasis,
    /// 太字（`**text**`）
    Strong,
    /// インラインコード（`` `code` ``）
    Code,
    /// リンク。本文だけを出し、URL は出さない
    Link,
    /// キー（`<kbd>`。v2.9.0 R-03）
    Kbd,
    /// 上付き（`<sup>`。v2.9.0 R-03）
    Sup,
    /// 下付き（`<sub>`。v2.9.0 R-03）
    Sub,
    /// 蛍光ペン（`<mark>`。v2.9.0 R-03）
    Mark,
    /// 取り消し線（`<del>`・`<s>`・`~~`。v2.9.0 R-03）
    Strike,
    /// 下線（`<ins>`。v2.9.0 R-03）
    Underline,
    /// GitHub のアラートの見出し（v3 R-08）。太字で、字は種類の色
    AlertTitle(super::alert::AlertKind),
}

/// 段落の中の改行（`<br>`。v2.9.0 R-03）の印。`collect_spans` が置き、行を組むときに分ける
const LINE_BREAK: &str = "\n";

/// 同じ見た目が続く範囲。
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: SpanStyle,
    /// **原文に無い文字か**（画像の目印・区切り線の線。v2.5.0 R-01 の WYSIWYG が原文と突き合わせるときに飛ばす）
    pub synthetic: bool,
}

impl Span {
    fn new(text: impl Into<String>, style: SpanStyle) -> Self {
        Self {
            text: text.into(),
            style,
            synthetic: false,
        }
    }

    fn synthetic(text: impl Into<String>, style: SpanStyle) -> Self {
        Self {
            synthetic: true,
            ..Self::new(text, style)
        }
    }
}

/// 折り返し前の 1 行（段落なら 1 行、リストなら 1 項目）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LogicalLine {
    pub spans: Vec<Span>,
    /// 字下げの段数（リストの入れ子・引用）
    pub indent: u8,
    /// リストの行頭記号（`• ` や `1. `）。無ければ `None`
    pub marker: Option<String>,
}

impl LogicalLine {
    fn is_empty(&self) -> bool {
        self.marker.is_none() && self.spans.iter().all(|span| span.text.trim().is_empty())
    }
}

/// ブロックの中身。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BlockContent {
    pub lines: Vec<LogicalLine>,
    /// **段落全体が画像 1 つ**だったときの参照先。
    ///
    /// レイアウト層はこれを見て、段落ではなく画像の箱を置く（§16.12）。
    /// 文章の途中にある画像はここに入らない。
    pub lone_image: Option<String>,
    /// `<img width="…">` で幅が指定されていれば、その幅（px。v2.1.0）
    pub lone_image_width: Option<f32>,
}

/// `<img>` タグ 1 つから読んだもの（v2.1.0 R-17）。
#[derive(Debug, Clone, PartialEq)]
pub struct ImgTag {
    pub src: String,
    pub width: Option<f32>,
    pub alt: String,
}

/// 文字列が `<img …>` のタグ 1 つだけなら、その中身を読む。
///
/// **読むのは `src`・`width`・`alt` だけ。** `onerror` などは見ない
/// （描くのは画像そのものだけで、属性を HTML として動かすことはない）。
/// タグの前後に別のものがあれば `None`
pub fn img_tag(html: &str) -> Option<ImgTag> {
    let trimmed = html.trim();
    // **`get` で切る。** 先頭が日本語だと、4 バイト目が字の途中になる
    let head = trimmed
        .get(..4)
        .is_some_and(|head| head.eq_ignore_ascii_case("<img"));
    if trimmed.len() < 5 || !head || !trimmed.ends_with('>') {
        return None;
    }
    let body = trimmed[4..trimmed.len() - 1].trim_end_matches('/');
    // 4 文字目の後ろは空白でなければならない（`<imgx>` は別のタグ）
    if !body.starts_with(char::is_whitespace) || body.contains('<') || body.contains('>') {
        return None;
    }

    let mut src = None;
    let mut width = None;
    let mut alt = String::new();
    let mut rest = body.trim_start();
    while !rest.is_empty() {
        let name_end = rest
            .find(|c: char| c == '=' || c.is_whitespace())
            .unwrap_or(rest.len());
        let name = rest[..name_end].to_ascii_lowercase();
        rest = rest[name_end..].trim_start();
        let mut value = String::new();
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let (quoted, remain) = match after.chars().next() {
                Some(quote @ ('"' | '\'')) => {
                    let inner = &after[1..];
                    // 閉じの引用符が無ければタグとして読まない
                    let end = inner.find(quote)?;
                    (&inner[..end], &inner[end + 1..])
                }
                _ => {
                    let end = after.find(char::is_whitespace).unwrap_or(after.len());
                    (&after[..end], &after[end..])
                }
            };
            value = quoted.to_owned();
            rest = remain.trim_start();
        }
        match name.as_str() {
            "src" => src = Some(value),
            "alt" => alt = value,
            // `100%` のような書き方は採らない（画面の幅に合わせる）
            "width" => width = value.trim().trim_end_matches("px").parse::<f32>().ok(),
            _ => {}
        }
    }
    let src = src.filter(|src| !src.trim().is_empty())?;
    Some(ImgTag {
        src,
        width: width.filter(|w| *w > 0.0),
        alt,
    })
}

/// セルの寄せ方（区切り行の `:` で決まる）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// 表の 1 セル。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TableCell {
    pub spans: Vec<Span>,
}

/// 表の 1 行。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TableRow {
    pub cells: Vec<TableCell>,
    /// 見出し行か
    pub header: bool,
}

/// 表の中身。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TableContent {
    pub rows: Vec<TableRow>,
    pub aligns: Vec<CellAlign>,
}

impl TableContent {
    /// 列数。**行によってセル数が違いうる**ので最大を取る。
    pub fn columns(&self) -> usize {
        self.rows
            .iter()
            .map(|row| row.cells.len())
            .max()
            .unwrap_or(0)
    }

    pub fn align(&self, column: usize) -> CellAlign {
        self.aligns.get(column).copied().unwrap_or_default()
    }
}

/// 表の原文を行と列へ分解する。
pub fn parse_table(source: &str) -> TableContent {
    let arena = Arena::new();
    let root = parse_document(&arena, source, &options());

    let mut content = TableContent::default();
    collect_table(root, &mut content);
    content
}

fn collect_table<'a>(node: &'a AstNode<'a>, out: &mut TableContent) {
    for child in node.children() {
        let value = child.data.borrow();
        match &value.value {
            NodeValue::Table(table) => {
                out.aligns = table
                    .alignments
                    .iter()
                    .map(|align| match align {
                        TableAlignment::Center => CellAlign::Center,
                        TableAlignment::Right => CellAlign::Right,
                        _ => CellAlign::Left,
                    })
                    .collect();
                drop(value);
                for row in child.children() {
                    let header = matches!(row.data.borrow().value, NodeValue::TableRow(true));
                    let cells = row
                        .children()
                        .map(|cell| {
                            let mut spans = Vec::new();
                            collect_spans(cell, SpanStyle::Normal, &mut spans);
                            // セルは 1 行。`<br>` は空白に（v2.9.0 R-03）
                            for span in &mut spans {
                                if span.synthetic && span.text == LINE_BREAK {
                                    span.text = " ".to_owned();
                                }
                            }
                            TableCell { spans }
                        })
                        .collect();
                    out.rows.push(TableRow { cells, header });
                }
                return;
            }
            _ => {
                drop(value);
                collect_table(child, out);
            }
        }
    }
}

/// 入れ子の上限（§3.4）。異常な文書でレイアウトが破綻しないようにする。
const MAX_DEPTH: u8 = 8;

/// ブロックの原文をインライン要素へ分解する。
///
/// コードブロックと表は対象外（原文の行をそのまま使う。§3.5）。
pub fn parse_block(source: &str, kind: &BlockKind) -> BlockContent {
    // テキストとして読む塊（v2.2.0）も分解しない
    if matches!(
        kind,
        BlockKind::Code { .. } | BlockKind::Table | BlockKind::Plain
    ) {
        return BlockContent::default();
    }

    let arena = Arena::new();
    let root = parse_alerts(&arena, source);

    let (lone_image, lone_image_width) = match lone_image(root) {
        Some((src, width)) => (Some(src), width),
        None => (None, None),
    };
    let mut content = BlockContent {
        lone_image,
        lone_image_width,
        ..Default::default()
    };
    collect(root, 0, &mut content);
    content.lines.retain(|line| !line.is_empty());
    // 折りたためるアラートの印（v5.2.0 R-11。畳んだときの字は `<details>` と同じくプレビューが替える）
    if matches!(kind, BlockKind::Quote) && super::alert::fold_of(source).is_some() {
        if let Some(title) = content.lines.first_mut() {
            title.marker = Some(DETAILS_MARKER.to_owned());
        }
    }

    // **ここで行を空にしてはいけない。** 箱を置くかどうかを決めるのは
    // レイアウト層である。外部の画像のように箱を置かない場合、
    // 行まで消すと画面に何も出なくなる（実際に踏んだ）。
    // 画像だけの段落で箱を置いたときは、レイアウト層が行を使わない
    content
}

/// 段落全体が画像 1 つだけなら、その参照先を返す。
///
/// **前後の空白以外に何も無いこと**を条件にする。`![a](x) と書いた` のように
/// 文章が続く場合は、行の中に箱を置く必要があり、ここでは扱わない。
///
/// **`<img>` タグ 1 つだけの段落も画像とみなす**（v2.1.0 R-17）。貼り付けた画像を
/// GitHub と同じ `<img>` で入れるため。戻りの 2 つ目はタグの `width`
fn lone_image<'a>(root: &'a AstNode<'a>) -> Option<(String, Option<f32>)> {
    let mut children = root.children();
    let paragraph = children.next()?;
    if children.next().is_some() {
        return None;
    }
    // 行頭の `<img …>` は HTML のブロックとして読まれる
    if let NodeValue::HtmlBlock(html) = &paragraph.data.borrow().value {
        return img_tag(&html.literal).map(|tag| (tag.src, tag.width));
    }
    if !matches!(paragraph.data.borrow().value, NodeValue::Paragraph) {
        return None;
    }

    let mut url = None;
    for child in paragraph.children() {
        match &child.data.borrow().value {
            NodeValue::Image(link) => {
                if url.is_some() {
                    return None;
                }
                url = Some((link.url.clone(), None));
            }
            NodeValue::HtmlInline(html) => {
                let tag = img_tag(html)?;
                if url.is_some() {
                    return None;
                }
                url = Some((tag.src, tag.width));
            }
            // 空白だけなら無視する
            NodeValue::Text(text) if text.trim().is_empty() => {}
            NodeValue::SoftBreak => {}
            _ => return None,
        }
    }
    url
}

/// 解析する。アラートの書き方は comrak が読める形へ直してから渡す（v5.2.0 R-11）
fn parse_alerts<'a>(arena: &'a Arena<'a>, source: &str) -> &'a AstNode<'a> {
    let options = options();
    parse_document(arena, &super::alert::normalize(source, &options), &options)
}

/// comrak の設定。段落でも表でも同じものを使う。
fn options() -> Options<'static> {
    let mut options = Options::default();
    options.extension.strikethrough = true;
    options.extension.table = true;
    options.extension.tasklist = true;
    options.extension.autolink = true;
    // GitHub のアラート（v3 R-08）。切ると普通の引用（1 行目も字のまま）
    options.extension.alerts = super::alert::enabled();
    options
}

/// 木をたどって論理行を集める。
fn collect<'a>(node: &'a AstNode<'a>, depth: u8, out: &mut BlockContent) {
    for child in node.children() {
        match &child.data.borrow().value {
            NodeValue::Paragraph | NodeValue::Heading(_) => {
                let mut spans = Vec::new();
                collect_spans(child, SpanStyle::Normal, &mut spans);
                push_lines(out, spans, depth, None);
            }

            // `<details>` の頭（v2.9.0 R-03）。見出しに印を付けて 1 行に、同じブロックの中身はその下へ
            NodeValue::HtmlBlock(html) if super::html_inline::enabled() => {
                if let Some(head) = super::html_inline::details_head(&html.literal) {
                    collect_details(&head, depth, out);
                }
            }

            NodeValue::List(_) => collect_list(child, depth, out),

            NodeValue::BlockQuote => collect(child, depth.saturating_add(1), out),

            // GitHub のアラート（v3 R-08）。1 行目の `[!NOTE]` の代わりに見出しの行を置き（原文に無い字）、中身は引用と同じ字下げ
            NodeValue::Alert(alert) => {
                let kind = super::alert::AlertKind::from_comrak(alert.alert_type);
                let title = super::alert::title_of(kind, alert.title.as_deref());
                out.lines.push(LogicalLine {
                    spans: vec![Span::synthetic(title, SpanStyle::AlertTitle(kind))],
                    indent: depth.saturating_add(1).min(MAX_DEPTH),
                    marker: None,
                });
                collect(child, depth.saturating_add(1), out);
            }

            NodeValue::ThematicBreak => out.lines.push(LogicalLine {
                spans: vec![Span::synthetic("─".repeat(16), SpanStyle::Normal)],
                indent: depth.min(MAX_DEPTH),
                marker: None,
            }),

            // コードブロックと表はここでは扱わない（§3.5）
            NodeValue::CodeBlock(_) | NodeValue::Table(_) => {}

            _ => collect(child, depth, out),
        }
    }
}

/// `<details>` の見出しの行頭記号（v2.9.0 R-03）。畳んでいるときはプレビューが `DETAILS_FOLDED` に描き替える
pub const DETAILS_MARKER: &str = "▼ ";
/// 畳んだ `<details>` の行頭記号（v2.9.0 R-03）
pub const DETAILS_FOLDED: &str = "▶ ";

/// `<details>` の見出しと、同じブロックにある中身（v2.9.0 R-03）
fn collect_details(head: &super::html_inline::DetailsHead, depth: u8, out: &mut BlockContent) {
    let mut spans = Vec::new();
    if head.summary.is_empty() {
        // 見出しの字が無ければ「詳細」と出す（ブラウザーと同じ。原文に無い字）
        spans.push(Span::synthetic("詳細", SpanStyle::Normal));
    } else {
        let arena = Arena::new();
        let root = parse_document(&arena, &head.summary, &options());
        for paragraph in root.children() {
            collect_spans(paragraph, SpanStyle::Normal, &mut spans);
        }
        // 見出しは 1 行。中の改行は空白に
        for span in &mut spans {
            if span.synthetic && span.text == LINE_BREAK {
                span.text = " ".to_owned();
            }
        }
    }
    push_lines(out, spans, depth, Some(DETAILS_MARKER.to_owned()));
    if !head.rest.is_empty() {
        let arena = Arena::new();
        let root = parse_alerts(&arena, &head.rest);
        collect(root, depth, out);
    }
}

/// 範囲の列を論理行へ。**`<br>` の印で行を分ける**（v2.9.0 R-03）。行頭記号は最初の行だけ
fn push_lines(out: &mut BlockContent, spans: Vec<Span>, depth: u8, marker: Option<String>) {
    let mut line = LogicalLine {
        indent: depth.min(MAX_DEPTH),
        marker,
        ..Default::default()
    };
    for span in spans {
        if span.synthetic && span.text == LINE_BREAK {
            let next = LogicalLine {
                indent: line.indent,
                ..Default::default()
            };
            out.lines.push(std::mem::replace(&mut line, next));
            continue;
        }
        line.spans.push(span);
    }
    out.lines.push(line);
}

/// リストの項目を、行頭記号を付けて取り込む。
fn collect_list<'a>(list_node: &'a AstNode<'a>, depth: u8, out: &mut BlockContent) {
    let NodeValue::List(list) = list_node.data.borrow().value else {
        return;
    };
    let ordered = list.list_type == ListType::Ordered;
    let mut number = list.start.max(1);
    for item in list_node.children() {
        // **チェックリストは箱を出す**（受入条件 §23.1）。
        // `- [ ]` と `- [x]` は行頭記号そのものが違う
        let marker = match item.data.borrow().value {
            NodeValue::TaskItem(task) if task.symbol.is_some() => "☑ ".to_owned(),
            NodeValue::TaskItem(_) => "☐ ".to_owned(),
            _ if ordered => {
                let delimiter = if list.delimiter == ListDelimType::Paren {
                    ')'
                } else {
                    '.'
                };
                let text = format!("{number}{delimiter} ");
                number += 1;
                text
            }
            _ => "• ".to_owned(),
        };
        collect_item(item, depth, Some(marker), out);
    }
}

/// リスト項目を 1 行として取り込む。
fn collect_item<'a>(
    item: &'a AstNode<'a>,
    depth: u8,
    marker: Option<String>,
    out: &mut BlockContent,
) {
    let mut first = true;
    for child in item.children() {
        match &child.data.borrow().value {
            NodeValue::Paragraph => {
                let mut spans = Vec::new();
                collect_spans(child, SpanStyle::Normal, &mut spans);
                push_lines(out, spans, depth, if first { marker.clone() } else { None });
                first = false;
            }
            // 入れ子のリストは 1 段深くする。**渡すのは入れ子のリストだけ**
            // （項目ごと渡すと、項目の段落をもう一度取り込んで 2 回出ていた）
            NodeValue::List(_) => collect_list(child, depth.saturating_add(1), out),
            _ => {}
        }
    }
}

/// インライン要素を平らな範囲の列にする。
fn collect_spans<'a>(node: &'a AstNode<'a>, outer: SpanStyle, out: &mut Vec<Span>) {
    // 段落の中の決まったタグ（v2.9.0 R-03）。**開きと閉じがそろうときだけ**描く（そろわなければ原文のまま）
    let tags = super::html_inline::enabled() && balanced(node);
    let mut stack: Vec<SpanStyle> = Vec::new();
    for child in node.children() {
        let inherited = stack.last().copied().unwrap_or(outer);
        let value = child.data.borrow();
        match &value.value {
            NodeValue::HtmlInline(html)
                if tags && super::html_inline::inline_tag(html).is_some() =>
            {
                let tag = super::html_inline::inline_tag(html).expect("いま確かめた");
                if tag.name == "br" {
                    out.push(Span::synthetic(LINE_BREAK, inherited));
                } else if tag.closing {
                    stack.pop();
                } else {
                    stack.push(super::html_inline::style_of(tag.name).unwrap_or(inherited));
                }
            }
            NodeValue::Text(text) => push(out, text, inherited),
            NodeValue::Code(code) => push(out, &code.literal, SpanStyle::Code),

            // 空白 1 つに畳む。折り返しは幅で決まるので原文の改行は引き継がない
            NodeValue::SoftBreak | NodeValue::LineBreak => push(out, " ", inherited),

            NodeValue::Emph => {
                drop(value);
                collect_spans(child, SpanStyle::Emphasis, out);
                continue;
            }
            NodeValue::Strong => {
                drop(value);
                collect_spans(child, SpanStyle::Strong, out);
                continue;
            }
            // リンクは**本文だけ**を出す。URL は出さない
            NodeValue::Link(link) => {
                let url = link.url.clone();
                drop(value);
                let mut inner = Vec::new();
                collect_spans(child, SpanStyle::Link, &mut inner);
                emit_link(out, &url, inner, inherited);
                continue;
            }
            // **画像は文字ではない。** 文中の画像はここで目印に置き換える。
            //
            // 段落全体が画像 1 つのときはレイアウト層が箱に置き換えるので、
            // ここで作った目印は使われない（`BlockContent::lone_image`）。
            NodeValue::Image(link) => {
                let label = image_label(link.url.as_str(), child);
                // 原文に無い文字（WYSIWYG が飛ばす）。前の範囲とはつながない
                out.push(Span::synthetic(label, inherited));
            }
            NodeValue::Strikethrough => {
                drop(value);
                let style = if super::html_inline::enabled() {
                    SpanStyle::Strike
                } else {
                    inherited
                };
                collect_spans(child, style, out);
                continue;
            }
            // コメントは出さない（ブロックのコメントと同じ。ほかの Markdown の表示とも揃う）
            NodeValue::HtmlInline(html) if html.starts_with("<!--") => {}
            // 生 HTML は表示しない（§3.3）。原文をそのまま出す
            NodeValue::HtmlInline(html) => push(out, html, SpanStyle::Code),

            _ => {
                drop(value);
                collect_spans(child, inherited, out);
                continue;
            }
        }
    }
}

/// 子の中の決まったタグの開きと閉じがそろっているか（v2.9.0 R-03）
pub fn balanced<'a>(node: &'a AstNode<'a>) -> bool {
    let mut stack: Vec<&str> = Vec::new();
    for child in node.children() {
        if let NodeValue::HtmlInline(html) = &child.data.borrow().value {
            let Some(tag) = super::html_inline::inline_tag(html) else {
                continue;
            };
            if tag.name == "br" {
                continue;
            }
            if tag.closing {
                if stack.pop() != Some(tag.name) {
                    return false;
                }
            } else {
                stack.push(tag.name);
            }
        }
    }
    stack.is_empty()
}

/// リンクを出す。**裸の URL は非 ASCII 文字で打ち切る。**
///
/// comrak の autolink は URL の終端を ASCII の区切りで判定するため、
/// `URL（https://example.com/a）が…` のように後ろが日本語だと、
/// **全角文字を URL の一部とみなして行末まで飲み込む**（実際に踏んだ）。
///
/// URL は RFC 3986 で ASCII のみと決まっている。最初の非 ASCII 文字で切り、
/// 残りは地の文として出す。`[本文](url)` の形はこの対象外である
/// （本文と URL が一致しないため見分けられる）。
fn emit_link(out: &mut Vec<Span>, url: &str, inner: Vec<Span>, inherited: SpanStyle) {
    let text: String = inner.iter().map(|span| span.text.as_str()).collect();

    // 本文と URL が同じ = 裸の URL（autolink）
    if text == url {
        if let Some(cut) = text.find(|ch: char| !ch.is_ascii()) {
            push(out, &text[..cut], SpanStyle::Link);
            push(out, &text[cut..], inherited);
            return;
        }
    }

    for span in inner {
        push(out, &span.text, span.style);
    }
}

/// 画像の目印。**何の画像かが分かる文言にする。**
///
/// `［画像］` だけでは、読み手は何が入るはずだったのか分からない。
/// 取得しない外部画像は、**取得しないことを明示する**（§16.12）。
fn image_label<'a>(url: &str, node: &'a AstNode<'a>) -> String {
    let mut alt = String::new();
    for child in node.children() {
        if let NodeValue::Text(text) = &child.data.borrow().value {
            alt.push_str(text);
        }
    }
    let alt = alt.trim();

    if crate::embed::is_remote(url) {
        return format!("［外部の画像は取得しません: {url}］");
    }
    if alt.is_empty() {
        "［画像］".to_owned()
    } else {
        format!("［画像: {alt}］")
    }
}

/// 同じ見た目が続くなら 1 つにまとめる。描画の回数を減らす。
fn push(out: &mut Vec<Span>, text: &str, style: SpanStyle) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.style == style && !last.synthetic {
            last.text.push_str(text);
            return;
        }
    }
    out.push(Span::new(text, style));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(source: &str) -> BlockContent {
        parse_block(source, &BlockKind::Paragraph)
    }

    /// 決まった HTML（v2.9.0 R-03）。タグは字の見た目になり、原文には出ない
    #[test]
    fn known_html_tags_become_styles() {
        let content =
            parse("押す <kbd>Ctrl</kbd> と x<sup>2</sup> と H<sub>2</sub>O と <mark>印</mark>");
        let styles: Vec<(&str, SpanStyle)> = content.lines[0]
            .spans
            .iter()
            .map(|span| (span.text.as_str(), span.style))
            .collect();
        assert_eq!(
            styles,
            vec![
                ("押す ", SpanStyle::Normal),
                ("Ctrl", SpanStyle::Kbd),
                (" と x", SpanStyle::Normal),
                ("2", SpanStyle::Sup),
                (" と H", SpanStyle::Normal),
                ("2", SpanStyle::Sub),
                ("O と ", SpanStyle::Normal),
                ("印", SpanStyle::Mark),
            ]
        );
        let content = parse("<del>古い</del><ins>新しい</ins> ~~線~~ <abbr title=\"x\">CSS</abbr>");
        assert_eq!(flat(&content), "古い新しい 線 CSS");
        assert_eq!(content.lines[0].spans[0].style, SpanStyle::Strike);
        assert_eq!(content.lines[0].spans[1].style, SpanStyle::Underline);
        // `<br>` は行を分ける
        assert_eq!(flat(&parse("1 行目<br>2 行目<br/>3")), "1 行目\n2 行目\n3");
        // そろわないタグ・知らないタグは原文のまま
        assert_eq!(flat(&parse("<kbd>閉じない")), "<kbd>閉じない");
        assert_eq!(flat(&parse("<span>x</span>")), "<span>x</span>");
    }

    /// `<details>` の頭は、印の付いた見出しの行（v2.9.0 R-03）
    #[test]
    fn details_heads_become_marked_lines() {
        let content = parse("<details>\n<summary>見出し <kbd>A</kbd></summary>");
        assert_eq!(flat(&content), "▼ 見出し A");
        assert_eq!(content.lines[0].spans[1].style, SpanStyle::Kbd);
        let content = parse("<details open>\n<summary>a</summary>\n中身\n</details>");
        assert_eq!(flat(&content), "▼ a\n中身");
        assert_eq!(
            flat(&parse("<details>")),
            "▼ 詳細",
            "見出しが無ければ「詳細」"
        );
        assert!(parse("</details>").lines.is_empty(), "終わりは描かない");
    }

    fn flat(content: &BlockContent) -> String {
        content
            .lines
            .iter()
            .map(|line| {
                let marker = line.marker.clone().unwrap_or_default();
                let body: String = line.spans.iter().map(|s| s.text.as_str()).collect();
                format!("{marker}{body}")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn plain_paragraph() {
        let content = parse("これは段落です。\n");
        assert_eq!(flat(&content), "これは段落です。");
        assert_eq!(content.lines[0].spans[0].style, SpanStyle::Normal);
    }

    /// **記法そのものは表示されない。** これがプレビューの要点である。
    #[test]
    fn emphasis_markers_are_removed() {
        let content = parse("これは **太字** と *斜体* です。\n");
        assert_eq!(flat(&content), "これは 太字 と 斜体 です。");

        let styles: Vec<_> = content.lines[0].spans.iter().map(|s| s.style).collect();
        assert!(styles.contains(&SpanStyle::Strong));
        assert!(styles.contains(&SpanStyle::Emphasis));
    }

    #[test]
    fn inline_code_keeps_content_only() {
        let content = parse("設定は `config.toml` にある。\n");
        assert_eq!(flat(&content), "設定は config.toml にある。");
        let code = content.lines[0]
            .spans
            .iter()
            .find(|s| s.style == SpanStyle::Code)
            .expect("コードの範囲がある");
        assert_eq!(code.text, "config.toml");
    }

    /// リンクは**本文だけ**を出す。URL は出さない。
    #[test]
    fn link_shows_text_not_url() {
        let content = parse("詳しくは [設計書](design/foo.md) を参照。\n");
        assert_eq!(flat(&content), "詳しくは 設計書 を参照。");
        assert!(content.lines[0]
            .spans
            .iter()
            .any(|s| s.style == SpanStyle::Link));
    }

    /// **裸の URL は非 ASCII 文字で打ち切る。**
    ///
    /// comrak の autolink は全角文字を URL の一部とみなし、
    /// 日本語文書では行末まで飲み込む（実際に踏んだ）。
    #[test]
    fn bare_url_stops_at_japanese_text() {
        let content = parse(
            "URL（https://example.com/a/b）が幅を超える。
",
        );
        let spans = &content.lines[0].spans;

        let link = spans
            .iter()
            .find(|span| span.style == SpanStyle::Link)
            .expect("リンクがある");
        assert_eq!(link.text, "https://example.com/a/b");

        // 後ろの日本語は地の文に戻る
        let tail: String = spans
            .iter()
            .filter(|span| span.style != SpanStyle::Link)
            .map(|span| span.text.as_str())
            .collect();
        assert!(tail.contains("が幅を超える。"), "{tail}");
        // 表示される文字は原文どおり
        assert_eq!(
            flat(&content),
            "URL（https://example.com/a/b）が幅を超える。"
        );
    }

    /// ASCII だけで終わる裸の URL は、そのままリンクのまま。
    #[test]
    fn ascii_only_bare_url_is_kept() {
        let content = parse(
            "see https://example.com/a/b for details
",
        );
        let link = content.lines[0]
            .spans
            .iter()
            .find(|span| span.style == SpanStyle::Link)
            .expect("リンクがある");
        assert_eq!(link.text, "https://example.com/a/b");
    }

    /// `[本文](url)` は打ち切りの対象外（本文と URL が一致しないため）。
    #[test]
    fn explicit_link_with_japanese_label_is_untouched() {
        let content = parse(
            "詳しくは [設計書の第 1 章](design/a.md) を見よ。
",
        );
        let link = content.lines[0]
            .spans
            .iter()
            .find(|span| span.style == SpanStyle::Link)
            .expect("リンクがある");
        assert_eq!(link.text, "設計書の第 1 章");
    }

    #[test]
    fn heading_text_without_hashes() {
        let content = parse_block("## 小見出し\n", &BlockKind::Heading(2));
        assert_eq!(flat(&content), "小見出し");
    }

    #[test]
    fn bullet_list_gets_markers() {
        let content = parse_block("- 項目 A\n- 項目 B\n", &BlockKind::List);
        assert_eq!(flat(&content), "• 項目 A\n• 項目 B");
    }

    /// **チェックリストは箱で出す**（受入条件 §23.1）。
    #[test]
    fn task_list_shows_checkboxes() {
        let content = parse_block(
            "- [ ] まだ\n- [x] 済んだ\n- [X] 大文字も済み\n",
            &BlockKind::List,
        );
        assert_eq!(flat(&content), "☐ まだ\n☑ 済んだ\n☑ 大文字も済み");
    }

    /// 記法の `[ ]` が本文に残らない。
    #[test]
    fn task_list_markup_is_removed() {
        let content = parse_block("- [x] 済んだ\n", &BlockKind::List);
        let body: String = content.lines[0]
            .spans
            .iter()
            .map(|span| span.text.as_str())
            .collect();
        assert_eq!(body.trim(), "済んだ");
    }

    /// ふつうのリストは箱にしない。
    #[test]
    fn plain_list_keeps_its_bullet() {
        let content = parse_block("- ふつうの項目\n", &BlockKind::List);
        assert_eq!(flat(&content), "• ふつうの項目");
    }

    /// **入れ子のリストで、親の項目の文字を 2 回出さない**
    #[test]
    fn nested_list_does_not_repeat_the_parent() {
        let content = parse_block("- 親 **大事**\n  - 子\n- 次\n", &BlockKind::List);
        let lines: Vec<(u8, Option<&str>, String)> = content
            .lines
            .iter()
            .map(|line| {
                (
                    line.indent,
                    line.marker.as_deref(),
                    line.spans.iter().map(|s| s.text.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            lines,
            vec![
                (0, Some("• "), "親 大事".to_owned()),
                (1, Some("• "), "子".to_owned()),
                (0, Some("• "), "次".to_owned()),
            ]
        );
    }

    #[test]
    fn ordered_list_numbers_increase() {
        let content = parse_block("1. 一つ目\n2. 二つ目\n3. 三つ目\n", &BlockKind::List);
        assert_eq!(flat(&content), "1. 一つ目\n2. 二つ目\n3. 三つ目");
    }

    #[test]
    fn quote_is_indented() {
        let content = parse_block("> 引用です\n", &BlockKind::Quote);
        assert_eq!(flat(&content), "引用です");
        assert_eq!(content.lines[0].indent, 1);
    }

    /// GitHub のアラート（v3 R-08）: 1 行目の `[!NOTE]` は見出しの行（原文に無い字・太字）になり、中身は引用と同じ字下げ
    #[test]
    fn alerts_get_a_title_line() {
        let content = parse_block("> [!WARNING]\n> 消すと戻せない\n", &BlockKind::Quote);
        assert_eq!(content.lines.len(), 2);
        let title = &content.lines[0];
        assert_eq!(title.spans.len(), 1);
        assert_eq!(title.spans[0].text, "Warning");
        assert!(title.spans[0].synthetic);
        assert_eq!(
            title.spans[0].style,
            SpanStyle::AlertTitle(crate::parse::alert::AlertKind::Warning)
        );
        assert_eq!(title.indent, 1);
        assert_eq!(content.lines[1].spans[0].text, "消すと戻せない");
        assert_eq!(content.lines[1].indent, 1);
        // 見出しを書けばそれを使う
        let titled = parse_block("> [!TIP] 近道\n> 本文\n", &BlockKind::Quote);
        assert_eq!(titled.lines[0].spans[0].text, "近道");
    }

    /// 原文の改行は空白 1 つに畳む。折り返しは幅で決まる。
    #[test]
    fn soft_breaks_become_spaces() {
        let content = parse("一行目の続きが\n二行目にある。\n");
        assert_eq!(content.lines.len(), 1);
        assert_eq!(flat(&content), "一行目の続きが 二行目にある。");
    }

    const TABLE: &str = "| 名前 | 値 | 備考 |
|:---|---:|:---:|
| あ | 1 | **太字** |
| い | 22 | |
";

    /// 行の中のコメントは出さない。ほかの生 HTML は原文のまま
    #[test]
    fn inline_comments_are_hidden() {
        let shown = |source: &str| -> String {
            parse(source).lines[0]
                .spans
                .iter()
                .map(|span| span.text.as_str())
                .collect()
        };
        assert_eq!(shown("図 1<!-- @fig:a --> を参照"), "図 1 を参照");
        assert_eq!(shown("`<!-- a -->` と <b-x>"), "<!-- a --> と <b-x>");
    }

    #[test]
    fn table_rows_and_columns() {
        let table = parse_table(TABLE);
        assert_eq!(table.rows.len(), 3, "見出し 1 + 本体 2");
        assert_eq!(table.columns(), 3);
        assert!(table.rows[0].header);
        assert!(!table.rows[1].header);
    }

    #[test]
    fn table_alignment_comes_from_delimiter_row() {
        let table = parse_table(TABLE);
        assert_eq!(table.align(0), CellAlign::Left);
        assert_eq!(table.align(1), CellAlign::Right);
        assert_eq!(table.align(2), CellAlign::Center);
    }

    /// セルの中でもインライン要素は効く。
    #[test]
    fn table_cells_keep_inline_styles() {
        let table = parse_table(TABLE);
        let cell = &table.rows[1].cells[2];
        assert_eq!(cell.spans[0].text, "太字");
        assert_eq!(cell.spans[0].style, SpanStyle::Strong);
    }

    #[test]
    fn empty_cell_is_kept() {
        let table = parse_table(TABLE);
        // 列を落とすと以降の列がずれるため、空でもセルは残す
        assert_eq!(table.rows[2].cells.len(), 3);
        assert!(table.rows[2].cells[2].spans.is_empty());
    }

    #[test]
    fn non_table_source_yields_nothing() {
        assert!(parse_table(
            "ただの段落です。
"
        )
        .rows
        .is_empty());
    }

    /// コードブロックと表は `parse_block` では扱わない（別の入口を使う）。
    #[test]
    fn code_and_table_are_left_alone() {
        let code = parse_block(
            "```rust\nfn main() {}\n```\n",
            &BlockKind::Code { language: None },
        );
        assert!(code.lines.is_empty());
        let table = parse_block("| a | b |\n|---|---|\n", &BlockKind::Table);
        assert!(table.lines.is_empty());
    }

    /// **`<img>` タグ 1 つだけの段落**も画像として扱う（v2.1.0 R-17）。
    #[test]
    fn a_lone_img_tag_is_an_image() {
        let content =
            parse("<img width=\"320\" height=\"200\" alt=\"image\" src=\"images/a.png\">\n");
        assert_eq!(content.lone_image.as_deref(), Some("images/a.png"));
        assert_eq!(content.lone_image_width, Some(320.0));
        // 文の中の `<img>` は画像の箱にしない
        let inline = parse("前 <img src=\"a.png\"> 後\n");
        assert_eq!(inline.lone_image, None);
    }

    #[test]
    fn img_tags_are_read_safely() {
        let tag = img_tag("<img src='a b.png' alt=\"図\" onerror=\"alert(1)\" />").expect("読める");
        assert_eq!(tag.src, "a b.png");
        assert_eq!(tag.alt, "図");
        assert_eq!(tag.width, None);
        assert!(img_tag("<imgx src=\"a\">").is_none());
        assert!(
            img_tag("あいうえお>").is_none(),
            "日本語で始まっても落ちない"
        );
        assert!(img_tag("<img alt=\"src が無い\">").is_none());
        assert!(img_tag("<img src=\"a\"><img src=\"b\">").is_none());
        assert_eq!(
            img_tag("<img width=100% src=a>").and_then(|t| t.width),
            None
        );
    }

    /// **画像 1 つだけの段落**は、参照先が取れる。
    #[test]
    fn lone_image_is_detected() {
        let content = parse("![図](img/a.png)\n");
        assert_eq!(content.lone_image.as_deref(), Some("img/a.png"));
        // **行は残す。** 箱を置くかはレイアウト層が決める
        assert!(!content.lines.is_empty());
    }

    /// **外部の画像は、取得しないことを画面に出す。**
    ///
    /// 黙って空白にすると、利用者は画像が壊れているのか設定なのか分からない。
    #[test]
    fn remote_image_says_it_is_not_fetched() {
        let content = parse("![外部](https://example.com/a.png)\n");
        let text = flat(&content);
        assert!(text.contains("取得しません"), "{text}");
        assert!(text.contains("https://example.com/a.png"), "{text}");
    }

    /// 文中の画像は、**何の画像か**が分かる目印にする。
    #[test]
    fn inline_image_keeps_its_alt_text() {
        let content = parse("これは ![小さな図](a.png) の例。\n");
        let text = flat(&content);
        assert!(text.contains("［画像: 小さな図］"), "{text}");
    }

    #[test]
    fn image_without_alt_is_still_marked() {
        let content = parse("これは ![](a.png) の例。\n");
        assert!(flat(&content).contains("［画像］"));
    }

    #[test]
    fn lone_image_ignores_surrounding_space() {
        let content = parse("  ![図](a.png)  \n");
        assert_eq!(content.lone_image.as_deref(), Some("a.png"));
    }

    /// 文章が続く場合は段落として扱う（行の中に箱を置く話になるため）。
    #[test]
    fn image_with_text_is_not_lone() {
        let content = parse("![図](a.png) と書いた。\n");
        assert!(content.lone_image.is_none());
        assert!(flat(&content).contains("と書いた"));
    }

    #[test]
    fn two_images_are_not_lone() {
        let content = parse("![a](a.png)![b](b.png)\n");
        assert!(content.lone_image.is_none());
    }

    #[test]
    fn plain_paragraph_has_no_image() {
        assert!(parse("ふつうの段落\n").lone_image.is_none());
    }

    #[test]
    fn empty_source_is_safe() {
        assert!(parse("").lines.is_empty());
        assert!(parse("\n\n").lines.is_empty());
    }

    /// 同じ見た目が続く範囲はまとめる（描画回数を減らすため）。
    #[test]
    fn adjacent_spans_are_merged() {
        let content = parse("ふつうの文字が続く。\n");
        assert_eq!(content.lines[0].spans.len(), 1);
    }
}

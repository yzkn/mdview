//! HTML を Markdown に直す（v3.5.0 R-07。ブラウザや Word から写したものを貼るとき）。
//!
//! **依存を足さずに自前で読む。** 正しい HTML の構文木までは要らず、見出し・段落・強調・コード・
//! リンク・画像・リスト・引用・表・区切り線が取れれば足りる。閉じ忘れは、同じ名前の要素を開いたとき
//! （`p`・`li`・`td` など）と親が閉じたときに閉じたことにする。
//!
//! **構造の無い HTML なら `None` を返す**（呼ぶ側は文字のまま貼る）。エディタから写すと色付きの
//! `span` だけの HTML が載り、それを直すと字下げが消えるため

/// 中身ごと捨てる要素
const SKIP: [&str; 9] = [
    "script", "style", "head", "title", "noscript", "template", "svg", "iframe", "object",
];
/// 閉じの無い要素
const VOID: [&str; 14] = [
    "br", "img", "hr", "meta", "link", "input", "col", "area", "base", "wbr", "source", "param",
    "track", "embed",
];
/// 構造のある要素（1 つも無ければ直さない）
const STRUCTURE: [&str; 25] = [
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "strong",
    "b",
    "em",
    "i",
    "code",
    "pre",
    "a",
    "img",
    "ul",
    "ol",
    "li",
    "blockquote",
    "table",
    "hr",
    "del",
    "s",
    "strike",
    "dl",
    "kbd",
];

#[derive(Debug)]
enum Node {
    Element {
        name: String,
        attrs: Vec<(String, String)>,
        children: Vec<Node>,
    },
    Text(String),
}

impl Node {
    fn attr(&self, key: &str) -> Option<&str> {
        match self {
            Node::Element { attrs, .. } => attrs
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str()),
            Node::Text(_) => None,
        }
    }
}

/// HTML を Markdown に直す。**構造が無ければ `None`**
pub fn to_markdown(html: &str) -> Option<String> {
    let html = fragment_of(html);
    let nodes = parse(html);
    if !has_structure(&nodes) {
        return None;
    }
    let mut out = String::new();
    blocks(&nodes, &mut out);
    let out = tidy(&out);
    (!out.is_empty()).then_some(out)
}

/// Windows のクリップボードの HTML（CF_HTML）なら、写した部分だけを取り出す
fn fragment_of(html: &str) -> &str {
    let html = match (
        html.find("<!--StartFragment-->"),
        html.find("<!--EndFragment-->"),
    ) {
        (Some(start), Some(end)) if start < end => &html[start + "<!--StartFragment-->".len()..end],
        _ => html,
    };
    // 頭の「Version:0.9」などの見出しを飛ばす
    if html.starts_with("Version:") {
        return html.find('<').map_or(html, |at| &html[at..]);
    }
    html
}

fn has_structure(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Element { name, children, .. } => {
            STRUCTURE.contains(&name.as_str()) || has_structure(children)
        }
        Node::Text(_) => false,
    })
}

// --- 読む ---

fn parse(html: &str) -> Vec<Node> {
    // 開いている要素の並び（名前・属性・子）。頭は根
    let mut stack: Stack = vec![(String::new(), Vec::new(), Vec::new())];
    let mut rest = html;
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else {
            push_text(&mut stack, rest);
            break;
        };
        if at > 0 {
            push_text(&mut stack, &rest[..at]);
        }
        rest = &rest[at..];
        // 注釈・宣言
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.find("-->").map_or("", |end| &after[end + 3..]);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            rest = rest.find('>').map_or("", |end| &rest[end + 1..]);
            continue;
        }
        let Some(end) = tag_end(rest) else {
            push_text(&mut stack, rest);
            break;
        };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            close(&mut stack, &name.trim().to_ascii_lowercase());
            continue;
        }
        let (name, attrs, self_closing) = read_tag(tag);
        if name.is_empty() || !name.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
            push_text(&mut stack, &format!("<{tag}>"));
            continue;
        }
        if SKIP.contains(&name.as_str()) {
            // 閉じまで中身ごと捨てる
            let closing = format!("</{name}");
            let lower = rest.to_ascii_lowercase();
            rest = match lower.find(&closing) {
                Some(at) => rest[at..].find('>').map_or("", |end| &rest[at + end + 1..]),
                None => "",
            };
            continue;
        }
        auto_close(&mut stack, &name);
        if VOID.contains(&name.as_str()) || self_closing {
            if let Some(top) = stack.last_mut() {
                top.2.push(Node::Element {
                    name,
                    attrs,
                    children: Vec::new(),
                });
            }
            continue;
        }
        stack.push((name, attrs, Vec::new()));
    }
    while stack.len() > 1 {
        pop(&mut stack);
    }
    stack
        .pop()
        .map(|(_, _, children)| children)
        .unwrap_or_default()
}

/// タグの `>` の位置（引用符の中の `>` は飛ばす）
fn tag_end(text: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (at, ch) in text.char_indices().skip(1) {
        match quote {
            Some(open) if ch == open => quote = None,
            Some(_) => {}
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch == '>' => return Some(at),
            None if ch == '<' => return None,
            None => {}
        }
    }
    None
}

/// タグの中身から、名前・属性・`/>` で閉じたか
fn read_tag(tag: &str) -> (String, Vec<(String, String)>, bool) {
    let self_closing = tag.trim_end().ends_with('/');
    let tag = tag.trim_end().trim_end_matches('/');
    let name_end = tag.find(|ch: char| ch.is_whitespace()).unwrap_or(tag.len());
    let name = tag[..name_end].to_ascii_lowercase();
    let mut attrs = Vec::new();
    let mut rest = &tag[name_end..];
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let key_end = rest
            .find(|ch: char| ch == '=' || ch.is_whitespace())
            .unwrap_or(rest.len());
        let key = rest[..key_end].to_ascii_lowercase();
        rest = rest[key_end..].trim_start();
        let value = if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            match after.chars().next() {
                Some(quote @ ('"' | '\'')) => {
                    let body = &after[1..];
                    let end = body.find(quote).unwrap_or(body.len());
                    rest = body.get(end + 1..).unwrap_or("");
                    body[..end].to_owned()
                }
                _ => {
                    let end = after
                        .find(|ch: char| ch.is_whitespace())
                        .unwrap_or(after.len());
                    rest = &after[end..];
                    after[..end].to_owned()
                }
            }
        } else {
            String::new()
        };
        if key.is_empty() {
            break;
        }
        attrs.push((key, decode(&value)));
    }
    (name, attrs, self_closing)
}

type Stack = Vec<(String, Vec<(String, String)>, Vec<Node>)>;

fn push_text(stack: &mut Stack, text: &str) {
    if let Some(top) = stack.last_mut() {
        top.2.push(Node::Text(decode(text)));
    }
}

fn pop(stack: &mut Stack) {
    if stack.len() < 2 {
        return;
    }
    if let Some((name, attrs, children)) = stack.pop() {
        if let Some(top) = stack.last_mut() {
            top.2.push(Node::Element {
                name,
                attrs,
                children,
            });
        }
    }
}

/// 閉じタグ。**開いていない要素の閉じは捨てる**
fn close(stack: &mut Stack, name: &str) {
    if let Some(at) = stack.iter().rposition(|(open, _, _)| open == name) {
        if at == 0 {
            return;
        }
        while stack.len() > at {
            pop(stack);
        }
    }
}

/// 閉じ忘れを閉じる（`p` の中で `p` を開いた・`li` の中で `li` を開いたなど）
fn auto_close(stack: &mut Stack, name: &str) {
    let closes: &[&str] = match name {
        "p" | "ul" | "ol" | "table" | "pre" | "blockquote" | "hr" | "h1" | "h2" | "h3" | "h4"
        | "h5" | "h6" => &["p"],
        "li" => &["li"],
        "dt" | "dd" => &["dt", "dd"],
        "tr" => &["tr", "td", "th"],
        "td" | "th" => &["td", "th"],
        _ => &[],
    };
    if closes.is_empty() {
        return;
    }
    // 入れ子のリスト・表の中の要素は閉じない（いちばん近い枠までを見る）
    let fence: &[&str] = match name {
        "li" => &["ul", "ol"],
        "tr" | "td" | "th" => &["table"],
        _ => &[],
    };
    for at in (1..stack.len()).rev() {
        let open = stack[at].0.as_str();
        if fence.contains(&open) {
            return;
        }
        if closes.contains(&open) {
            while stack.len() > at {
                pop(stack);
            }
            return;
        }
    }
}

/// 文字参照を戻す
fn decode(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest[1..]
            .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '#'))
            .map(|end| end + 1);
        let Some(end) = end.filter(|end| rest[*end..].starts_with(';')) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let decoded = if let Some(number) = name.strip_prefix('#') {
            let value = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => number.parse().ok(),
            };
            value.and_then(char::from_u32)
        } else {
            entity(name)
        };
        match decoded {
            Some(ch) => {
                out.push(ch);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "laquo" => '«',
        "raquo" => '»',
        "middot" => '·',
        "bull" => '•',
        "times" => '×',
        "divide" => '÷',
        "yen" => '¥',
        "euro" => '€',
        "deg" => '°',
        "rarr" => '→',
        "larr" => '←',
        _ => return None,
    })
}

// --- 書く ---

/// ブロックの並びを書く。ブロックの前後は空行（最後に `tidy` で詰める）
fn blocks(nodes: &[Node], out: &mut String) {
    let mut inline = String::new();
    for node in nodes {
        if is_block(node) {
            flush_inline(&mut inline, out);
            block(node, out);
        } else {
            inline_node(node, &mut inline);
        }
    }
    flush_inline(&mut inline, out);
}

fn flush_inline(inline: &mut String, out: &mut String) {
    let text = collapse_lines(inline);
    if !text.is_empty() {
        out.push_str("\n\n");
        out.push_str(&text);
        out.push_str("\n\n");
    }
    inline.clear();
}

/// 行ごとに前後の空白を落とす（`<br>` で作った改行は残す）
fn collapse_lines(text: &str) -> String {
    text.split('\n')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n")
        .trim_matches('\n')
        .to_owned()
}

fn is_block(node: &Node) -> bool {
    match node {
        Node::Element { name, .. } => matches!(
            name.as_str(),
            "p" | "div"
                | "section"
                | "article"
                | "main"
                | "header"
                | "footer"
                | "nav"
                | "aside"
                | "figure"
                | "figcaption"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "ul"
                | "ol"
                | "li"
                | "blockquote"
                | "pre"
                | "table"
                | "hr"
                | "dl"
                | "dt"
                | "dd"
                | "body"
                | "html"
                | "address"
                | "details"
                | "summary"
        ),
        Node::Text(_) => false,
    }
}

fn block(node: &Node, out: &mut String) {
    let Node::Element { name, children, .. } = node else {
        return;
    };
    match name.as_str() {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            let level = usize::from(name.as_bytes()[1] - b'0');
            let text = collapse_lines(&inline_of(children)).replace('\n', " ");
            if !text.is_empty() {
                out.push_str(&format!("\n\n{} {text}\n\n", "#".repeat(level)));
            }
        }
        "hr" => out.push_str("\n\n---\n\n"),
        "pre" => {
            let code = plain_of(children);
            let code = code.strip_suffix('\n').unwrap_or(&code);
            let language = code_language(children);
            let fence = if code.contains("```") { "~~~" } else { "```" };
            out.push_str(&format!("\n\n{fence}{language}\n{code}\n{fence}\n\n"));
        }
        "blockquote" => {
            let mut inner = String::new();
            blocks(children, &mut inner);
            let inner = tidy(&inner);
            let quoted: Vec<String> = inner
                .lines()
                .map(|line| {
                    if line.is_empty() {
                        ">".to_owned()
                    } else {
                        format!("> {line}")
                    }
                })
                .collect();
            out.push_str(&format!("\n\n{}\n\n", quoted.join("\n")));
        }
        "ul" | "ol" => {
            out.push_str("\n\n");
            out.push_str(&list(node));
            out.push_str("\n\n");
        }
        "table" => {
            out.push_str("\n\n");
            out.push_str(&table(node));
            out.push_str("\n\n");
        }
        "dt" => {
            let text = collapse_lines(&inline_of(children));
            if !text.is_empty() {
                out.push_str(&format!("\n\n**{text}**\n"));
            }
        }
        "dd" => {
            let text = collapse_lines(&inline_of(children));
            if !text.is_empty() {
                out.push_str(&format!("\n{text}\n\n"));
            }
        }
        // 段落・div・li（リストの外）など。中身をそのまま並べる
        _ => blocks(children, out),
    }
}

/// `<pre><code class="language-rust">` の言語
fn code_language(children: &[Node]) -> String {
    children
        .iter()
        .find_map(|child| match child {
            Node::Element { name, .. } if name == "code" => child.attr("class"),
            _ => None,
        })
        .and_then(|class| {
            class.split_whitespace().find_map(|word| {
                word.strip_prefix("language-")
                    .or_else(|| word.strip_prefix("lang-"))
            })
        })
        .unwrap_or("")
        .to_owned()
}

fn list(node: &Node) -> String {
    let Node::Element { name, children, .. } = node else {
        return String::new();
    };
    let ordered = name == "ol";
    let mut number: usize = node
        .attr("start")
        .and_then(|start| start.parse().ok())
        .unwrap_or(1);
    let mut lines: Vec<String> = Vec::new();
    for child in children {
        let Node::Element {
            name: child_name,
            children: item,
            ..
        } = child
        else {
            continue;
        };
        if child_name == "ul" || child_name == "ol" {
            // li の外に置いたリスト（よくある崩れ）。前の項目の下へ
            for line in list(child).lines() {
                lines.push(format!("  {line}"));
            }
            continue;
        }
        if child_name != "li" {
            continue;
        }
        let marker = if ordered {
            format!("{number}. ")
        } else {
            "- ".to_owned()
        };
        number += 1;
        let mut inner = String::new();
        blocks(item, &mut inner);
        let inner = tidy(&inner);
        let pad = " ".repeat(marker.len());
        let mut first = true;
        for line in inner.lines() {
            if first {
                lines.push(format!("{marker}{line}"));
                first = false;
            } else if line.is_empty() {
                lines.push(String::new());
            } else {
                lines.push(format!("{pad}{line}"));
            }
        }
        if first {
            lines.push(marker.trim_end().to_owned());
        }
    }
    // 項目の間の空行（中の段落の区切り）は詰める
    lines.retain(|line| !line.is_empty());
    lines.join("\n")
}

fn table(node: &Node) -> String {
    let mut rows: Vec<(Vec<String>, bool)> = Vec::new();
    collect_rows(node, &mut rows);
    if rows.is_empty() {
        return String::new();
    }
    let width = rows.iter().map(|(cells, _)| cells.len()).max().unwrap_or(0);
    if width == 0 {
        return String::new();
    }
    let mut out = Vec::new();
    let line = |cells: &[String]| {
        let mut padded: Vec<String> = cells.to_vec();
        padded.resize(width, String::new());
        format!("| {} |", padded.join(" | "))
    };
    out.push(line(&rows[0].0));
    out.push(format!("|{}", " --- |".repeat(width)));
    for (cells, _) in &rows[1..] {
        out.push(line(cells));
    }
    out.join("\n")
}

fn collect_rows(node: &Node, rows: &mut Vec<(Vec<String>, bool)>) {
    let Node::Element { name, children, .. } = node else {
        return;
    };
    if name == "tr" {
        let mut cells = Vec::new();
        let mut header = false;
        for cell in children {
            if let Node::Element {
                name: cell_name,
                children: inner,
                ..
            } = cell
            {
                if cell_name == "td" || cell_name == "th" {
                    header |= cell_name == "th";
                    let text = collapse_lines(&inline_of(inner))
                        .replace('\n', "<br>")
                        .replace('|', "\\|");
                    cells.push(text);
                }
            }
        }
        rows.push((cells, header));
        return;
    }
    for child in children {
        collect_rows(child, rows);
    }
}

/// 子を行の中の書き方で
fn inline_of(nodes: &[Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        inline_node(node, &mut out);
    }
    out
}

fn inline_node(node: &Node, out: &mut String) {
    match node {
        Node::Text(text) => push_collapsed(out, &escape(text)),
        Node::Element { name, children, .. } => match name.as_str() {
            "br" => out.push('\n'),
            "strong" | "b" => wrap(out, "**", &inline_of(children)),
            "em" | "i" | "cite" => wrap(out, "*", &inline_of(children)),
            "del" | "s" | "strike" => wrap(out, "~~", &inline_of(children)),
            "code" | "kbd" | "samp" | "tt" => {
                let code = plain_of(children).replace('\n', " ");
                if !code.is_empty() {
                    let tick = if code.contains('`') { "`` " } else { "`" };
                    let close = if code.contains('`') { " ``" } else { "`" };
                    out.push_str(&format!("{tick}{code}{close}"));
                }
            }
            "a" => {
                let text = collapse_lines(&inline_of(children)).replace('\n', " ");
                match node.attr("href").filter(|href| !href.is_empty()) {
                    Some(href) if !href.starts_with("javascript:") => {
                        let label = if text.is_empty() { href } else { &text };
                        out.push_str(&format!("[{label}]({})", url(href)));
                    }
                    _ => out.push_str(&text),
                }
            }
            "img" => {
                if let Some(src) = node.attr("src").filter(|src| !src.is_empty()) {
                    let alt = node.attr("alt").unwrap_or("").replace(['[', ']'], "");
                    out.push_str(&format!("![{alt}]({})", url(src)));
                }
            }
            // 行の中に紛れたブロック（リンクの中の div など）は中身だけ
            _ => {
                let inner = inline_of(children);
                out.push_str(&inner);
            }
        },
    }
}

/// 強調の印で囲む。**中身の前後の空白は印の外へ出す**（`** 字**` は強調にならない）
fn wrap(out: &mut String, mark: &str, inner: &str) {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        out.push_str(inner);
        return;
    }
    if inner.starts_with(char::is_whitespace) {
        push_collapsed(out, " ");
    }
    out.push_str(&format!("{mark}{trimmed}{mark}"));
    if inner.ends_with(char::is_whitespace) {
        out.push(' ');
    }
}

/// 空白の続きを 1 つにして足す（HTML の空白の扱い）
fn push_collapsed(out: &mut String, text: &str) {
    for ch in text.chars() {
        if ch.is_whitespace() && ch != '\u{a0}' {
            if !out.ends_with(' ') && !out.ends_with('\n') && !out.is_empty() {
                out.push(' ');
            }
        } else if ch == '\u{a0}' {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
}

/// 子の文字だけ（コードの中。空白はそのまま）
fn plain_of(nodes: &[Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        match node {
            Node::Text(text) => out.push_str(&text.replace('\u{a0}', " ")),
            Node::Element { name, .. } if name == "br" => out.push('\n'),
            Node::Element { children, .. } => out.push_str(&plain_of(children)),
        }
    }
    out
}

/// Markdown の印になる字を逃がす
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '\\' | '*' | '_' | '`' | '[' | ']') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// リンク先。空白や括弧があれば `<>` で囲む
fn url(href: &str) -> String {
    if href.contains([' ', '(', ')']) {
        format!("<{href}>")
    } else {
        href.to_owned()
    }
}

/// 空行を 1 つに詰め、前後の空行を落とす
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = 0usize;
    for line in text.split('\n') {
        let line = line.trim_end();
        if line.is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        out.push_str(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_paragraphs_and_inline_marks() {
        let html =
            "<h2>題</h2><p>これは <b>太字</b> と <em>斜体</em> と <code>a_b</code>。<br>次の行</p>";
        assert_eq!(
            to_markdown(html).unwrap(),
            "## 題\n\nこれは **太字** と *斜体* と `a_b`。\n次の行"
        );
    }

    #[test]
    fn links_images_and_escapes() {
        let html = "<p><a href=\"https://example.com/a b\">リンク</a> <img src=\"x.png\" alt=\"図\"> 1*2</p>";
        assert_eq!(
            to_markdown(html).unwrap(),
            "[リンク](<https://example.com/a b>) ![図](x.png) 1\\*2"
        );
    }

    #[test]
    fn nested_lists_and_unclosed_items() {
        let html = "<ul><li>一<ul><li>入れ子</li></ul><li>二</ul><ol start=3><li>三<li>四</ol>";
        assert_eq!(
            to_markdown(html).unwrap(),
            "- 一\n  - 入れ子\n- 二\n\n3. 三\n4. 四"
        );
    }

    #[test]
    fn tables_quotes_code_and_rules() {
        let html = "<table><tr><th>名</th><th>値</th></tr><tr><td>a|b</td><td>1</td></tr></table>\
                    <blockquote><p>引用</p><p>二段落</p></blockquote>\
                    <pre><code class=\"language-rust\">fn main() {\n    x();\n}\n</code></pre><hr>";
        assert_eq!(
            to_markdown(html).unwrap(),
            "| 名 | 値 |\n| --- | --- |\n| a\\|b | 1 |\n\n> 引用\n>\n> 二段落\n\n```rust\nfn main() {\n    x();\n}\n```\n\n---"
        );
    }

    #[test]
    fn scripts_and_styles_are_dropped_and_entities_decoded() {
        let html = "<style>p{}</style><script>alert(1)</script><p>&lt;tag&gt; &amp; &#x41;&#66;&nbsp;<b>x</b></p>";
        assert_eq!(to_markdown(html).unwrap(), "<tag> & AB **x**");
    }

    #[test]
    fn plain_span_html_is_left_to_the_text() {
        // エディタから写した色付きの HTML（構造が無い）は直さない
        let html = "<div><span style=\"color:red\">fn</span>&nbsp;main()</div><div>&nbsp;&nbsp;&nbsp;&nbsp;x</div>";
        assert_eq!(to_markdown(html), None);
    }

    #[test]
    fn the_windows_fragment_is_taken() {
        let html = "Version:0.9\r\nStartHTML:00000097\r\n<html><body><!--StartFragment--><b>太</b><!--EndFragment--></body></html>";
        assert_eq!(to_markdown(html).unwrap(), "**太**");
    }
}

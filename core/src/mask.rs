//! 機密値のマスク（v5.1.0 R-06）。`password: 値` のような値を、表示と出力で隠す。
//!
//! **原文は変えない。** 組む前に、ブロックの原文の値を [`MASK`] に置き換えた文字列を作り、それを組む
//! （置き換えた文字列には元の値が無いので、本文・属性・しおり・PDF の文字情報のどこにも残らない）。
//! 原文との位置の対応は [`Masked`] が持つ。
//!
//! 値の範囲は**広めに取る**（引用符が無ければ行の終わりまで）。隠し足りないより、隠し過ぎるほうが害が小さい。

use std::ops::Range;

use crate::parse::html_inline::skip_tag;
use crate::parse::BlockKind;

/// 値の代わりに出す文字。**長さを値に合わせない**（長さから推測させない）
pub const MASK: &str = "●●●●●●●●";

/// 既定の項目名
pub const DEFAULT_NAMES: &str =
    "password, passwd, pwd, secret, token, api_key, access_key, パスワード, 暗証番号";

/// これ以上の長さの英字の名前は、前に字が続いていても項目名とみなす（`DBPASSWORD`）。
/// 短い名前（`pwd`・`token`）は語の境が要る
const LONG_NAME: usize = 6;

/// 項目名から値を探すもの
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Masker {
    /// 小文字にし、`_`・`-`・空白を除いた項目名
    names: Vec<Vec<char>>,
}

/// 値を置き換えた文字列と、原文との対応
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Masked {
    pub text: String,
    /// 置き換えた所（原文の範囲・置き換えた後の範囲）。前から順
    spots: Vec<(Range<usize>, Range<usize>)>,
}

impl Masked {
    /// 置き換えた後の位置 → 原文の位置。伏せ字の途中は値の頭
    pub fn original(&self, at: usize) -> usize {
        let index = self.spots.partition_point(|(_, shown)| shown.end <= at);
        if let Some((raw, shown)) = self.spots.get(index) {
            if at > shown.start {
                return raw.start;
            }
        }
        match index.checked_sub(1).map(|last| &self.spots[last]) {
            Some((raw, shown)) => raw.end + (at - shown.end),
            None => at,
        }
    }

    /// 置き換えた後の位置が、伏せ字の最後の字の途中か頭か（WYSIWYG でキャレットを止める字）
    pub fn last_of_mask(&self, at: usize) -> Option<bool> {
        let (_, shown) = self.spots.iter().find(|(_, shown)| shown.contains(&at))?;
        Some(at + "●".len() >= shown.end)
    }

    /// 値の範囲（原文）
    pub fn values(&self) -> impl Iterator<Item = &Range<usize>> {
        self.spots.iter().map(|(raw, _)| raw)
    }

    /// 置き換えた後の位置にある値の範囲（原文）
    pub fn value_at(&self, at: usize) -> Option<Range<usize>> {
        self.spots
            .iter()
            .find(|(_, shown)| shown.contains(&at))
            .map(|(raw, _)| raw.clone())
    }
}

impl Default for Masker {
    fn default() -> Self {
        Self::new(DEFAULT_NAMES)
    }
}

fn is_joint(c: char) -> bool {
    c == '_' || c == '-' || c == ' ' || c == '\u{3000}'
}

fn is_markup(c: char) -> bool {
    matches!(c, '*' | '_' | '~' | '`')
}

fn is_quote(c: char) -> bool {
    matches!(c, '"' | '\'' | '「' | '」' | '“' | '”')
}

impl Masker {
    /// 項目名を `,`・`、`・改行で区切って読む
    pub fn new(names: &str) -> Self {
        let mut out: Vec<Vec<char>> = Vec::new();
        for name in names.split([',', '、', '\n']) {
            let name: Vec<char> = name
                .chars()
                .filter(|c| !is_joint(*c) && !c.is_control())
                .flat_map(char::to_lowercase)
                .collect();
            if !name.is_empty() && !out.contains(&name) {
                out.push(name);
            }
        }
        Self { names: out }
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// レイアウトキャッシュの鍵に使う印（項目名が同じなら同じ。0 にはならない）
    pub fn stamp(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        self.names.hash(&mut hasher);
        hasher.finish() | 1
    }

    /// 文字列の終わりが項目名か（`DB_PASSWORD`・`"password"`・`**初期パスワード（仮）**`）
    pub fn is_name(&self, text: &str) -> bool {
        let mut text = text.trim_end();
        loop {
            if self.matches(text) {
                return true;
            }
            let cut = text
                .trim_end_matches(|c: char| {
                    is_markup(c) || is_quote(c) || c == ']' || c == '\\' || c.is_whitespace()
                })
                .trim_end_matches(|c: char| c.is_ascii_digit());
            // 名前の後ろの補足（`パスワード（初期値）`）
            let cut = if cut.ends_with([')', '）']) {
                cut.rfind(['(', '（'])
                    .map_or(cut, |open| cut[..open].trim_end())
            } else {
                cut
            };
            if cut.len() == text.len() {
                return false;
            }
            text = cut;
        }
    }

    fn matches(&self, text: &str) -> bool {
        // 名前より十分に長い後ろの部分だけを見る（長い行で遅くしない）
        let mut chars: Vec<char> = text.chars().rev().take(256).collect();
        chars.reverse();
        self.names.iter().any(|name| ends_with_name(&chars, name))
    }

    /// 値の範囲（ブロックの原文の中）。前から順で、重ならない
    pub fn ranges(&self, kind: &BlockKind, source: &str) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        if self.names.is_empty() {
            return out;
        }
        match kind {
            BlockKind::Code { .. } | BlockKind::Plain => self.code(source, &mut out),
            BlockKind::Rule | BlockKind::PageBreak => {}
            _ => match crate::layout::html_table_of(source) {
                Some(table) => self.html_table(&table, source, &mut out),
                None => self.prose(source, &mut out),
            },
        }
        out.sort_by_key(|range| range.start);
        // 重なりをまとめる（表の行と列の両方に当たるなど）
        let mut merged: Vec<Range<usize>> = Vec::with_capacity(out.len());
        for range in out {
            match merged.last_mut() {
                Some(last) if range.start < last.end => last.end = last.end.max(range.end),
                _ => merged.push(range),
            }
        }
        merged
    }

    /// 値を置き換える。値が無ければ `None`
    pub fn mask(&self, kind: &BlockKind, source: &str) -> Option<Masked> {
        let ranges = self.ranges(kind, source);
        if ranges.is_empty() {
            return None;
        }
        let mut text = String::with_capacity(source.len());
        let mut spots = Vec::with_capacity(ranges.len());
        let mut at = 0usize;
        for raw in ranges {
            text.push_str(&source[at..raw.start]);
            let from = text.len();
            text.push_str(MASK);
            at = raw.end;
            spots.push((raw, from..text.len()));
        }
        text.push_str(&source[at..]);
        Some(Masked { text, spots })
    }

    /// コードとテキスト。1 行ずつ見て、YAML の `password: |` は続く字下げの行も隠す
    fn code(&self, source: &str, out: &mut Vec<Range<usize>>) {
        let mut block: Option<usize> = None;
        for (start, line) in lines(source) {
            let indent = line.len() - line.trim_start().len();
            if let Some(base) = block {
                if line.trim().is_empty() {
                    continue;
                }
                if indent > base {
                    out.push(start + indent..start + line.trim_end().len());
                    continue;
                }
                block = None;
            }
            let before = out.len();
            self.line(line, start, false, out);
            if let Some(last) = out.get(before..).and_then(<[_]>::last) {
                let value = &source[last.clone()];
                let head = value.trim_end_matches(|c: char| "+-0123456789".contains(c));
                if head == "|" || head == ">" {
                    // `|` そのものは値ではない
                    out.pop();
                    block = Some(indent);
                }
            }
        }
    }

    /// 本文・見出し・リスト・引用・表（引用やリストの中の表も）
    fn prose(&self, source: &str, out: &mut Vec<Range<usize>>) {
        let all: Vec<(usize, &str)> = lines(source).collect();
        let mut number = 0usize;
        let mut fence: Option<(char, usize)> = None;
        while number < all.len() {
            let (start, line) = all[number];
            // リストや引用の中のコードブロックは、コードとして見る
            let body = strip_prefix(line);
            let mark = body.chars().next().filter(|c| matches!(c, '`' | '~'));
            let count = mark.map_or(0, |mark| body.chars().take_while(|c| *c == mark).count());
            if count >= 3 {
                match fence {
                    Some((open, length)) if mark == Some(open) && count >= length => fence = None,
                    Some(_) => {}
                    None => fence = mark.map(|mark| (mark, count)),
                }
                number += 1;
                continue;
            }
            if fence.is_some() {
                self.line(line, start, false, out);
                number += 1;
                continue;
            }
            let is_table = line.contains('|')
                && all
                    .get(number + 1)
                    .is_some_and(|(_, next)| is_delimiter(strip_prefix(next)));
            if is_table {
                number = self.table(&all, number, out);
                continue;
            }
            self.line(line, start, true, out);
            number += 1;
        }
    }

    /// パイプの表。見出しの行の番号を受け、表の次の行の番号を返す
    fn table(&self, all: &[(usize, &str)], head: usize, out: &mut Vec<Range<usize>>) -> usize {
        let cells_of = |number: usize| -> Vec<Range<usize>> {
            let (start, line) = all[number];
            let body = strip_prefix(line);
            let base = start + (line.len() - body.len());
            crate::edit::table::rows(body)
                .into_iter()
                .next()
                .map(|row| {
                    row.cells
                        .iter()
                        .map(|cell| {
                            let inner = crate::edit::table::content(body, cell);
                            base + inner.start..base + inner.end
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let text_of = |number: usize, range: &Range<usize>| {
            let (start, line) = all[number];
            &line[range.start - start..range.end - start]
        };
        let header = cells_of(head);
        let columns: Vec<bool> = header
            .iter()
            .map(|cell| self.is_name(text_of(head, cell)))
            .collect();
        for cell in &header {
            self.line(text_of(head, cell), cell.start, true, out);
        }
        let mut number = head + 2;
        while number < all.len() && all[number].1.contains('|') {
            let cells = cells_of(number);
            let row = cells
                .first()
                .is_some_and(|cell| self.is_name(text_of(number, cell)));
            for (column, cell) in cells.iter().enumerate() {
                let text = text_of(number, cell);
                let hidden = columns.get(column) == Some(&true) || (row && column > 0);
                if !hidden {
                    self.line(text, cell.start, true, out);
                } else if !text.is_empty() && !is_placeholder(text) {
                    out.push(cell.clone());
                }
            }
            number += 1;
        }
        number
    }

    /// HTML の表（v2.8.0 で描くもの）。見出しのセルと左端のセルで見る
    fn html_table(
        &self,
        table: &crate::parse::html_table::HtmlTable,
        source: &str,
        out: &mut Vec<Range<usize>>,
    ) {
        let mut columns = vec![false; table.columns];
        for row in &table.rows {
            let left = row
                .cells
                .first()
                .filter(|cell| cell.column == 0)
                .is_some_and(|cell| self.is_name(&cell.chars.iter().collect::<String>()));
            for cell in &row.cells {
                let text: String = cell.chars.iter().collect();
                if row.header {
                    if self.is_name(&text) {
                        for column in cell.column..cell.column + cell.colspan {
                            if let Some(flag) = columns.get_mut(column) {
                                *flag = true;
                            }
                        }
                    }
                    continue;
                }
                let hidden = columns.get(cell.column) == Some(&true) || (left && cell.column > 0);
                let content = &source[cell.content.clone()];
                if hidden && !text.trim().is_empty() {
                    let lead = content.len() - content.trim_start().len();
                    let from = cell.content.start + lead;
                    out.push(from..from + content.trim().len());
                } else if !hidden {
                    for (start, line) in lines(content) {
                        self.line(line, cell.content.start + start, true, out);
                    }
                }
            }
        }
    }

    /// 1 行の中の `項目名: 値` と `項目名 = 値`。`prose` ならタグの前で値を切る
    fn line(&self, line: &str, base: usize, prose: bool, out: &mut Vec<Range<usize>>) {
        let mut at = 0usize;
        while let Some(found) = line[at..].find([':', '=', '：', '＝']) {
            let separator = at + found;
            // `:=`・`=>`・`==` は 1 つの区切り
            let mut after = separator;
            for c in line[separator..].chars() {
                if matches!(c, ':' | '=' | '：' | '＝' | '>') {
                    after += c.len_utf8();
                } else {
                    break;
                }
            }
            at = after;
            // `Token::new` は区切りではない
            if line[separator..after].starts_with("::") || !self.is_name(&line[..separator]) {
                continue;
            }
            if let Some(value) = value_of(line, separator, after, prose) {
                at = value.end.max(after);
                if !is_placeholder(&line[value.clone()]) {
                    out.push(base + value.start..base + value.end);
                }
            }
        }
    }
}

/// 値が `{{名前}}` だけなら隠さない（R-05 の変数。まだ値が入っていない）
fn is_placeholder(value: &str) -> bool {
    let vars = crate::code_vars::find(value);
    matches!(vars.as_slice(), [var]
        if var.kind == crate::code_vars::VarKind::Free && var.range == (0..value.len()))
}

/// 文字の並びの終わりが項目名か。`_`・`-`・空白は飛ばして比べる
fn ends_with_name(text: &[char], name: &[char]) -> bool {
    let mut at = text.len();
    for wanted in name.iter().rev() {
        loop {
            let Some(before) = at.checked_sub(1) else {
                return false;
            };
            at = before;
            if !is_joint(text[at]) {
                break;
            }
        }
        if !text[at].to_lowercase().eq(std::iter::once(*wanted)) {
            return false;
        }
    }
    let ascii = name.iter().all(char::is_ascii);
    if !ascii || name.len() >= LONG_NAME {
        return true;
    }
    match at.checked_sub(1).map(|before| text[before]) {
        // `userToken` の `T` は語の頭
        Some(before) if before.is_ascii_alphabetic() => {
            before.is_ascii_lowercase() && text[at].is_ascii_uppercase()
        }
        _ => true,
    }
}

/// 値の範囲（行の中）。`separator` は区切りの頭、`after` は区切りの後ろ
fn value_of(line: &str, separator: usize, after: usize, prose: bool) -> Option<Range<usize>> {
    let before = &line[..separator];
    let mut start = after;
    // `**password:** 値` の閉じの記号
    let closing: usize = line[start..]
        .chars()
        .take_while(|c| is_markup(*c))
        .map(char::len_utf8)
        .sum();
    if closing > 0 {
        let run = &line[start..start + closing];
        if before.matches(run).count() % 2 == 1 {
            start += closing;
        }
    }
    let rest = &line[start..];
    start += rest.len() - rest.trim_start().len();
    let mut end = start + line[start..].trim_end().len();
    if start >= end {
        return None;
    }
    let value = &line[start..end];

    // 引用符とコードの中だけを隠す
    let first = value.chars().next()?;
    let close = match first {
        '"' | '\'' => Some(first),
        '「' => Some('」'),
        '“' => Some('”'),
        _ => None,
    };
    if let Some(close) = close {
        let from = start + first.len_utf8();
        let mut escaped = false;
        for (at, c) in line[from..end].char_indices() {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == close {
                return (at > 0).then(|| from..from + at);
            }
        }
    }
    if first == '`' {
        let ticks = value.len() - value.trim_start_matches('`').len();
        let from = start + ticks;
        if let Some(at) = line[from..end].find(&value[..ticks]) {
            return (at > 0).then(|| from..from + at);
        }
    }

    // 変数の既定値（`{{password=値}}`）は、変数の閉じまで
    if before.rfind("{{") > before.rfind("}}") {
        if let Some(at) = value.find("}}") {
            end = start + at;
        }
    }
    // URL の中（`?token=値&…`）
    let word = before
        .rfind(|c: char| c.is_whitespace())
        .map_or(before, |at| &before[at..]);
    if word.contains("://") || word.contains("](") {
        if let Some(at) =
            value.find(|c: char| c.is_whitespace() || matches!(c, '&' | ')' | '>' | '"' | '\''))
        {
            end = start + at;
        }
    }
    // 外側の引用符・コード・リンクの本文の中なら、その閉じまで
    for quote in ['"', '`'] {
        if before.matches(quote).count() % 2 == 1 {
            if let Some(at) = line[start..end].find(quote) {
                end = start + at;
            }
        }
    }
    if prose {
        if before.rfind('[') > before.rfind(']') {
            if let Some(at) = line[start..end]
                .find("](")
                .or_else(|| line[start..end].find("]["))
            {
                end = start + at;
            }
        }
        // タグの前まで（`<br>`・`</summary>`）
        if let Some(at) = line[start..end]
            .match_indices('<')
            .map(|(at, _)| start + at)
            .find(|at| skip_tag(line, *at).is_some())
        {
            end = at;
        }
        // コメントの閉じ（残さないと、後ろの本文までコメントになる）
        if let Some(cut) = line[start..end].strip_suffix("-->") {
            end = start + cut.len();
        }
    }
    // 強調の閉じ（`**password: 値**`）
    if let Some(mark) = line[start..end]
        .chars()
        .next_back()
        .filter(|c| matches!(c, '*' | '_' | '~'))
    {
        let kept = line[start..end].trim_end_matches(mark).len();
        let run = &line[start + kept..end];
        if before.matches(run).count() % 2 == 1 {
            end = start + kept;
        }
    }
    end = start + line[start..end].trim_end().len();
    (start < end).then_some(start..end)
}

/// 行（頭の位置と、改行を除いた字）
fn lines(source: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0usize;
    source.split_inclusive('\n').map(move |raw| {
        let start = at;
        at += raw.len();
        (start, raw.trim_end_matches(['\n', '\r']))
    })
}

/// 引用とリストの印を外す（表とコードの囲みを見つけるため）
fn strip_prefix(line: &str) -> &str {
    let mut rest = line.trim_start();
    loop {
        let next = if let Some(after) = rest.strip_prefix('>') {
            after
        } else if let Some(after) = ["- ", "* ", "+ "]
            .iter()
            .find_map(|mark| rest.strip_prefix(mark))
        {
            after
        } else {
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            match rest[digits..]
                .strip_prefix(". ")
                .or_else(|| rest[digits..].strip_prefix(") "))
            {
                Some(after) if digits > 0 => after,
                _ => return rest,
            }
        };
        rest = next.trim_start();
    }
}

/// 表の区切りの行（`|---|:-:|`）か
fn is_delimiter(line: &str) -> bool {
    line.contains('-')
        && line.contains(['|', ':'])
        && line
            .chars()
            .all(|c| matches!(c, '-' | '|' | ':' | ' ' | '\t'))
}

/// 文書全体の値を置き換えた文字列（出力に使う）。**図・数式の原文は変えない**
pub fn mask_document(document: &crate::document::Document, masker: &Masker) -> String {
    let mut out = String::with_capacity(document.text().len_bytes());
    let mut at = 0usize;
    for block in document.blocks() {
        out.push_str(
            &document
                .text()
                .byte_slice(at..block.bytes.start)
                .to_string(),
        );
        let source = document.text().byte_slice(block.bytes.clone()).to_string();
        match masker.mask_block(block, &source) {
            Some(masked) => out.push_str(&masked.text),
            None => out.push_str(&source),
        }
        at = block.bytes.end;
    }
    out.push_str(
        &document
            .text()
            .byte_slice(at..document.text().len_bytes())
            .to_string(),
    );
    out
}

impl Masker {
    /// ブロック 1 つの値を置き換える。**図・数式は対象外**（字を替えると描けなくなる）
    pub fn mask_block(&self, block: &crate::parse::Block, source: &str) -> Option<Masked> {
        if matches!(block.kind, BlockKind::Code { .. })
            && crate::layout::is_embed_block(block, source)
        {
            return None;
        }
        self.mask(&block.kind, source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;

    fn prose(text: &str) -> String {
        shown(&BlockKind::Paragraph, text)
    }

    fn code(text: &str) -> String {
        shown(&BlockKind::Code { language: None }, text)
    }

    fn shown(kind: &BlockKind, text: &str) -> String {
        Masker::default()
            .mask(kind, text)
            .map_or_else(|| text.to_owned(), |masked| masked.text)
            .replace(MASK, "#")
    }

    #[test]
    fn values_after_a_name_are_hidden() {
        for (text, wanted) in [
            ("password: abc", "password: #"),
            ("Password = abc def", "Password = #"),
            ("パスワード：ひみつ", "パスワード：#"),
            ("初期パスワード（仮）: abc", "初期パスワード（仮）: #"),
            ("- API-Key: abc", "- API-Key: #"),
            ("**password:** abc", "**password:** #"),
            ("**password**: abc", "**password**: #"),
            ("**password: abc**", "**password: #**"),
            ("`password: abc` を使う", "`password: #` を使う"),
            ("password: `abc` を使う", "password: `#` を使う"),
            ("password: abc<br>user: x", "password: #<br>user: x"),
            ("<!-- token: abc -->", "<!-- token: # -->"),
            (
                "[x](https://h/?token=abc&a=1) と",
                "[x](https://h/?token=#&a=1) と",
            ),
            ("[password: abc](https://h/)", "[password: #](https://h/)"),
        ] {
            assert_eq!(prose(text), wanted, "{text}");
        }
    }

    #[test]
    fn code_lines_are_hidden_too() {
        for (text, wanted) in [
            (
                "{\"password\": \"a\\\"b\", \"user\": \"x\"}",
                "{\"password\": \"#\", \"user\": \"x\"}",
            ),
            ("export DB_PASSWORD=abc", "export DB_PASSWORD=#"),
            ("MYPASSWORD=abc", "MYPASSWORD=#"),
            ("AWS_SECRET_ACCESS_KEY=abc", "AWS_SECRET_ACCESS_KEY=#"),
            ("userToken = 'abc'", "userToken = '#'"),
            ("echo \"password: abc\" > x", "echo \"password: #\" > x"),
            (
                "password: |\n  a\n  b\nuser: x",
                "password: |\n  #\n  #\nuser: x",
            ),
            ("x {{password=abc}} y", "x {{password=#}} y"),
            ("a=1\npwd=b\nc=2", "a=1\npwd=#\nc=2"),
        ] {
            assert_eq!(code(text), wanted, "{text}");
        }
    }

    /// 項目名でないもの・値の無いもの・変数だけの値は隠さない
    #[test]
    fn other_text_stays() {
        for text in [
            "tokens: 5",
            "token_count: 5",
            "password:",
            "password を入力する",
            "Token::new(x)",
            "password: {{pw}}",
            "broken: x",
            "https://example.com/",
        ] {
            assert_eq!(prose(text), text);
        }
    }

    #[test]
    fn tables_hide_the_row_and_the_column() {
        let kind = BlockKind::Table;
        assert_eq!(
            shown(
                &kind,
                "| 項目 | 値 |\n|---|---|\n| user | bob |\n| パスワード | a\\|b |\n"
            ),
            "| 項目 | 値 |\n|---|---|\n| user | bob |\n| パスワード | # |\n"
        );
        assert_eq!(
            shown(
                &kind,
                "| user | password | 備考 |\n|---|---|---|\n| bob | abc | token: x |\n| amy |  | y |\n"
            ),
            "| user | password | 備考 |\n|---|---|---|\n| bob | # | token: # |\n| amy |  | y |\n"
        );
        assert_eq!(
            shown(
                &BlockKind::Quote,
                "> | k | v |\n> |---|---|\n> | pwd | abc |\n"
            ),
            "> | k | v |\n> |---|---|\n> | pwd | # |\n"
        );
    }

    #[test]
    fn html_tables_are_hidden() {
        let text = "<table>\n<tr><th>項目</th><th>値</th></tr>\n<tr><td>password</td><td>abc</td></tr>\n<tr><td>user</td><td>bob</td></tr>\n</table>\n";
        let out = prose(text);
        assert!(!out.contains("abc"), "{out}");
        assert!(out.contains("bob"), "{out}");
    }

    /// 位置の対応。伏せ字の中は値の頭、後ろは後ろへ
    #[test]
    fn positions_go_back_to_the_source() {
        let text = "password: `ab` c";
        let masked = Masker::default().mask(&BlockKind::Paragraph, text).unwrap();
        let from = "password: `".len();
        assert_eq!(masked.original(3), 3);
        assert_eq!(masked.original(from), from);
        assert_eq!(masked.original(from + 6), from);
        assert_eq!(masked.original(from + MASK.len()), from + 2);
        assert_eq!(masked.original(masked.text.len()), text.len());
        assert_eq!(masked.value_at(from + 3), Some(from..from + 2));
    }

    #[test]
    fn names_can_be_changed() {
        let masker = Masker::new("合言葉, PIN");
        assert_eq!(masker.ranges(&BlockKind::Paragraph, "合言葉: 山").len(), 1);
        assert_eq!(masker.ranges(&BlockKind::Paragraph, "pin: 1234").len(), 1);
        assert_eq!(masker.ranges(&BlockKind::Paragraph, "spin: 1234").len(), 0);
        assert_eq!(masker.ranges(&BlockKind::Paragraph, "password: x").len(), 0);
        assert!(Masker::new(" , ").is_empty());
    }

    /// 文書全体。ブロックの数と行の数は変わらない。図の原文は残す
    #[test]
    fn the_whole_document_keeps_its_shape() {
        let text = "# token: abc\n\npassword: abc\n\n```sh\nPWD=abc\n```\n\n```mermaid\nclassDiagram\nA : password = abc\n```\n\n| k | v |\n|---|---|\n| secret | abc |\n";
        let document = Document::from_text(text.to_owned());
        let out = mask_document(&document, &Masker::default());
        assert_eq!(out.matches("abc").count(), 1, "図だけ: {out}");
        assert_eq!(out.lines().count(), text.lines().count());
        assert_eq!(
            Document::from_text(out).blocks().len(),
            document.blocks().len()
        );
    }

    /// 長い行でも時間がかからない
    #[test]
    fn long_lines_are_quick() {
        let text = "a: b = ".repeat(20_000);
        let started = std::time::Instant::now();
        let _ = Masker::default().ranges(&BlockKind::Paragraph, &text);
        assert!(
            started.elapsed().as_millis() < 2_000,
            "{:?}",
            started.elapsed()
        );
    }
}

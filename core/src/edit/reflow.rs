//! 段落を詰め直す（v3.5.0 R-13）。行をつなぎ、決めた桁で折り返し直す。
//!
//! - 幅は表示の桁（全角 2）。英語は空白で、日本語は字の間で切る。**行頭に `、。）」` などを置かず、
//!   行末に `（「` などを残さない**（禁則）
//! - リストの印・引用の `>`・字下げは 1 行目の形を保ち、続きの行は印の幅だけ字下げする（引用は `>` を続ける）
//! - 見出し・表・区切り線・コードブロックの中は触らない。リストの項目ごと・強制改行（行末の空白 2 つか `\`）で区切る

use crate::layout::measure::is_wide;

/// 行頭に置かない字
const NO_START: &str = "、。，．,.)）]］}｝〕〉》」』】〙〗〟’”ヽヾーァィゥェォッャュョヮヵヶぁぃぅぇぉっゃゅょゎゕゖㇰㇱㇲㇳㇴㇵㇶㇷㇸㇹㇺㇻㇼㇽㇾㇿ々〻‐゠–〜～?!？！‼⁇⁈⁉・:;：；…‥";
/// 行末に置かない字
const NO_END: &str = "([（［｛〔〈《「『【〘〖〝‘“";

fn width(ch: char) -> usize {
    if is_wide(ch) {
        2
    } else {
        1
    }
}

/// `text`（行の並び。最後の改行はあってもなくてもよい）を詰め直す
pub fn reflow(text: &str, column: usize) -> String {
    let column = column.max(10);
    let trailing = text.ends_with('\n');
    let body = text.strip_suffix('\n').unwrap_or(text);
    let mut out: Vec<String> = Vec::new();
    let mut unit: Vec<&str> = Vec::new();
    let mut in_fence = false;
    let flush = |unit: &mut Vec<&str>, out: &mut Vec<String>| {
        if !unit.is_empty() {
            out.extend(reflow_unit(unit, column));
            unit.clear();
        }
    };
    for line in body.split('\n') {
        let trimmed = line.trim_start_matches([' ', '\t']);
        let unquoted = strip_quotes(line).trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            flush(&mut unit, &mut out);
            in_fence = !in_fence;
            out.push(line.to_owned());
            continue;
        }
        if in_fence || is_untouched(unquoted) {
            flush(&mut unit, &mut out);
            out.push(line.to_owned());
            continue;
        }
        // リストの項目は 1 つずつ
        if list_marker(unquoted).is_some() {
            flush(&mut unit, &mut out);
        }
        unit.push(line);
        // 強制改行の後ろで区切る
        if line.ends_with("  ") || line.ends_with('\\') {
            flush(&mut unit, &mut out);
        }
    }
    flush(&mut unit, &mut out);
    let mut joined = out.join("\n");
    if trailing {
        joined.push('\n');
    }
    joined
}

/// 触らない行（空行・見出し・表・区切り線・HTML）
fn is_untouched(line: &str) -> bool {
    let line = line.trim();
    line.is_empty()
        || line.starts_with('#')
        || line.starts_with('|')
        || line.starts_with('<')
        || (line.len() >= 3
            && (line.chars().all(|ch| ch == '-' || ch == ' ')
                || line.chars().all(|ch| ch == '*' || ch == ' ')
                || line.chars().all(|ch| ch == '_' || ch == ' '))
            && line.chars().filter(|ch| *ch != ' ').count() >= 3)
}

/// 引用の `>` を外す
fn strip_quotes(line: &str) -> &str {
    let mut rest = line.trim_start_matches([' ', '\t']);
    while let Some(after) = rest.strip_prefix('>') {
        rest = after.strip_prefix(' ').unwrap_or(after);
        rest = rest.trim_start_matches([' ', '\t']);
    }
    rest
}

/// リストの印（`- `・`1. `・`- [ ] ` など）の長さ（バイト）
fn list_marker(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut at = if matches!(bytes.first(), Some(b'-' | b'*' | b'+')) {
        1
    } else {
        let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
        if digits == 0 || digits > 9 || !matches!(bytes.get(digits), Some(b'.' | b')')) {
            return None;
        }
        digits + 1
    };
    if bytes.get(at) != Some(&b' ') {
        return None;
    }
    at += 1;
    // 作業リストの印
    for task in ["[ ] ", "[x] ", "[X] "] {
        if line[at..].starts_with(task) {
            at += task.len();
        }
    }
    Some(at)
}

/// 1 行目の頭（字下げ・引用・リストの印）と、続きの行の頭
fn prefixes(first: &str) -> (String, String, usize) {
    let indent_len = first.len() - first.trim_start_matches([' ', '\t']).len();
    let mut at = indent_len;
    // 引用の `>`（入れ子も）
    loop {
        let rest = &first[at..];
        if let Some(after) = rest.strip_prefix('>') {
            at += 1;
            if after.starts_with(' ') {
                at += 1;
            }
        } else {
            break;
        }
    }
    let quote_end = at;
    let spaces = first[at..].len() - first[at..].trim_start_matches(' ').len();
    at += spaces;
    if let Some(marker) = list_marker(&first[at..]) {
        at += marker;
    }
    let head = first[..at].to_owned();
    let marker_width: usize = first[quote_end..at].chars().map(width).sum();
    let tail = format!("{}{}", &first[..quote_end], " ".repeat(marker_width));
    (head, tail, at)
}

/// 項目 1 つ（続く行の並び）を詰め直す
fn reflow_unit(lines: &[&str], column: usize) -> Vec<String> {
    let (head, tail, body_start) = prefixes(lines[0]);
    // 本文をつなぐ（全角どうしの継ぎ目は空白を入れない）
    let mut text = lines[0][body_start..].trim().to_owned();
    let hard_break = lines
        .last()
        .map(|line| {
            if line.ends_with('\\') {
                "\\"
            } else if line.ends_with("  ") {
                "  "
            } else {
                ""
            }
        })
        .unwrap_or("");
    for line in &lines[1..] {
        let piece = strip_quotes(line).trim();
        if piece.is_empty() {
            continue;
        }
        let joins_wide = text.chars().next_back().is_some_and(is_wide)
            && piece.chars().next().is_some_and(is_wide);
        if !joins_wide && !text.is_empty() {
            text.push(' ');
        }
        text.push_str(piece);
    }
    let text = text.trim_end_matches('\\').trim_end();
    let mut out = Vec::new();
    let mut current = head.clone();
    let mut current_width: usize = head.chars().map(width).sum();
    let prefix_width: usize = tail.chars().map(width).sum();
    let mut start_of_line = true;
    for piece in pieces(text) {
        let piece_width: usize = piece.chars().map(width).sum();
        let is_space = piece == " ";
        if is_space {
            if !start_of_line {
                current.push(' ');
                current_width += 1;
            }
            continue;
        }
        if !start_of_line && current_width + piece_width > column {
            // 行末の空白を落として折る
            let kept = current.trim_end().len();
            current.truncate(kept);
            out.push(current);
            current = tail.clone();
            current_width = prefix_width;
        }
        current.push_str(piece);
        current_width += piece_width;
        start_of_line = false;
    }
    let kept = current.trim_end().len();
    current.truncate(kept);
    current.push_str(hard_break);
    out.push(current);
    out
}

/// 折ってよい所で切った欠片（英語の語・空白・全角 1 字。禁則の字は前後の欠片に付ける）
fn pieces(text: &str) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    let mut start = 0usize;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (index, &(at, ch)) in chars.iter().enumerate() {
        if index == 0 {
            continue;
        }
        let previous = chars[index - 1].1;
        // 切ってよいか: 空白の前後、全角の前後。ただし禁則の字の前後は切らない
        let breakable = (ch == ' ' || previous == ' ' || is_wide(ch) || is_wide(previous))
            && !NO_START.contains(ch)
            && !NO_END.contains(previous);
        if breakable {
            out.push(&text[start..at]);
            start = at;
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_wraps_at_spaces() {
        let text = "one two three four five six seven\neight nine\n";
        assert_eq!(
            reflow(text, 20),
            "one two three four\nfive six seven eight\nnine\n"
        );
    }

    #[test]
    fn japanese_wraps_between_characters_with_kinsoku() {
        // 全角 2 桁で数える。行頭に「。」を置かない
        let text = "あいうえおかきくけ。こさしすせ";
        assert_eq!(reflow(text, 20), "あいうえおかきくけ。\nこさしすせ");
        assert_eq!(reflow(text, 18), "あいうえおかきく\nけ。こさしすせ");
        // 全角どうしの継ぎ目には空白を入れない
        assert_eq!(reflow("あい\nうえ", 80), "あいうえ");
    }

    #[test]
    fn list_items_keep_the_marker_and_hang() {
        let text = "- one two three four five\n- six\n  seven";
        assert_eq!(
            reflow(text, 16),
            "- one two three\n  four five\n- six seven"
        );
        assert_eq!(reflow("1. a b c d e f", 10), "1. a b c d\n   e f");
    }

    #[test]
    fn quotes_continue_with_the_marker() {
        assert_eq!(reflow("> aa bb cc dd\n> ee", 10), "> aa bb cc\n> dd ee");
    }

    #[test]
    fn headings_tables_and_code_are_left_alone() {
        let text = "# heading that is long\n| a | b |\n```\ncode line that is long\n```\n";
        assert_eq!(reflow(text, 10), text);
    }

    #[test]
    fn hard_breaks_split_the_paragraph() {
        assert_eq!(reflow("a b  \nc d", 80), "a b  \nc d");
    }
}

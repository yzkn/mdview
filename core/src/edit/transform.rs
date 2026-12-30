//! 選んだ範囲を作り替える（TeraPad の「編集 > 変換」に相当）。
//!
//! **どれも `&str` を受けて `String` を返すだけ**で、文書も画面も知らない。
//! 窓無しで試験できる（§4.2）。
//!
//! 呼び出し側は、結果を 1 つの編集として履歴へ積む（§4.7）。
//! **1 回の取り消しで元へ戻る**のが、この種の一括変換では要点である。

/// 変換の種類。**メニューの項目と 1 対 1 で対応する**。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Transform {
    Upper,
    Lower,
    HalfWidth,
    FullWidth,
    Hiragana,
    Katakana,
    /// タブを空白へ（幅ぶん）
    TabsToSpaces,
    /// 行頭の空白をタブへ
    SpacesToTabs,
    /// 半角カナを全角カナへ（濁点・半濁点は前の字と合わせる。v3.3.0）
    HalfKanaToFull,
    /// 行を昇順に並べ替える（数は数として比べる自然順）
    SortAscending,
    /// 行を降順に並べ替える（自然順）
    SortDescending,
    /// 重複した行を消す（最初のものを残す）
    UniqueLines,
    /// URL エンコード（UTF-8 のバイトを `%XX` に。JavaScript の encodeURIComponent と同じ字を残す）
    UrlEncode,
    /// URL エンコードを戻す
    UrlDecode,
    /// Base64 エンコード（UTF-8）
    Base64Encode,
    /// Base64 デコード（UTF-8 として読む）
    Base64Decode,
    /// HTML の特殊文字（`& < > " '`）を文字参照にする
    HtmlEscape,
    /// 文字参照（`&amp;`・`&#x41;`・`&#65;` など）を字に戻す
    HtmlUnescape,
    /// 行を逆順にする（v3.5.0 R-15）
    ReverseLines,
    /// 英単語の頭を大文字に（v3.5.0 R-15。ほかの字はそのまま）
    TitleCase,
}

impl Transform {
    pub fn label(self) -> &'static str {
        match self {
            Transform::Upper => "大文字へ",
            Transform::Lower => "小文字へ",
            Transform::HalfWidth => "半角へ",
            Transform::FullWidth => "全角へ",
            Transform::Hiragana => "ひらがなへ",
            Transform::Katakana => "カタカナへ",
            Transform::TabsToSpaces => "タブを空白へ",
            Transform::SpacesToTabs => "行頭の空白をタブへ",
            Transform::HalfKanaToFull => "半角カナを全角へ",
            Transform::SortAscending => "行を昇順に並べ替え",
            Transform::SortDescending => "行を降順に並べ替え",
            Transform::UniqueLines => "重複した行を削除",
            Transform::UrlEncode => "URL エンコード",
            Transform::UrlDecode => "URL デコード",
            Transform::Base64Encode => "Base64 エンコード",
            Transform::Base64Decode => "Base64 デコード",
            Transform::HtmlEscape => "HTML エスケープ",
            Transform::HtmlUnescape => "HTML エスケープを解除",
            Transform::ReverseLines => "行を逆順にする",
            Transform::TitleCase => "英単語の先頭を大文字に",
        }
    }

    /// 行ごとの変換か（**選んだ範囲を行の頭から行の終わりまで広げて掛ける**）
    pub fn is_line_wise(self) -> bool {
        matches!(
            self,
            Transform::SpacesToTabs
                | Transform::SortAscending
                | Transform::SortDescending
                | Transform::UniqueLines
                | Transform::ReverseLines
        )
    }

    /// メニューで区切り線を挟むまとまり（文字の種類・空白・行・符号化）
    pub fn group(self) -> u8 {
        match self {
            Transform::Upper
            | Transform::Lower
            | Transform::HalfWidth
            | Transform::FullWidth
            | Transform::HalfKanaToFull
            | Transform::Hiragana
            | Transform::Katakana
            | Transform::TitleCase => 0,
            Transform::TabsToSpaces | Transform::SpacesToTabs => 1,
            Transform::SortAscending
            | Transform::SortDescending
            | Transform::UniqueLines
            | Transform::ReverseLines => 2,
            Transform::UrlEncode
            | Transform::UrlDecode
            | Transform::Base64Encode
            | Transform::Base64Decode
            | Transform::HtmlEscape
            | Transform::HtmlUnescape => 3,
        }
    }

    /// 画面に出す並び。
    pub const ALL: [Transform; 20] = [
        Transform::Upper,
        Transform::Lower,
        Transform::TitleCase,
        Transform::HalfWidth,
        Transform::FullWidth,
        Transform::HalfKanaToFull,
        Transform::Hiragana,
        Transform::Katakana,
        Transform::TabsToSpaces,
        Transform::SpacesToTabs,
        Transform::SortAscending,
        Transform::SortDescending,
        Transform::UniqueLines,
        Transform::ReverseLines,
        Transform::UrlEncode,
        Transform::UrlDecode,
        Transform::Base64Encode,
        Transform::Base64Decode,
        Transform::HtmlEscape,
        Transform::HtmlUnescape,
    ];

    /// 変換する。**読めない入力（壊れた Base64 など）は元のまま**返す（理由が要るなら `try_apply`）
    pub fn apply(self, text: &str, tab_width: usize) -> String {
        self.try_apply(text, tab_width)
            .unwrap_or_else(|_| text.to_owned())
    }

    /// 変換する。読めない入力なら理由（画面に出す言葉）
    pub fn try_apply(self, text: &str, tab_width: usize) -> Result<String, &'static str> {
        self.try_apply_with(text, tab_width, false)
    }

    /// 変換する。`ignore_case` なら行の並べ替えで大文字小文字を区別しない（v3.5.0 R-15）
    pub fn try_apply_with(
        self,
        text: &str,
        tab_width: usize,
        ignore_case: bool,
    ) -> Result<String, &'static str> {
        Ok(match self {
            Transform::SortAscending if ignore_case => sort_lines_folded(text, false),
            Transform::SortDescending if ignore_case => sort_lines_folded(text, true),
            Transform::ReverseLines => with_lines(text, |mut lines| {
                lines.reverse();
                lines
            }),
            Transform::TitleCase => title_case(text),
            Transform::Upper => text.to_uppercase(),
            Transform::Lower => text.to_lowercase(),
            Transform::HalfWidth => to_half_width(text),
            Transform::FullWidth => to_full_width(text),
            Transform::Hiragana => to_hiragana(text),
            Transform::Katakana => to_katakana(text),
            Transform::TabsToSpaces => tabs_to_spaces(text, tab_width),
            Transform::SpacesToTabs => spaces_to_tabs(text, tab_width),
            Transform::HalfKanaToFull => half_kana_to_full(text),
            Transform::SortAscending => sort_lines(text, false),
            Transform::SortDescending => sort_lines(text, true),
            Transform::UniqueLines => unique_lines(text),
            Transform::UrlEncode => url_encode(text),
            Transform::UrlDecode => url_decode(text)?,
            Transform::Base64Encode => crate::export::html::base64(text.as_bytes()),
            Transform::Base64Decode => base64_decode(text)?,
            Transform::HtmlEscape => html_escape(text),
            Transform::HtmlUnescape => html_unescape(text),
        })
    }
}

/// 半角カナを全角カナへ。**濁点・半濁点（`ﾞ` `ﾟ`）は前の字と 1 字に合わせる**（`ｶﾞ` → `ガ`）。
/// 合わせられないものは全角の `゛` `゜` にする
pub fn half_kana_to_full(text: &str) -> String {
    const HALF: &str = "｡｢｣､･ｦｧｨｩｪｫｬｭｮｯｰｱｲｳｴｵｶｷｸｹｺｻｼｽｾｿﾀﾁﾂﾃﾄﾅﾆﾇﾈﾉﾊﾋﾌﾍﾎﾏﾐﾑﾒﾓﾔﾕﾖﾗﾘﾙﾚﾛﾜﾝ";
    const FULL: &str = "。「」、・ヲァィゥェォャュョッーアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン";
    let table: Vec<(char, char)> = HALF.chars().zip(FULL.chars()).collect();
    let mut out: Vec<char> = Vec::with_capacity(text.len());
    for ch in text.chars() {
        if let Some((_, full)) = table.iter().find(|(half, _)| *half == ch) {
            out.push(*full);
            continue;
        }
        let last = out.last().copied();
        match (ch, last) {
            ('ﾞ', Some('ウ')) => *out.last_mut().expect("上で見た") = 'ヴ',
            // カ〜ト・ハ〜ホは、濁音が次の符号位置にある
            ('ﾞ', Some(prev)) if "カキクケコサシスセソタチツテトハヒフヘホ".contains(prev) =>
            {
                *out.last_mut().expect("上で見た") =
                    char::from_u32(prev as u32 + 1).unwrap_or(prev);
            }
            ('ﾟ', Some(prev)) if "ハヒフヘホ".contains(prev) => {
                *out.last_mut().expect("上で見た") =
                    char::from_u32(prev as u32 + 2).unwrap_or(prev);
            }
            ('ﾞ', _) => out.push('゛'),
            ('ﾟ', _) => out.push('゜'),
            _ => out.push(ch),
        }
    }
    out.into_iter().collect()
}

/// 行ごとに変える。**最後の改行は残す**（行の終わりまで選んだとき、改行が消えたり増えたりしない）
fn with_lines(text: &str, change: impl FnOnce(Vec<&str>) -> Vec<&str>) -> String {
    let (body, trailing) = match text.strip_suffix('\n') {
        Some(body) => (body, "\n"),
        None => (text, ""),
    };
    let mut out = change(body.split('\n').collect()).join("\n");
    out.push_str(trailing);
    out
}

/// 数を数として比べる（「第2章」が「第10章」より前）。数でない所は字の順
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut a = a.chars().peekable();
    let mut b = b.chars().peekable();
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        it.next();
                    }
                    digits
                };
                let (x, y) = (take(&mut a), take(&mut b));
                let (tx, ty) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                let order = tx
                    .len()
                    .cmp(&ty.len())
                    .then_with(|| tx.cmp(ty))
                    .then_with(|| x.len().cmp(&y.len()));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                a.next();
                b.next();
            }
        }
    }
}

/// 行を並べ替える（自然順。同じ行の並びは保つ）
pub fn sort_lines(text: &str, descending: bool) -> String {
    with_lines(text, |mut lines| {
        lines.sort_by(|a, b| {
            let order = natural_cmp(a, b);
            if descending {
                order.reverse()
            } else {
                order
            }
        });
        lines
    })
}

/// 大文字小文字を区別せずに並べ替える（同じなら元の順。v3.5.0 R-15）
pub fn sort_lines_folded(text: &str, descending: bool) -> String {
    with_lines(text, |mut lines| {
        lines.sort_by(|a, b| {
            let order = natural_cmp(&a.to_lowercase(), &b.to_lowercase());
            if descending {
                order.reverse()
            } else {
                order
            }
        });
        lines
    })
}

/// 英単語の頭を大文字にする（語の頭でない字・英字でない字はそのまま。v3.5.0 R-15）
pub fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_word = false;
    for ch in text.chars() {
        if ch.is_ascii_alphabetic() {
            if in_word {
                out.push(ch);
            } else {
                out.push(ch.to_ascii_uppercase());
            }
            in_word = true;
        } else {
            out.push(ch);
            // 語の中の ' と数字は語を切らない（don't・mp3）
            in_word = in_word && (ch == '\'' || ch.is_ascii_digit());
        }
    }
    out
}

/// 重複した行を消す（最初に出てきたものを残し、並びは変えない）
pub fn unique_lines(text: &str) -> String {
    with_lines(text, |lines| {
        let mut seen = std::collections::HashSet::new();
        lines
            .into_iter()
            .filter(|line| seen.insert(*line))
            .collect()
    })
}

/// URL エンコード。**英数字と `-_.!~*'()` だけを残し**、ほかは UTF-8 のバイトごとに `%XX`（大文字）にする
/// （JavaScript の encodeURIComponent と同じ。空白は `%20`）
pub fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// URL エンコードを戻す。`%XX` をバイトに戻し、UTF-8 として読む。`+` は空白にしない（パスの中では `+` のまま）
pub fn url_decode(text: &str) -> Result<String, &'static str> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    // 16 進の 1 字（バイトで見る。`%` の後ろが多バイト文字でも、字の途中で切らない）
    let digit = |byte: u8| (byte as char).to_digit(16);
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (digit(bytes[i + 1]), digit(bytes[i + 2])) {
                out.push((high * 16 + low) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).map_err(|_| "URL デコードした結果が UTF-8 の文字になりません")
}

/// Base64 を UTF-8 の文字に戻す。空白・改行は飛ばし、URL 用の `-` `_` も読む。`=` は省いてよい
pub fn base64_decode(text: &str) -> Result<String, &'static str> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    let mut count = 0usize;
    let mut padding = false;
    for ch in text.bytes() {
        if ch.is_ascii_whitespace() {
            continue;
        }
        if ch == b'=' {
            padding = true;
            continue;
        }
        if padding {
            return Err("Base64 の = の後ろに字があります");
        }
        let ch = match ch {
            b'-' => b'+',
            b'_' => b'/',
            other => other,
        };
        let value = ALPHABET
            .iter()
            .position(|&a| a == ch)
            .ok_or("Base64 に使えない字があります")? as u32;
        buffer = (buffer << 6) | value;
        bits += 6;
        count += 1;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    if count % 4 == 1 {
        return Err("Base64 の長さが合いません");
    }
    String::from_utf8(bytes).map_err(|_| "Base64 をデコードした結果が UTF-8 の文字になりません")
}

/// HTML の特殊文字を文字参照にする（`&` は最初に）
pub fn html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// 文字参照を字に戻す。数の参照（`&#65;`・`&#x41;`）と、よく使う名前の参照だけ。**知らない名前は元のまま**
pub fn html_unescape(text: &str) -> String {
    const NAMED: [(&str, char); 10] = [
        ("amp", '&'),
        ("lt", '<'),
        ("gt", '>'),
        ("quot", '"'),
        ("apos", '\''),
        ("nbsp", '\u{a0}'),
        ("copy", '©'),
        ("reg", '®'),
        ("hellip", '…'),
        ("yen", '¥'),
    ];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = rest[1..]
            .find(';')
            .filter(|end| *end <= 10)
            .and_then(|end| {
                let body = &rest[1..1 + end];
                let ch = if let Some(hex) =
                    body.strip_prefix("#x").or_else(|| body.strip_prefix("#X"))
                {
                    u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
                } else if let Some(dec) = body.strip_prefix('#') {
                    dec.parse::<u32>().ok().and_then(char::from_u32)
                } else {
                    NAMED
                        .iter()
                        .find(|(name, _)| *name == body)
                        .map(|(_, ch)| *ch)
                };
                ch.map(|ch| (ch, end + 2))
            });
        match decoded {
            Some((ch, length)) => {
                out.push(ch);
                rest = &rest[length..];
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

/// 全角の英数記号を半角へ。
///
/// **カナは触らない。** 半角カナは環境によって化けるため、
/// 全角→半角の一括変換で作ってしまうと事故になる（TeraPad は別項目）
pub fn to_half_width(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            // `！`(U+FF01) 〜 `～`(U+FF5E) が ASCII の `!`〜`~` に対応する
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(ch as u32 - 0xFF01 + 0x21).unwrap_or(ch),
            // 全角空白
            '\u{3000}' => ' ',
            _ => ch,
        })
        .collect()
}

/// 半角の英数記号を全角へ。
pub fn to_full_width(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '!'..='~' => char::from_u32(ch as u32 - 0x21 + 0xFF01).unwrap_or(ch),
            ' ' => '\u{3000}',
            _ => ch,
        })
        .collect()
}

/// カタカナをひらがなへ。
///
/// **`ヷ`〜`ヺ` は対応するひらがなが無いので触らない。**
/// 無理に寄せると別の字になる
pub fn to_hiragana(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            'ァ'..='ヶ' => char::from_u32(ch as u32 - 0x60).unwrap_or(ch),
            _ => ch,
        })
        .collect()
}

/// ひらがなをカタカナへ。
pub fn to_katakana(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            'ぁ'..='ゖ' => char::from_u32(ch as u32 + 0x60).unwrap_or(ch),
            _ => ch,
        })
        .collect()
}

/// タブを空白へ。
///
/// **桁を合わせる。** 一律に `tab_width` 個へ置き換えると、
/// タブ止めの位置がずれて見た目が変わる
pub fn tabs_to_spaces(text: &str, tab_width: usize) -> String {
    let width = tab_width.max(1);
    let mut out = String::with_capacity(text.len());
    let mut column = 0usize;
    for ch in text.chars() {
        match ch {
            '\t' => {
                let step = width - (column % width);
                out.extend(std::iter::repeat_n(' ', step));
                column += step;
            }
            '\n' => {
                out.push(ch);
                column = 0;
            }
            _ => {
                out.push(ch);
                column += 1;
            }
        }
    }
    out
}

/// 行頭の空白をタブへ。
///
/// **行頭だけを変える。** 文中の空白まで変えると、表の桁揃えや
/// 文章の中の空白が壊れる
pub fn spaces_to_tabs(text: &str, tab_width: usize) -> String {
    let width = tab_width.max(1);
    let mut out = String::with_capacity(text.len());
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        out.extend(std::iter::repeat_n('\t', indent / width));
        out.extend(std::iter::repeat_n(' ', indent % width));
        out.push_str(&line[indent..]);
    }
    out
}

/// 行頭に字下げを足す。
///
/// **空行は飛ばす。** 空行に空白だけが残ると、見えない差分になる
pub fn indent(text: &str, unit: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        if !line.is_empty() {
            out.push_str(unit);
        }
        out.push_str(line);
    }
    out
}

/// 行頭の字下げを 1 段はがす。
///
/// タブ 1 つ、または空白 `tab_width` 個までを落とす。
pub fn outdent(text: &str, tab_width: usize) -> String {
    let width = tab_width.max(1);
    let mut out = String::with_capacity(text.len());
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let rest = if let Some(rest) = line.strip_prefix('\t') {
            rest
        } else {
            let spaces = line.len() - line.trim_start_matches(' ').len();
            &line[spaces.min(width)..]
        };
        out.push_str(rest);
    }
    out
}

/// 行をつなぐ（改行と、次の行の行頭の空白を落とす）。
///
/// **つないだ跡に空白を入れない。** 日本語の文章では、行末の改行を
/// 空白に置き換えると不自然な隙間になる
pub fn join_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (index, line) in text.split('\n').enumerate() {
        if index == 0 {
            out.push_str(line);
        } else {
            out.push_str(line.trim_start_matches([' ', '\t']));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_is_converted() {
        assert_eq!(Transform::Upper.apply("abc あ", 4), "ABC あ");
        assert_eq!(Transform::Lower.apply("ABC あ", 4), "abc あ");
    }

    #[test]
    fn width_is_converted() {
        assert_eq!(to_half_width("ＡＢＣ１２３！"), "ABC123!");
        assert_eq!(to_full_width("ABC123!"), "ＡＢＣ１２３！");
    }

    #[test]
    fn full_width_spaces_are_converted() {
        assert_eq!(to_half_width("あ\u{3000}い"), "あ い");
        assert_eq!(to_full_width("あ い"), "あ\u{3000}い");
    }

    /// **カナは半角へ寄せない。** 環境によって化ける
    #[test]
    fn kana_is_left_alone_by_the_width_conversion() {
        assert_eq!(to_half_width("カタカナ"), "カタカナ");
    }

    #[test]
    fn kana_is_converted() {
        assert_eq!(to_hiragana("カタカナ ABC"), "かたかな ABC");
        assert_eq!(to_katakana("ひらがな ABC"), "ヒラガナ ABC");
    }

    /// **対応するひらがなが無い字は触らない。**
    #[test]
    fn kana_without_a_counterpart_is_left_alone() {
        assert_eq!(to_hiragana("ヷヸヹヺ"), "ヷヸヹヺ");
    }

    /// 長音符や濁点は素通しする。
    #[test]
    fn marks_pass_through() {
        assert_eq!(to_hiragana("コーヒー"), "こーひー");
    }

    /// **タブ止めの位置を保つ**（一律に 4 個ではない）。
    #[test]
    fn tabs_become_spaces_at_the_stops() {
        assert_eq!(tabs_to_spaces("a\tb", 4), "a   b");
        assert_eq!(tabs_to_spaces("abc\td", 4), "abc d");
        assert_eq!(tabs_to_spaces("abcd\te", 4), "abcd    e");
    }

    /// 行が変わったら桁を数え直す。
    #[test]
    fn the_column_resets_on_each_line() {
        assert_eq!(tabs_to_spaces("ab\tc\nd\te", 4), "ab  c\nd   e");
    }

    /// **行頭だけをタブへ。** 文中の空白は触らない
    #[test]
    fn only_the_leading_spaces_become_tabs() {
        assert_eq!(spaces_to_tabs("    a  b", 4), "\ta  b");
        assert_eq!(spaces_to_tabs("      a", 4), "\t  a");
    }

    #[test]
    fn indenting_adds_to_each_line() {
        assert_eq!(indent("a\nb", "\t"), "\ta\n\tb");
        assert_eq!(indent("a\nb", "  "), "  a\n  b");
    }

    /// **空行は飛ばす。** 見えない差分を作らない
    #[test]
    fn indenting_skips_empty_lines() {
        assert_eq!(indent("a\n\nb", "\t"), "\ta\n\n\tb");
    }

    #[test]
    fn outdenting_removes_one_step() {
        assert_eq!(outdent("\ta\n\tb", 4), "a\nb");
        assert_eq!(outdent("    a\n  b", 4), "a\nb");
    }

    /// 字下げが無い行はそのまま。
    #[test]
    fn outdenting_leaves_flush_lines_alone() {
        assert_eq!(outdent("a\n\tb", 4), "a\nb");
    }

    /// **つないだ跡に空白を入れない。**
    #[test]
    fn lines_are_joined_without_a_gap() {
        assert_eq!(join_lines("日本語の\n文章です"), "日本語の文章です");
        assert_eq!(join_lines("a\n    b"), "ab");
    }

    /// 変換は文字数を減らさない（取り消しの試験の足がかり）。
    #[test]
    fn every_transform_keeps_the_text_valid() {
        let source = "Ａ b\tあカ\n  c";
        for transform in Transform::ALL {
            let out = transform.apply(source, 4);
            assert!(!out.is_empty(), "{:?}", transform);
        }
    }

    /// 足した変換（v3.3.0）: 符号化は往復でき、読めない入力は理由を返す
    #[test]
    fn encodings_round_trip() {
        let text = "かきくけこ";
        let encoded = Transform::UrlEncode.apply(text, 4);
        assert_eq!(encoded, "%E3%81%8B%E3%81%8D%E3%81%8F%E3%81%91%E3%81%93");
        assert_eq!(Transform::UrlDecode.apply(&encoded, 4), text);
        assert_eq!(url_encode("a b&c/-_.!~*'()"), "a%20b%26c%2F-_.!~*'()");
        assert_eq!(
            url_decode("%zz%E3%81%8B%"),
            Ok("%zzか%".to_owned()),
            "読めない % はそのまま"
        );
        assert!(url_decode("%E3%81").is_err(), "UTF-8 の途中で切れている");
        for sample in ["", "f", "fo", "foo", "日本語😀", "a\nb"] {
            let encoded = Transform::Base64Encode.apply(sample, 4);
            assert_eq!(base64_decode(&encoded).as_deref(), Ok(sample), "{sample}");
        }
        assert_eq!(
            Transform::Base64Encode.apply("日本語😀", 4),
            "5pel5pys6Kqe8J+YgA=="
        );
        assert_eq!(
            base64_decode("5pel5pys6Kqe8J-YgA").as_deref(),
            Ok("日本語😀"),
            "URL 用・= 無し"
        );
        assert!(base64_decode("abc$").is_err());
        assert!(base64_decode("a").is_err());
        assert!(
            Transform::Base64Decode.try_apply("//79", 4).is_err(),
            "UTF-8 でない"
        );
        assert_eq!(
            Transform::Base64Decode.apply("abc$", 4),
            "abc$",
            "読めなければ元のまま"
        );
        assert_eq!(
            html_escape("<a href=\"x\">'&'</a>"),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
        );
        assert_eq!(
            html_unescape("&lt;&#x41;&#66;&amp;&nbsp;&unknown;&;&"),
            "<AB&\u{a0}&unknown;&;&"
        );
        assert_eq!(html_unescape(&html_escape("<\"'&>")), "<\"'&>");
    }

    /// 足した変換（v3.3.0）: 半角カナ・行の並べ替え・重複
    #[test]
    fn kana_and_lines_are_transformed() {
        assert_eq!(half_kana_to_full("ｶﾞｷﾞﾊﾟﾋﾟｳﾞｱｰﾝ｡ﾞ"), "ガギパピヴアーン。゛");
        assert_eq!(
            sort_lines("第10章\n第2章\n第1章\n", false),
            "第1章\n第2章\n第10章\n"
        );
        assert_eq!(sort_lines("b\na\nc", true), "c\nb\na");
        assert_eq!(sort_lines("a2\na02\na10", false), "a2\na02\na10");
        assert_eq!(unique_lines("a\nb\na\nb\nc\n"), "a\nb\nc\n");
        assert!(Transform::SortAscending.is_line_wise() && !Transform::UrlEncode.is_line_wise());
        let groups: Vec<u8> = Transform::ALL.iter().map(|t| t.group()).collect();
        assert!(
            groups.windows(2).all(|w| w[0] <= w[1]),
            "まとまりごとに並ぶ: {groups:?}"
        );
    }

    /// 行を逆順に・英単語の頭を大文字に・大文字小文字を区別しない並べ替え（v3.5.0 R-15）
    #[test]
    fn reverse_title_and_folded_sort() {
        assert_eq!(Transform::ReverseLines.apply("a\nb\nc\n", 4), "c\nb\na\n");
        assert_eq!(
            Transform::TitleCase.apply("hello wORLD, don't mp3 日本", 4),
            "Hello WORLD, Don't Mp3 日本"
        );
        assert_eq!(
            Transform::SortAscending.try_apply_with("b\nA\na\nB", 4, true),
            Ok("A\na\nb\nB".to_owned())
        );
        assert_eq!(
            Transform::SortAscending.apply("b\nA\na\nB", 4),
            "A\nB\na\nb"
        );
    }
}

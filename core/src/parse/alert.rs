//! GitHub のアラート（`> [!NOTE]`・`[!TIP]`・`[!IMPORTANT]`・`[!WARNING]`・`[!CAUTION]`。v3 R-08）。
//!
//! 引用の 1 行目が `[!種類]` のものを、色と見出しの付いた枠で描く。解析は comrak の `alerts` の拡張に任せ、
//! ここでは種類・見出しの字・色と、ブロックの原文から種類を読む口を持つ。
//!
//! **設定で切れる**（`github_alerts`）。切ると、いままでどおり普通の引用として描く（1 行目も字のまま）
//!
//! v5.2.0 R-11 で、ほかの種類（`[!INFO]` など。色は 5 種類のどれか）と、折りたたみ（`[!NOTE]-`・`[!NOTE]+`）を加えた。
//! comrak はどちらも知らないので、解析の前に `normalize` で comrak の書き方へ直す

use std::sync::atomic::{AtomicBool, Ordering};

use std::borrow::Cow;

use comrak::nodes::{AlertType, NodeValue};
use comrak::{parse_document, Arena, Options};

/// アラートを描くか（設定 `github_alerts`。アプリが合わせる）
static ENABLED: AtomicBool = AtomicBool::new(true);

/// アラートを描くかを決める（設定が変わったとき。試験では変えない）
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// アラートを描くか
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// 地の濃さ（種類の色をこの不透明度で敷く）。画面・PDF・PPTX で同じ。明るい配色でも暗い配色でも字が読める薄さ
pub const TINT: f32 = 0.10;

/// 字の色（RGBA）が明るい = 暗い配色か
pub fn dark_text(text: [f32; 4]) -> bool {
    0.2126 * text[0] + 0.7152 * text[1] + 0.0722 * text[2] > 0.5
}

/// アラートの種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlertKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl AlertKind {
    pub const ALL: [AlertKind; 5] = [
        AlertKind::Note,
        AlertKind::Tip,
        AlertKind::Important,
        AlertKind::Warning,
        AlertKind::Caution,
    ];

    /// 原文の印（`[!NOTE]` の中の字。大文字）
    pub fn tag(self) -> &'static str {
        match self {
            AlertKind::Note => "NOTE",
            AlertKind::Tip => "TIP",
            AlertKind::Important => "IMPORTANT",
            AlertKind::Warning => "WARNING",
            AlertKind::Caution => "CAUTION",
        }
    }

    /// 見出しの字（原文に見出しが書かれていなければ、これを出す）。
    /// **GitHub と同じ英語**（利用者の判断。2026-10-29。GitHub で見たときと同じ見出しになる）
    pub fn label(self) -> &'static str {
        match self {
            AlertKind::Note => "Note",
            AlertKind::Tip => "Tip",
            AlertKind::Important => "Important",
            AlertKind::Warning => "Warning",
            AlertKind::Caution => "Caution",
        }
    }

    /// 色（`#rrggbb`）。`dark` は暗い配色のとき。**GitHub と同じ色**（見慣れた色で種類が分かる）
    pub fn rgb(self, dark: bool) -> u32 {
        match (self, dark) {
            (AlertKind::Note, false) => 0x0969da,
            (AlertKind::Note, true) => 0x4493f8,
            (AlertKind::Tip, false) => 0x1a7f37,
            (AlertKind::Tip, true) => 0x3fb950,
            (AlertKind::Important, false) => 0x8250df,
            (AlertKind::Important, true) => 0xab7df8,
            (AlertKind::Warning, false) => 0x9a6700,
            (AlertKind::Warning, true) => 0xd29922,
            (AlertKind::Caution, false) => 0xcf222e,
            (AlertKind::Caution, true) => 0xf85149,
        }
    }

    /// 色を `iced` の色で
    pub fn color(self, dark: bool) -> iced::Color {
        let hex = self.rgb(dark);
        iced::Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
    }

    /// 色を RGBA（0〜1）で。スライド・PPTX の書き出しが使う
    pub fn rgba(self, dark: bool) -> [f32; 4] {
        let hex = self.rgb(dark);
        [
            ((hex >> 16) & 0xff) as f32 / 255.0,
            ((hex >> 8) & 0xff) as f32 / 255.0,
            (hex & 0xff) as f32 / 255.0,
            1.0,
        ]
    }

    pub fn from_comrak(kind: AlertType) -> AlertKind {
        match kind {
            AlertType::Note => AlertKind::Note,
            AlertType::Tip => AlertKind::Tip,
            AlertType::Important => AlertKind::Important,
            AlertType::Warning => AlertKind::Warning,
            AlertType::Caution => AlertKind::Caution,
        }
    }
}

/// 加えた種類（v5.2.0 R-11）。原文の字・色を借りる種類・題名が無いときの名前
const MORE: [(&str, AlertKind, &str); 14] = [
    ("INFO", AlertKind::Note, "Info"),
    ("ABSTRACT", AlertKind::Note, "Abstract"),
    ("SUMMARY", AlertKind::Note, "Summary"),
    ("HINT", AlertKind::Tip, "Hint"),
    ("SUCCESS", AlertKind::Tip, "Success"),
    ("CHECK", AlertKind::Tip, "Check"),
    ("DONE", AlertKind::Tip, "Done"),
    ("QUESTION", AlertKind::Important, "Question"),
    ("FAQ", AlertKind::Important, "FAQ"),
    ("ATTENTION", AlertKind::Warning, "Attention"),
    ("DANGER", AlertKind::Caution, "Danger"),
    ("ERROR", AlertKind::Caution, "Error"),
    ("BUG", AlertKind::Caution, "Bug"),
    ("FAILURE", AlertKind::Caution, "Failure"),
];

/// アラートの 1 行目の `[!種類]` から後ろを読んだもの
struct Head<'a> {
    kind: AlertKind,
    /// 題名が無いときの名前
    name: &'static str,
    /// 折りたためるなら、初めに畳んでおくか（`-` は `true`、`+` は `false`）
    fold: Option<bool>,
    /// 題名（前後の空白を除く。無ければ空）
    title: &'a str,
}

/// `[!種類]` で始まる字（引用の記号の後ろ）を読む。リンク（`[!x](…)`）は読まない
fn head_of(text: &str) -> Option<Head<'_>> {
    let inner = text.strip_prefix("[!")?;
    let close = inner.find(']')?;
    let (tag, rest) = (&inner[..close], &inner[close + 1..]);
    if rest.starts_with(['(', '[']) {
        return None;
    }
    let (kind, name) = AlertKind::ALL
        .into_iter()
        .map(|kind| (kind.tag(), kind, kind.label()))
        .chain(MORE)
        .find(|(known, ..)| known.eq_ignore_ascii_case(tag))
        .map(|(_, kind, name)| (kind, name))?;
    let (fold, title) = match rest.as_bytes().first() {
        Some(b'-') => (Some(true), &rest[1..]),
        Some(b'+') => (Some(false), &rest[1..]),
        _ => (None, rest),
    };
    Some(Head {
        kind,
        name,
        fold,
        title: title.trim(),
    })
}

/// 引用のブロックの原文の 1 行目を読む。**描かない設定のときは `None`**
fn block_head(source: &str) -> Option<Head<'_>> {
    if !enabled() {
        return None;
    }
    let first = source.lines().next()?.trim_start();
    head_of(first.strip_prefix('>')?.trim_start())
}

/// 引用のブロックの原文から、アラートの種類を読む（1 行目が `> [!種類]`。大文字小文字は問わない。後ろに見出しを書いてもよい）。
/// **描かない設定のときは `None`**
pub fn alert_of(source: &str) -> Option<AlertKind> {
    block_head(source).map(|head| head.kind)
}

/// 折りたためるアラートなら、初めに畳んでおくか（`> [!NOTE]-` は `true`、`> [!NOTE]+` は `false`。v5.2.0 R-11）
pub fn fold_of(source: &str) -> Option<bool> {
    block_head(source)?.fold
}

/// comrak が読める書き方へ直す（v5.2.0 R-11）。加えた種類は色を借りる種類に、題名が無ければ名前を題名にし、
/// 折りたたみの `-`・`+` を除く。行の数は変えない。直す所が無ければ、そのまま返す。
///
/// **場所は comrak に聞く**（コードの中の `> [!INFO]` を直さないため）。候補の行が無ければ解析しない
pub fn normalize<'a>(source: &'a str, options: &Options<'_>) -> Cow<'a, str> {
    if !enabled() || !source.lines().any(needs_rewrite) {
        return Cow::Borrowed(source);
    }
    let mut starts = vec![0];
    starts.extend(source.match_indices('\n').map(|(at, _)| at + 1));
    let arena = Arena::new();
    let root = parse_document(&arena, source, options);
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    for node in root.descendants() {
        let data = node.data.borrow();
        if !matches!(data.value, NodeValue::BlockQuote | NodeValue::Alert(_)) {
            continue;
        }
        let position = data.sourcepos.start;
        let Some(&line) = starts.get(position.line.wrapping_sub(1)) else {
            continue;
        };
        let quote = line + position.column.saturating_sub(1);
        let Some(rest) = source.get(quote..).and_then(|t| t.strip_prefix('>')) else {
            continue;
        };
        let rest = rest.split(['\r', '\n']).next().unwrap_or_default();
        // 字下げしたコード（空白 5 つ以上）は引用の中のコード
        let blank = rest.len() - rest.trim_start_matches(' ').len();
        if blank > 4 {
            continue;
        }
        let Some(head) = head_of(&rest[blank..]) else {
            continue;
        };
        let title = if head.title.is_empty() {
            head.name
        } else {
            head.title
        };
        edits.push((
            quote..quote + 1 + rest.len(),
            format!("> [!{}] {title}", head.kind.tag()),
        ));
    }
    let mut out = source.to_owned();
    edits.sort_by_key(|(range, _)| range.start);
    for (range, text) in edits.into_iter().rev() {
        out.replace_range(range, &text);
    }
    Cow::Owned(out)
}

/// comrak がそのままでは読めないアラートの 1 行目らしい行か
fn needs_rewrite(line: &str) -> bool {
    line.match_indices("[!").any(|(at, _)| {
        line[..at].trim_end().ends_with('>')
            && head_of(&line[at..]).is_some_and(|head| {
                head.fold.is_some() || head.name != head.kind.label() || !line[..at].ends_with("> ")
            })
    })
}

/// 見出しの字: 原文に書いた見出し（`> [!NOTE] 見出し`）が無ければ、種類の字
pub fn title_of(kind: AlertKind, written: Option<&str>) -> String {
    match written.map(str::trim) {
        Some(title) if !title.is_empty() => title.to_owned(),
        _ => kind.label().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 5 つの種類を、大文字小文字を問わず読む。引用でないもの・知らない種類は読まない
    #[test]
    fn kinds_are_read_from_the_first_line() {
        assert_eq!(alert_of("> [!NOTE]\n> 本文\n"), Some(AlertKind::Note));
        assert_eq!(alert_of(">[!tip]\n>本文"), Some(AlertKind::Tip));
        assert_eq!(
            alert_of("  > [!Important] 見出し\n> 本文"),
            Some(AlertKind::Important)
        );
        assert_eq!(alert_of("> [!WARNING]"), Some(AlertKind::Warning));
        assert_eq!(alert_of("> [!CAUTION]\n"), Some(AlertKind::Caution));
        assert_eq!(alert_of("> 普通の引用\n"), None);
        assert_eq!(alert_of("> [!DANGER]\n> 本文"), Some(AlertKind::Caution));
        assert_eq!(alert_of("> [!faq] 題\n> 本文"), Some(AlertKind::Important));
        assert_eq!(alert_of("> [!UNKNOWN]\n> 本文"), None);
        assert_eq!(alert_of("> [!INFO](x)\n"), None, "リンク");
        assert_eq!(alert_of("[!NOTE] 引用ではない"), None);
    }

    /// 折りたたみの印を読む。`]` のすぐ後ろだけ
    #[test]
    fn folds_are_read_right_after_the_tag() {
        assert_eq!(fold_of("> [!NOTE]- 題\n> 本文"), Some(true));
        assert_eq!(fold_of("> [!info]+\n> 本文"), Some(false));
        assert_eq!(fold_of("> [!NOTE] - 題\n> 本文"), None);
        assert_eq!(fold_of("> [!OTHER]-\n> 本文"), None);
    }

    /// comrak の書き方へ直す。コードの中と、直さなくてよい文書はそのまま
    #[test]
    fn sources_are_rewritten_for_comrak() {
        let mut options = Options::default();
        options.extension.alerts = true;
        let fixed = |text: &str| normalize(text, &options).into_owned();
        assert_eq!(fixed("> [!INFO]\n> 本文\n"), "> [!NOTE] Info\n> 本文\n");
        assert_eq!(fixed("> [!BUG]- 題\r\n> 本文"), "> [!CAUTION] 題\r\n> 本文");
        assert_eq!(fixed("> [!NOTE]+\n> 本文"), "> [!NOTE] Note\n> 本文");
        assert_eq!(fixed("- > [!DONE]\n  > 本文"), "- > [!TIP] Done\n  > 本文");
        assert_eq!(
            fixed("> 前\n>\n> > [!FAQ]\n> > 本文"),
            "> 前\n>\n> > [!IMPORTANT] FAQ\n> > 本文"
        );
        for same in [
            "```\n> [!INFO]\n```\n",
            "    > [!INFO]\n",
            "> 本文\n> [!INFO]\n",
            "> [!INFO](x)\n",
        ] {
            assert_eq!(fixed(same), same);
        }
        assert!(matches!(
            normalize("> [!NOTE] 題\n", &options),
            Cow::Borrowed(_)
        ));
    }

    /// 見出しが書いてあればそれ、無ければ種類の字
    #[test]
    fn titles_fall_back_to_the_kind() {
        assert_eq!(title_of(AlertKind::Tip, None), "Tip");
        assert_eq!(title_of(AlertKind::Tip, Some("  ")), "Tip");
        assert_eq!(title_of(AlertKind::Tip, Some("近道")), "近道");
    }

    /// 明るい配色と暗い配色で色が違う（暗い配色では明るく）
    #[test]
    fn colors_differ_by_theme() {
        for kind in AlertKind::ALL {
            assert_ne!(kind.rgb(false), kind.rgb(true));
        }
    }
}

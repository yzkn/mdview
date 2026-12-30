//! コードブロックの変数 `{{名前}}`（v5.1.0 R-05）。
//!
//! 手順書のコマンドを、値を入れてからコピーするためのもの。**原文は変えない。**
//! テンプレートエンジンの構文（`{{ host }}`・`{{a.b}}`・`{{#if}}`）は変数として扱わない。

use std::ops::Range;

/// 値の入れ方
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VarKind {
    /// `{{host}}`: 値を打つ
    Free,
    /// `{{port=22}}`: 既定値がある
    Default(String),
    /// `{{env:dev|stg|prd}}`: 候補から選ぶ
    Choice(Vec<String>),
}

/// 原文の中の変数 1 つ
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeVar {
    pub name: String,
    pub kind: VarKind,
    /// `{{` から `}}` までのバイト範囲
    pub range: Range<usize>,
}

/// 名前に使える字（文字・数字・`_`・`-`）
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
}

/// `{{` と `}}` の間を読む。変数でなければ `None`
fn read(inner: &str) -> Option<(String, VarKind)> {
    if is_name(inner) {
        return Some((inner.to_owned(), VarKind::Free));
    }
    let at = inner.find(['=', ':'])?;
    let (name, rest) = (&inner[..at], &inner[at + 1..]);
    if !is_name(name) {
        return None;
    }
    if inner[at..].starts_with('=') {
        return Some((name.to_owned(), VarKind::Default(rest.to_owned())));
    }
    // 表のセルの中では `|` を書けないので、`,` でも区切れる
    let separator = if rest.contains('|') { '|' } else { ',' };
    let choices: Vec<String> = rest
        .split(separator)
        .map(str::trim)
        .filter(|choice| !choice.is_empty())
        .map(str::to_owned)
        .collect();
    (!choices.is_empty()).then(|| (name.to_owned(), VarKind::Choice(choices)))
}

/// 変数を前から順に探す。**行をまたぐものは変数にしない**
pub fn find(text: &str) -> Vec<CodeVar> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while let Some(open) = text[at..].find("{{").map(|found| at + found) {
        let body = open + 2;
        let line_end = text[body..].find('\n').map_or(text.len(), |n| body + n);
        let Some(close) = text[body..line_end].find("}}").map(|found| body + found) else {
            at = body;
            continue;
        };
        match read(&text[body..close]) {
            Some((name, kind)) => {
                at = close + 2;
                out.push(CodeVar {
                    name,
                    kind,
                    range: open..at,
                });
            }
            // `{{{name}}` のように開きが重なる場合は、1 字ずらして読み直す
            None => at = open + 1,
        }
    }
    out
}

/// 入力欄にするもの。**同じ名前は 1 つにまとめる**（既定値や候補のある書き方を優先する）
pub fn fields(vars: &[CodeVar]) -> Vec<(String, VarKind)> {
    let mut out: Vec<(String, VarKind)> = Vec::new();
    for var in vars {
        match out.iter_mut().find(|(name, _)| *name == var.name) {
            Some((_, kind)) if *kind == VarKind::Free => *kind = var.kind.clone(),
            Some(_) => {}
            None => out.push((var.name.clone(), var.kind.clone())),
        }
    }
    out
}

/// 値を入れる。`value` が `None` か空を返した変数は、原文のまま残す。**エスケープはしない**
pub fn fill(text: &str, vars: &[CodeVar], value: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0usize;
    for var in vars {
        out.push_str(&text[at..var.range.start]);
        match value(&var.name).filter(|value| !value.is_empty()) {
            Some(value) => out.push_str(&value),
            None => out.push_str(&text[var.range.clone()]),
        }
        at = var.range.end;
    }
    out.push_str(&text[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str) -> Vec<String> {
        find(text).into_iter().map(|var| var.name).collect()
    }

    #[test]
    fn three_ways_to_write_are_read() {
        let vars = find("ssh {{user}}@{{host-1}} -p {{port=22}} # {{env:dev|stg|prd}} {{e2:a, b}}");
        let kinds: Vec<_> = vars.iter().map(|var| var.kind.clone()).collect();
        let list =
            |items: &[&str]| VarKind::Choice(items.iter().map(|s| (*s).to_owned()).collect());
        assert_eq!(
            kinds,
            vec![
                VarKind::Free,
                VarKind::Free,
                VarKind::Default("22".to_owned()),
                list(&["dev", "stg", "prd"]),
                list(&["a", "b"]),
            ]
        );
        assert_eq!(names("{{サーバー名}}"), vec!["サーバー名"]);
    }

    /// テンプレートエンジンの構文は変数にしない
    #[test]
    fn template_syntax_is_left_alone() {
        for text in [
            "{{ host }}",
            "{{a.b}}",
            "{{#if x}}",
            "{{}}",
            "{{=x}}",
            "{{x:}}",
            "{{a\nb}}",
            "${{ secrets.TOKEN }}",
            "{{.Name}}",
            "{{x",
        ] {
            assert!(names(text).is_empty(), "{text}");
        }
        assert_eq!(names("{{{x}}}"), vec!["x"]);
        assert_eq!(names("{{ a }} {{b}}"), vec!["b"], "後ろの変数は拾う");
    }

    #[test]
    fn values_go_in_as_they_are_and_empty_ones_stay() {
        let text = "ssh {{user}}@{{host}} -p {{port=22}} {{host}}";
        let vars = find(text);
        assert_eq!(fields(&vars).len(), 3, "同じ名前は 1 欄");
        let out = fill(text, &vars, |name| match name {
            "host" => Some("a b;$x\"".to_owned()),
            "port" => Some("2222".to_owned()),
            _ => Some(String::new()),
        });
        assert_eq!(out, "ssh {{user}}@a b;$x\" -p 2222 a b;$x\"");
    }

    /// 既定値のある書き方が後ろにあっても、欄には既定値が付く
    #[test]
    fn a_later_default_wins_over_a_bare_name() {
        let vars = find("{{p}} {{p=1}} {{p=2}}");
        assert_eq!(
            fields(&vars),
            vec![("p".to_owned(), VarKind::Default("1".to_owned()))]
        );
    }
}

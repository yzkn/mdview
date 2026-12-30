//! 設定・入力フォームの欄（API 2）。
//!
//! `contributes.settings`（プラグインごとの設定）と、スクリプトが出す入力フォーム（`ui.showForm`）は同じ欄を使う。
//! ここでは欄の定義の検査と値のそろえ方だけを決め、画面は本体が描く。

use serde::Deserialize;
use serde_json::{Map, Value};

/// 1 つのフォーム・設定に並べる欄の数の上限
pub const FIELD_MAX: usize = 40;

/// 欄の種類
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FieldKind {
    /// 1 行の文字
    #[default]
    String,
    /// 複数行の文字（辞書・ひな形）
    Multiline,
    /// 数
    Number,
    /// 入り切り
    Boolean,
    /// 選択肢から 1 つ（`options`）
    Select,
    /// 開くファイルのパス
    File,
    /// 保存先のファイルのパス
    SaveFile,
    /// フォルダーのパス
    Folder,
}

/// 欄 1 つ
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct FieldDef {
    /// 値の名前（スクリプトが読む鍵）
    pub key: String,
    pub title: String,
    #[serde(default, rename = "type")]
    pub kind: FieldKind,
    #[serde(default)]
    pub default: Value,
    #[serde(default)]
    pub description: String,
    /// 選択肢（`select`）
    #[serde(default)]
    pub options: Vec<String>,
    /// ファイルの拡張子（`file`・`saveFile`。点は付けない）
    #[serde(default)]
    pub extensions: Vec<String>,
}

impl FieldDef {
    /// 使えない定義なら理由
    pub fn problem(&self) -> Option<String> {
        if !super::valid_id(&self.key) {
            return Some(format!(
                "欄「{}」の key には英数字と . - _ だけを使ってください",
                self.title
            ));
        }
        if self.title.trim().is_empty() {
            return Some(format!("欄 {} の title が空です", self.key));
        }
        if self.kind == FieldKind::Select && self.options.is_empty() {
            return Some(format!("欄 {} に options（選択肢）がありません", self.key));
        }
        if !self.default.is_null() && self.coerce(&self.default).is_none() {
            return Some(format!("欄 {} の default が種類に合いません", self.key));
        }
        None
    }

    /// 既定値（書いていなければ種類ごとの空の値）
    pub fn default_value(&self) -> Value {
        self.coerce(&self.default)
            .unwrap_or_else(|| match self.kind {
                FieldKind::Boolean => Value::Bool(false),
                FieldKind::Number => Value::from(0),
                FieldKind::Select => self
                    .options
                    .first()
                    .map_or(Value::Null, |first| Value::from(first.as_str())),
                _ => Value::from(""),
            })
    }

    /// 種類に合う値だけを通す（合わなければ `None`）
    pub fn coerce(&self, value: &Value) -> Option<Value> {
        match self.kind {
            FieldKind::Boolean => value.as_bool().map(Value::Bool),
            FieldKind::Number => value.is_number().then(|| value.clone()),
            FieldKind::Select => value
                .as_str()
                .filter(|text| self.options.iter().any(|option| option == text))
                .map(Value::from),
            _ => value.as_str().map(Value::from),
        }
    }
}

/// 使える欄だけを残し、捨てた理由を返す（鍵の重なりも捨てる）
pub fn check(fields: &[FieldDef]) -> (Vec<FieldDef>, Vec<String>) {
    let mut kept: Vec<FieldDef> = Vec::new();
    let mut problems = Vec::new();
    for field in fields {
        if let Some(reason) = field.problem() {
            problems.push(reason);
        } else if kept.iter().any(|other| other.key == field.key) {
            problems.push(format!("欄 {} が重なっています", field.key));
        } else if kept.len() >= FIELD_MAX {
            problems.push(format!("欄は {FIELD_MAX} 個までです"));
            break;
        } else {
            kept.push(field.clone());
        }
    }
    (kept, problems)
}

/// 保存した値を既定値に重ねる（知らない鍵・種類の合わない値は使わない）
pub fn resolve(fields: &[FieldDef], saved: Option<&Map<String, Value>>) -> Map<String, Value> {
    fields
        .iter()
        .map(|field| {
            let value = saved
                .and_then(|saved| saved.get(&field.key))
                .and_then(|value| field.coerce(value))
                .unwrap_or_else(|| field.default_value());
            (field.key.clone(), value)
        })
        .collect()
}

/// **既定値と違うものだけ**を残す（設定ファイルへ書く分。次の版で既定を変えたときに古い値が残らない）
pub fn changed(fields: &[FieldDef], values: &Map<String, Value>) -> Map<String, Value> {
    fields
        .iter()
        .filter_map(|field| {
            let value = field.coerce(values.get(&field.key)?)?;
            (value != field.default_value()).then(|| (field.key.clone(), value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(json: &str) -> Vec<FieldDef> {
        serde_json::from_str(json).unwrap()
    }

    /// 使えない欄は理由付きで捨て、値は種類に合うものだけを既定値に重ねる
    #[test]
    fn fields_are_checked_and_resolved() {
        let all = fields(
            r#"[
            {"key":"n","title":"数","type":"number","default":3},
            {"key":"b","title":"入り切り","type":"boolean"},
            {"key":"s","title":"選ぶ","type":"select","options":["a","b"]},
            {"key":"f","title":"ファイル","type":"saveFile","extensions":["docx"]},
            {"key":"n","title":"重なり"},
            {"key":"だめ","title":"鍵"},
            {"key":"x","title":"選択肢なし","type":"select"},
            {"key":"y","title":"既定が違う","type":"number","default":"a"}
        ]"#,
        );
        let (kept, problems) = check(&all);
        assert_eq!(kept.len(), 4);
        assert_eq!(problems.len(), 4, "{problems:?}");
        let saved = serde_json::json!({"n": 5, "b": "yes", "s": "c", "unknown": 1});
        let values = resolve(&kept, saved.as_object());
        assert_eq!(
            Value::Object(values.clone()),
            serde_json::json!({"n": 5, "b": false, "s": "a", "f": ""})
        );
        assert_eq!(
            Value::Object(changed(&kept, &values)),
            serde_json::json!({"n": 5}),
            "既定と違うものだけ"
        );
    }
}

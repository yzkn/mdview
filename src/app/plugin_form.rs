//! プラグインの入力フォームと、プラグインごとの設定（API 2）。
//!
//! どちらも同じ欄（`mdview_core::plugin::field`）を並べる。違うのは決定したときにすることだけ:
//!
//! - **設定**（`contributes.settings`）: 既定と違う値を設定ファイルに残す
//! - **入力フォーム**（`ui.showForm`）: 値を添えて、同じプラグインの操作を動かす
//!
//! **ファイルの欄が渡すのはパスだけ。** JavaScript のプラグインがファイルに触れないことは変わらない
//! （中身を読み書きできるのは、許可を得た別のプロセスのプラグインだけ）。

use std::path::PathBuf;

use iced::widget::{button, column, container, row, text, text_editor};
use iced::{Element, Length, Task};
use serde_json::{Map, Value};

use super::plugins::PluginMessage;
use super::{fluent, notice, picker, App};
use crate::render::Message;
use mdview_core::plugin::field::{self, FieldDef, FieldKind};
use mdview_core::plugin::Catalog;

/// 欄の操作
#[derive(Debug, Clone)]
pub enum FormMessage {
    /// 1 行の文字・数・選択肢・パス
    Text(usize, String),
    /// 複数行の文字
    Edit(usize, text_editor::Action),
    Toggle(usize, bool),
    /// 「参照…」
    Browse(usize),
    Browsed(usize, Option<PathBuf>),
    /// 既定値に戻す（設定だけ）
    Reset,
    Submit,
    Cancel,
}

/// 欄の今の値
#[derive(Debug)]
pub enum FieldValue {
    Text(String),
    Lines(text_editor::Content),
    Flag(bool),
}

/// 決定したときにすること
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    /// プラグイン（id）の設定に残す
    Settings(String),
    /// 操作（`Catalog::commands` の位置）に渡す
    Command(usize),
}

/// 出しているフォーム
#[derive(Debug)]
pub struct Form {
    pub title: String,
    pub description: String,
    pub submit: String,
    pub fields: Vec<(FieldDef, FieldValue)>,
    pub purpose: Purpose,
    pub error: Option<String>,
}

fn value_of(field: &FieldDef, value: &Value) -> FieldValue {
    match field.kind {
        FieldKind::Boolean => FieldValue::Flag(value.as_bool().unwrap_or(false)),
        FieldKind::Multiline => FieldValue::Lines(text_editor::Content::with_text(
            value.as_str().unwrap_or_default(),
        )),
        _ => FieldValue::Text(match value {
            Value::String(text) => text.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        }),
    }
}

impl Form {
    fn new(fields: Vec<FieldDef>, values: &Map<String, Value>, purpose: Purpose) -> Self {
        Self {
            title: String::new(),
            description: String::new(),
            submit: "OK".to_owned(),
            fields: fields
                .into_iter()
                .map(|field| {
                    let value = value_of(&field, values.get(&field.key).unwrap_or(&Value::Null));
                    (field, value)
                })
                .collect(),
            purpose,
            error: None,
        }
    }

    /// スクリプトが渡したフォームの JSON を読む。**渡せる先は同じプラグインの操作だけ**
    pub fn parse(json: &str, plugin: usize, catalog: &Catalog) -> Result<Self, String> {
        #[derive(serde::Deserialize)]
        struct Spec {
            #[serde(default)]
            title: String,
            #[serde(default)]
            description: String,
            #[serde(default)]
            submit: String,
            command: String,
            fields: Vec<FieldDef>,
        }
        let spec: Spec = serde_json::from_str(json)
            .map_err(|error| format!("showForm の内容を解釈できません（{error}）"))?;
        let command = catalog
            .commands_of(plugin)
            .find(|(_, command)| command.id == spec.command)
            .map(|(at, _)| at)
            .ok_or_else(|| {
                format!(
                    "フォームの操作 {} がこのプラグインにありません",
                    spec.command
                )
            })?;
        let (fields, problems) = field::check(&spec.fields);
        if let Some(problem) = problems.into_iter().next() {
            return Err(problem);
        }
        let values = field::resolve(&fields, None);
        let mut form = Self::new(fields, &values, Purpose::Command(command));
        form.title = spec.title;
        form.description = spec.description;
        if !spec.submit.trim().is_empty() {
            form.submit = spec.submit;
        }
        Ok(form)
    }

    /// 今の値。数として読めない欄があれば理由
    fn values(&self) -> Result<Map<String, Value>, String> {
        self.fields
            .iter()
            .map(|(field, value)| {
                let value = match value {
                    FieldValue::Flag(on) => Value::Bool(*on),
                    FieldValue::Lines(content) => {
                        Value::from(content.text().trim_end_matches(['\r', '\n']))
                    }
                    FieldValue::Text(text) if field.kind == FieldKind::Number => {
                        serde_json::from_str::<serde_json::Number>(text.trim())
                            .map(Value::Number)
                            .map_err(|_| format!("「{}」には数値を入力してください", field.title))?
                    }
                    FieldValue::Text(text) => Value::from(text.as_str()),
                };
                Ok((field.key.clone(), value))
            })
            .collect()
    }
}

impl App {
    /// プラグインの設定の値（既定値に保存したものを重ねたもの。JSON の字）
    pub(super) fn plugin_settings_json(&self, plugin: usize) -> String {
        let Some(plugin) = self.plugins.catalog.plugins.get(plugin) else {
            return "{}".to_owned();
        };
        Value::Object(field::resolve(
            &plugin.settings,
            self.settings.plugin_settings.get(&plugin.manifest.id),
        ))
        .to_string()
    }

    /// 設定のフォームを出す
    pub(super) fn open_plugin_settings(&mut self, index: usize) {
        self.open_menu = None;
        let Some(plugin) = self.plugins.catalog.plugins.get(index) else {
            return;
        };
        let id = plugin.manifest.id.clone();
        let values = field::resolve(&plugin.settings, self.settings.plugin_settings.get(&id));
        let mut form = Form::new(plugin.settings.clone(), &values, Purpose::Settings(id));
        form.title = format!("{} の設定", plugin.manifest.name);
        form.submit = "保存".to_owned();
        self.plugin_form = Some(form);
    }

    /// 欄の操作を受ける
    pub(super) fn plugin_form_message(&mut self, message: FormMessage) -> Task<Message> {
        // **選び終えたら、フォームが閉じていても「選んでいる最中」は解く**
        if matches!(message, FormMessage::Browsed(..)) {
            self.picking = false;
        }
        let Some(form) = &mut self.plugin_form else {
            return Task::none();
        };
        form.error = None;
        match message {
            FormMessage::Text(at, value) => match form.fields.get_mut(at) {
                Some((_, FieldValue::Text(text))) => *text = value,
                // 複数行の欄を丸ごと入れ替える（試験の操作口から）
                Some((_, FieldValue::Lines(content))) => {
                    *content = text_editor::Content::with_text(&value);
                }
                _ => {}
            },
            FormMessage::Edit(at, action) => {
                if let Some((_, FieldValue::Lines(content))) = form.fields.get_mut(at) {
                    content.perform(action);
                }
            }
            FormMessage::Toggle(at, on) => {
                if let Some((_, FieldValue::Flag(flag))) = form.fields.get_mut(at) {
                    *flag = on;
                }
            }
            FormMessage::Browse(at) => return self.browse_for_form(at),
            FormMessage::Browsed(at, path) => {
                if let (Some((_, FieldValue::Text(text))), Some(path)) =
                    (form.fields.get_mut(at), path)
                {
                    *text = path.display().to_string();
                }
            }
            FormMessage::Reset => {
                for (field, value) in &mut form.fields {
                    *value = value_of(field, &field.default_value());
                }
            }
            FormMessage::Cancel => {
                self.plugin_form = None;
                return self.focus_editor_now();
            }
            FormMessage::Submit => match form.values() {
                Ok(values) => return self.submit_form(values),
                Err(error) => form.error = Some(error),
            },
        }
        Task::none()
    }

    /// 「参照…」。ファイルかフォルダーを選ぶ
    fn browse_for_form(&mut self, at: usize) -> Task<Message> {
        let Some((field, FieldValue::Text(current))) = self
            .plugin_form
            .as_ref()
            .and_then(|form| form.fields.get(at))
        else {
            return Task::none();
        };
        if self.picking {
            return Task::none();
        }
        let current = PathBuf::from(current.trim());
        let extensions: Vec<&str> = field.extensions.iter().map(String::as_str).collect();
        let picker = match field.kind {
            FieldKind::Folder => picker::Picker::folder(),
            FieldKind::SaveFile => picker::Picker::save(
                &field.title,
                extensions.first().copied().unwrap_or("*"),
                current
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            ),
            _ => picker::Picker::open_kind(&field.title, &extensions),
        };
        // 今の値のフォルダーから。無ければ文書のフォルダーから
        let directory = current
            .parent()
            .filter(|parent| parent.is_dir())
            .or_else(|| self.meta.path.as_ref()?.parent())
            .map(PathBuf::from);
        self.ask(picker.in_directory(directory))
            .map(move |path| Message::Plugin(PluginMessage::Form(FormMessage::Browsed(at, path))))
    }

    /// 決めた値を、設定に残すか操作に渡す
    fn submit_form(&mut self, values: Map<String, Value>) -> Task<Message> {
        let Some(form) = self.plugin_form.take() else {
            return Task::none();
        };
        match form.purpose {
            Purpose::Command(command) => {
                self.run_plugin_command_with(command, Some(Value::Object(values).to_string()))
            }
            Purpose::Settings(id) => {
                let fields: Vec<FieldDef> =
                    form.fields.into_iter().map(|(field, _)| field).collect();
                let changed = field::changed(&fields, &values);
                if changed.is_empty() {
                    self.settings.plugin_settings.remove(&id);
                } else {
                    self.settings.plugin_settings.insert(id, changed);
                }
                self.touch_settings();
                // 図を描くプラグインは設定を使うので、描き直させる
                self.install_code_blocks();
                self.notice = Some(notice::Notice::plain("プラグインの設定を保存しました"));
                self.focus_editor_now()
            }
        }
    }

    /// フォーム（本文の上に浮かべる）
    pub(super) fn plugin_form_view<'a>(&'a self, form: &'a Form) -> Element<'a, Message> {
        let send = |message| Message::Plugin(PluginMessage::Form(message));
        let mut fields = column![].spacing(10);
        for (at, (field, value)) in form.fields.iter().enumerate() {
            let input: Element<'a, Message> = match value {
                FieldValue::Flag(on) => fluent::checkbox(*on)
                    .label(field.title.as_str())
                    .text_size(12)
                    .on_toggle(move |on| send(FormMessage::Toggle(at, on)))
                    .into(),
                FieldValue::Lines(content) => text_editor(content)
                    .height(Length::Fixed(120.0))
                    .size(12)
                    .on_action(move |action| send(FormMessage::Edit(at, action)))
                    .into(),
                FieldValue::Text(value) if field.kind == FieldKind::Select => fluent::pick_list(
                    field.options.as_slice(),
                    Some(value.clone()),
                    move |picked: String| send(FormMessage::Text(at, picked)),
                )
                .text_size(12)
                .into(),
                FieldValue::Text(value) => {
                    let input = fluent::text_input("", value)
                        .on_input(move |value| send(FormMessage::Text(at, value)))
                        .on_submit(send(FormMessage::Submit))
                        .size(12)
                        .width(Length::Fill);
                    if matches!(
                        field.kind,
                        FieldKind::File | FieldKind::SaveFile | FieldKind::Folder
                    ) {
                        row![
                            input,
                            button(text("参照…").size(12))
                                .padding([4, 10])
                                .style(fluent::standard)
                                .on_press(send(FormMessage::Browse(at)))
                        ]
                        .spacing(6)
                        .align_y(iced::Alignment::Center)
                        .into()
                    } else {
                        input.into()
                    }
                }
            };
            let mut block = column![].spacing(3);
            if field.kind != FieldKind::Boolean {
                block = block.push(text(field.title.as_str()).size(12));
            }
            block = block.push(input);
            if !field.description.is_empty() {
                block = block.push(text(field.description.as_str()).size(11));
            }
            fields = fields.push(block);
        }
        let mut body = column![text(form.title.as_str()).size(13)].spacing(8);
        if !form.description.is_empty() {
            body = body.push(text(form.description.as_str()).size(12));
        }
        body = body.push(
            container(fluent::scrollable(
                container(fields).padding(iced::Padding::ZERO.right(14)),
            ))
            .max_height(360.0),
        );
        if let Some(error) = &form.error {
            body = body.push(text(error.as_str()).size(12));
        }
        let mut buttons: Vec<Element<'a, Message>> = vec![
            button(text(form.submit.as_str()).size(12))
                .padding([4, 14])
                .style(fluent::accent)
                .on_press(send(FormMessage::Submit))
                .into(),
            button(text("キャンセル").size(12))
                .padding([4, 10])
                .style(fluent::standard)
                .on_press(send(FormMessage::Cancel))
                .into(),
        ];
        if matches!(form.purpose, Purpose::Settings(_)) {
            buttons.push(
                button(text("既定値に戻す").size(12))
                    .padding([4, 10])
                    .style(fluent::standard)
                    .on_press(send(FormMessage::Reset))
                    .into(),
            );
        }
        body = body.push(fluent::dialog_buttons(buttons).spacing(8));
        container(body).width(Length::Fixed(560.0)).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::plugin_script::Reveal;
    use crate::app::plugins::Plugins;
    use mdview_core::plugin as def;

    /// 付属のプラグインをすべて有効にしたアプリ
    fn app() -> App {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/plugins");
        let enabled = def::load_dir(&dir).off;
        let switches = def::Switches {
            enabled: enabled.iter().map(|(m, _)| m.id.clone()).collect(),
            disabled: Vec::new(),
        };
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        app.plugins = Plugins::from_catalog(def::load_dir_switched(&dir, &switches), None);
        app
    }

    fn plugin_at(app: &App, id: &str) -> usize {
        let plugins = &app.plugins.catalog.plugins;
        plugins.iter().position(|p| p.manifest.id == id).unwrap()
    }

    fn field_at(app: &App, key: &str) -> usize {
        let form = app.plugin_form.as_ref().unwrap();
        form.fields.iter().position(|(f, _)| f.key == key).unwrap()
    }

    fn send(app: &mut App, message: FormMessage) {
        let _ = app.update(Message::Plugin(PluginMessage::Form(message)));
    }

    /// 設定は、既定と違う値だけを残す。数でないものは保存せずに理由を出し、既定値に戻すと設定から消える
    #[test]
    fn plugin_settings_keep_only_changes() {
        // 設定を保存すると、コードブロックの登録を入れ直す
        let _lock = crate::app::plugins::tests::registry_lock();
        let mut app = app();
        let id = "tools.proofread";
        let index = plugin_at(&app, id);
        let _ = app.update(Message::Plugin(PluginMessage::OpenSettings(index)));
        let length = field_at(&app, "maxLength");
        send(&mut app, FormMessage::Text(length, "長い".to_owned()));
        send(&mut app, FormMessage::Submit);
        assert!(app.plugin_form.as_ref().unwrap().error.is_some());
        assert!(app.settings.plugin_settings.is_empty());

        send(&mut app, FormMessage::Text(length, "60".to_owned()));
        let grammar = field_at(&app, "grammar");
        send(&mut app, FormMessage::Toggle(grammar, false));
        send(&mut app, FormMessage::Submit);
        assert!(app.plugin_form.is_none());
        let saved = &app.settings.plugin_settings[id];
        assert_eq!(
            Value::Object(saved.clone()),
            serde_json::json!({ "maxLength": 60, "grammar": false })
        );
        let passed: Value = serde_json::from_str(&app.plugin_settings_json(index)).unwrap();
        assert_eq!(passed["maxLength"], 60);
        assert_eq!(passed["maxCommas"], 4, "ほかは既定値を渡す");

        let _ = app.update(Message::Plugin(PluginMessage::OpenSettings(index)));
        send(&mut app, FormMessage::Reset);
        send(&mut app, FormMessage::Submit);
        assert!(!app.settings.plugin_settings.contains_key(id));
    }

    /// フォームの値は同じプラグインの操作にだけ渡せる
    #[test]
    fn forms_only_reach_their_own_plugin() {
        let app = app();
        let index = plugin_at(&app, "tools.table-calc");
        let json = |command: &str| {
            serde_json::json!({
                "title": "T",
                "command": command,
                "fields": [{ "key": "a", "title": "A", "default": "x" }]
            })
            .to_string()
        };
        let catalog = &app.plugins.catalog;
        let form = Form::parse(&json("tools.table-calc.total"), index, catalog).unwrap();
        assert_eq!(form.values().unwrap()["a"], "x");
        assert!(Form::parse(&json("tools.redact.mask"), index, catalog).is_err());
    }

    /// 行への移動: 桁と長さは UTF-16 の単位。範囲の外は文書の中に収める
    #[test]
    fn links_move_the_caret() {
        let mut app = app();
        app.replace_document(
            "あ\n😀いう\n".to_owned(),
            crate::app::file::DocumentMeta::untitled(),
        );
        let reveal = |app: &mut App, line, column, length| {
            let _ = app.update(Message::Plugin(PluginMessage::Reveal(Reveal {
                line,
                column,
                length,
                path: None,
            })));
        };
        reveal(&mut app, 2, Some(3), 1);
        let at = "あ\n😀".len();
        assert_eq!(app.selected(), Some(at..at + "い".len()));
        reveal(&mut app, 99, Some(99), 99);
        assert_eq!(app.selected(), None);
    }
}

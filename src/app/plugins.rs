//! プラグイン（段 1: 宣言だけで足すもの）。
//!
//! 定義（`plugin.json`）の読み取りと検査は土台（`mdview_core::plugin`）が行う。ここでは読めたものを画面に出す。
//!
//! - **操作**: プラグインのメニューに並び、コマンドパレットからも引ける（パレットはメニューから一覧を作る）
//! - **打鍵**: 組み込みの割り当てが勝つ。重なったものは使わず、問題として知らせる
//! - **配色**: 設定の「配色」の一覧に出る（設定ファイルには書かない。自分の配色に同じ名前があればそちらが勝つ）
//! - **スニペット**: 設定のスニペットの後ろに足す（略語で広げる・一覧から選ぶ。設定ファイルには書かない）
//!
//! 読めなかったものは捨て、理由を「プラグイン › 読み込みの問題を見る」で出す。
//!
//! # スクリプト（段 2）
//!
//! `snippet` の無い操作は `main` のスクリプト（JavaScript）が受け持つ（`plugin_script`）。
//! **初めて動かす前に、許可を聞く**（スクリプト・許可が変われば聞き直す）。許したものは設定の `plugins_trusted` に残る。

use std::path::PathBuf;
use std::sync::Arc;

use iced::widget::{button, column, container, row, text};
use iced::{Element, Length, Task};

use super::fluent;
use super::plugin_process::ProcessSpec;
use super::plugin_script::{self, Effect, Outcome};

use super::keymap::{Chord, Keymap};
use super::menu::Item;
use super::{notice, App};
use crate::edit::snippet::Snippet;
use crate::io::palette::CustomPalette;
use crate::render::Message;
use mdview_core::plugin::{self as def, Action, Catalog};

/// プラグインのメニューの操作
#[derive(Debug, Clone)]
pub enum PluginMessage {
    /// 操作を動かす（`Catalog::commands` の位置）
    Run(usize),
    /// 置き場のフォルダを開く（無ければ作る）
    OpenFolder,
    /// 読み込み直す
    Reload,
    /// 読み込みの問題を見る
    ShowProblems,
    /// スクリプトのログを見る
    ShowLog,
    /// スクリプトを動かしてよいかの答え
    Answer(bool),
    /// 操作を動かさずに、スクリプトを許すかを聞く（コードブロックを描くため。プラグインの位置）
    Trust(usize),
    /// パネルを閉じる
    ClosePanel,
    /// 裏の糸で読み終えた（`announce` なら件数を知らせる。読み込み直したとき）
    Loaded {
        plugins: Arc<Plugins>,
        announce: bool,
    },
    /// スクリプトが終わった
    Finished {
        command: usize,
        stamp: Stamp,
        outcome: Arc<Outcome>,
    },
}

/// 動かし始めたときの文書の印（**終わるまでに変わっていたら、変更を当てない**）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    length: usize,
    caret: usize,
    selection: Option<std::ops::Range<usize>>,
    multi: bool,
}

/// スクリプトを動かしてよいかを聞いている最中
#[derive(Debug, Clone)]
pub struct PluginConfirm {
    /// 許したら動かす操作（許すだけのときは `None`。コードブロックを描くため）
    pub command: Option<usize>,
    /// 許したら覚える鍵（`<id>@<指紋>`）
    pub key: String,
    pub source: String,
    pub plugin: String,
    pub permissions: Vec<String>,
    /// 別のプロセスで動かすなら起こし方（段 4）
    pub process: Option<ProcessSpec>,
}

/// スクリプトが出したパネル（段 3。**決まった部品だけを並べる**。任意の描画はさせない）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panel {
    pub title: String,
    pub items: Vec<PanelItem>,
}

/// パネルの部品
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelItem {
    Text(String),
    /// 押すと同じプラグインの操作を動かす（`Catalog::commands` の位置）
    Button {
        label: String,
        command: usize,
    },
    Separator,
}

/// パネルに並べる部品の数の上限
const PANEL_MAX: usize = 100;

/// スクリプトが渡したパネルの JSON を読む。**ボタンは同じプラグインの操作だけ**を指せる
fn parse_panel(json: &str, plugin: usize, catalog: &Catalog) -> Result<Panel, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|_| "showPanel の中身を読めません".to_owned())?;
    let title = value["title"].as_str().unwrap_or("").trim().to_owned();
    let Some(list) = value["items"].as_array() else {
        return Err("showPanel には items（部品の並び）を渡します".to_owned());
    };
    let mut items = Vec::new();
    for item in list.iter().take(PANEL_MAX) {
        let text_of = |key: &str| item[key].as_str().unwrap_or("").to_owned();
        match item["type"].as_str().unwrap_or("text") {
            "text" => items.push(PanelItem::Text(text_of("text"))),
            "separator" => items.push(PanelItem::Separator),
            "button" => {
                let id = text_of("command");
                let command = catalog
                    .commands_of(plugin)
                    .find(|(_, command)| command.id == id)
                    .map(|(at, _)| at)
                    .ok_or_else(|| format!("ボタンの操作 {id} がこのプラグインにありません"))?;
                items.push(PanelItem::Button {
                    label: text_of("label"),
                    command,
                });
            }
            other => {
                return Err(format!(
                    "パネルの部品 {other} は使えません（text・button・separator）"
                ))
            }
        }
    }
    Ok(Panel { title, items })
}

/// 読んだスクリプト
#[derive(Debug, Clone)]
pub struct ScriptInfo {
    /// 許可を覚える鍵（`<id>@<指紋>`）
    pub key: String,
    pub source: String,
    /// 知っている許可だけ
    pub permissions: Vec<String>,
    pub file_name: String,
    /// 別のプロセスで動かすなら起こし方（段 4）
    pub process: Option<ProcessSpec>,
}

/// 知っている許可だけ
fn known_permissions(plugin: &def::Plugin) -> Vec<String> {
    plugin
        .manifest
        .permissions
        .iter()
        .filter(|p| def::PERMISSIONS.contains(&p.as_str()))
        .cloned()
        .collect()
}

/// 別のプロセスの起こし方を読む。**指紋は起こし方と、フォルダの中のプログラムの中身から作る**（変われば聞き直す）
fn read_process(plugin: &def::Plugin, process: &def::Process) -> Result<ScriptInfo, String> {
    let permissions = known_permissions(plugin);
    let (program, mut material) = match &process.program {
        def::Program::Bundled(path) => (
            path.display().to_string(),
            std::fs::read(path)
                .map_err(|error| format!("{} を読めません（{error}）", path.display()))?,
        ),
        def::Program::OnPath(name) => (name.clone(), Vec::new()),
    };
    let spec = ProcessSpec {
        program,
        args: process.args.clone(),
        dir: plugin.dir.clone(),
    };
    // **引数がフォルダの中のファイルを指していれば、その中身も混ぜる**（`dotnet Plugin.dll` の dll・`node main.js` の js。
    // 中身を差し替えたら聞き直す）
    for arg in &process.args {
        let relative = std::path::Path::new(arg);
        let inside = !relative.is_absolute()
            && relative
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)));
        let path = plugin.dir.join(relative);
        if inside && path.is_file() {
            if let Ok(bytes) = std::fs::read(&path) {
                material.extend_from_slice(b"\0file\0");
                material.extend_from_slice(&bytes);
            }
        }
    }
    material.extend_from_slice(b"\0process\0");
    material.extend_from_slice(spec.label().as_bytes());
    Ok(ScriptInfo {
        key: format!(
            "{}@{}",
            plugin.manifest.id,
            plugin_script::fingerprint(&material, &permissions)
        ),
        source: String::new(),
        permissions,
        file_name: spec.label(),
        process: Some(spec),
    })
}

/// プラグインのスクリプトを読む（UTF-8。先頭の BOM は許す）。**知らない許可は落とす**（処理系も使わせない）。
/// 別のプロセスで動くものは起こし方を読む
pub fn read_script(plugin: &def::Plugin) -> Result<ScriptInfo, String> {
    if plugin.script.is_none() {
        if let Some(process) = &plugin.process {
            return read_process(plugin, process);
        }
    }
    let path = plugin
        .script
        .as_ref()
        .ok_or_else(|| format!("{} にはスクリプトがありません", plugin.manifest.id))?;
    let bytes = std::fs::read(path)
        .map_err(|error| format!("{} を読めません（{error}）", path.display()))?;
    let bytes = bytes
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or(&bytes)
        .to_vec();
    let source = String::from_utf8(bytes)
        .map_err(|_| format!("{} は UTF-8 で書いてください", path.display()))?;
    let permissions: Vec<String> = plugin
        .manifest
        .permissions
        .iter()
        .filter(|p| def::PERMISSIONS.contains(&p.as_str()))
        .cloned()
        .collect();
    Ok(ScriptInfo {
        key: format!(
            "{}@{}",
            plugin.manifest.id,
            plugin_script::fingerprint(source.as_bytes(), &permissions)
        ),
        source,
        permissions,
        file_name: path.display().to_string(),
        process: None,
    })
}

/// 許可の名前を画面の言葉にする
fn permission_label(permission: &str) -> &'static str {
    match permission {
        plugin_script::READ => "文書を読む",
        plugin_script::WRITE => "文書を書き換える",
        _ => "（知らない許可。使えません）",
    }
}

/// 読み込んだプラグイン
#[derive(Debug, Clone, Default)]
pub struct Plugins {
    pub catalog: Catalog,
    /// 打鍵 → 操作の位置（書き方の読めたもの・ほかのプラグインと重ならないもの）
    chords: Vec<(Chord, usize)>,
    /// 打鍵の書き方の問題（土台の検査の後で見つかったもの）
    key_problems: Vec<String>,
    /// 置き場（取れなければ `None`）
    pub dir: Option<PathBuf>,
    /// コードブロックを描くスクリプト（プラグインの位置ごと。**裏の糸で読んでおく**）
    scripts: Vec<Option<Result<ScriptInfo, String>>>,
    /// コードブロックを描くのに、許可がまだ要るプラグイン（位置）
    untrusted: Vec<usize>,
}

impl Plugins {
    /// 置き場から読む（コードブロックを描くスクリプトも読む）
    pub fn load() -> Self {
        let dir = crate::io::settings::plugins_dir();
        let catalog = dir.as_deref().map(def::load_dir).unwrap_or_default();
        let mut plugins = Self::from_catalog(catalog, dir);
        plugins.read_block_scripts();
        plugins
    }

    /// コードブロックを描くプラグインのスクリプトを読む
    fn read_block_scripts(&mut self) {
        self.scripts = (0..self.catalog.plugins.len())
            .map(|index| {
                self.catalog
                    .code_blocks
                    .iter()
                    .any(|block| block.plugin == index)
                    .then(|| read_script(&self.catalog.plugins[index]))
            })
            .collect();
    }

    /// 読めたものから作る（打鍵の書き方をここで読む）
    pub fn from_catalog(catalog: Catalog, dir: Option<PathBuf>) -> Self {
        let mut chords: Vec<(Chord, usize)> = Vec::new();
        let mut key_problems = Vec::new();
        for binding in &catalog.bindings {
            let owner = &catalog.commands[binding.command];
            let source = &catalog.plugins[owner.plugin].manifest.id;
            let Some(chord) = Chord::parse(&binding.key) else {
                key_problems.push(format!(
                    "{source}: 打鍵「{}」の書き方が読めません（Ctrl+Alt+S のように書きます）",
                    binding.key
                ));
                continue;
            };
            if !chord.is_shortcut_candidate() {
                key_problems.push(format!(
                    "{source}: 打鍵「{}」は文字の入力になるので割り当てられません（Ctrl・Alt・F キーと組み合わせます）",
                    binding.key
                ));
                continue;
            }
            if let Some((_, other)) = chords.iter().find(|(c, _)| *c == chord) {
                key_problems.push(format!(
                    "{source}: 打鍵「{}」は {} が先に使っています",
                    binding.key, catalog.commands[*other].id
                ));
                continue;
            }
            chords.push((chord, binding.command));
        }
        Self {
            catalog,
            chords,
            key_problems,
            dir,
            scripts: Vec::new(),
            untrusted: Vec::new(),
        }
    }

    /// 打鍵に割り当たっている操作。**組み込みの割り当てに重なるものは引かない**（組み込みが勝つ）
    pub fn lookup(&self, keymap: &Keymap, chord: &Chord) -> Option<usize> {
        if keymap.lookup(chord).is_some() {
            return None;
        }
        self.chords
            .iter()
            .find(|(c, _)| c == chord)
            .map(|(_, command)| *command)
    }

    /// メニューに併記する打鍵（組み込みに負けているものは出さない）
    pub fn accel(&self, keymap: &Keymap, command: usize) -> String {
        self.chords
            .iter()
            .find(|(chord, c)| *c == command && keymap.lookup(chord).is_none())
            .map(|(chord, _)| chord.label())
            .unwrap_or_default()
    }

    /// 読み込みの問題（いまの割り当てで組み込みに負けている打鍵も含む）
    pub fn problems(&self, keymap: &Keymap) -> Vec<String> {
        let mut out: Vec<String> = self
            .catalog
            .problems
            .iter()
            .map(ToString::to_string)
            .collect();
        out.extend(self.key_problems.iter().cloned());
        for (chord, command) in &self.chords {
            if let Some(builtin) = keymap.lookup(chord) {
                let owner = &self.catalog.commands[*command];
                out.push(format!(
                    "{}: 打鍵「{}」は組み込みの「{}」に割り当たっているので使いません",
                    self.catalog.plugins[owner.plugin].manifest.id,
                    chord.label(),
                    builtin.label()
                ));
            }
        }
        out
    }

    /// プラグインの配色
    pub fn palettes(&self) -> &[CustomPalette] {
        &self.catalog.palettes
    }

    /// プラグインのスニペット
    pub fn snippets(&self) -> &[Snippet] {
        &self.catalog.snippets
    }

    /// プラグインのメニューの中身。`enabled` が偽なら操作は押せない（出力中・読み取り専用）
    pub fn menu_items(&self, keymap: &Keymap, enabled: bool) -> Vec<Item> {
        let mut out = Vec::new();
        for (index, plugin) in self.catalog.plugins.iter().enumerate() {
            let mut commands = self.catalog.commands_of(index).peekable();
            if commands.peek().is_none() {
                continue;
            }
            out.push(Item::Heading(plugin.manifest.name.clone()));
            for (at, command) in commands {
                out.push(Item::Action {
                    label: command.title.clone(),
                    accel: self.accel(keymap, at),
                    message: Message::Plugin(PluginMessage::Run(at)),
                    enabled,
                    checked: false,
                    indent: false,
                    access: None,
                });
            }
        }
        if out.is_empty() {
            out.push(Item::Heading(if self.catalog.plugins.is_empty() {
                "プラグインはありません".to_owned()
            } else {
                "操作を足すプラグインはありません".to_owned()
            }));
        }
        out.push(Item::Separator);
        let plain = |label: &str, message: PluginMessage, access: char| Item::Action {
            label: label.to_owned(),
            accel: String::new(),
            message: Message::Plugin(message),
            enabled: true,
            checked: false,
            indent: false,
            access: Some(access),
        };
        out.push(plain(
            "プラグインのフォルダーを開く",
            PluginMessage::OpenFolder,
            'O',
        ));
        out.push(plain(
            "プラグインを読み込み直す",
            PluginMessage::Reload,
            'R',
        ));
        // コードブロックを描くのに許可が要るもの（操作を動かさずに許す）
        for index in &self.untrusted {
            let name = &self.catalog.plugins[*index].manifest.name;
            out.push(Item::Action {
                label: format!("「{name}」のスクリプトを許可する…"),
                accel: String::new(),
                message: Message::Plugin(PluginMessage::Trust(*index)),
                enabled: true,
                checked: false,
                indent: false,
                access: None,
            });
        }
        out.push(plain("スクリプトのログを見る", PluginMessage::ShowLog, 'L'));
        let count = self.problems(keymap).len();
        if count > 0 {
            out.push(plain(
                &format!("読み込みの問題を見る（{count} 件）"),
                PluginMessage::ShowProblems,
                'E',
            ));
        }
        out
    }
}

/// 置き場を裏の糸で読み、読み終えたら `Loaded` を流す。
///
/// **画面の糸では読まない。** フォルダを数え、定義を読んで検査するので、プラグインの数だけ時間が掛かる
/// （ネットワークのフォルダならなおさら）。起動を遅らせないため
pub fn load_later(announce: bool) -> Task<Message> {
    let (reply, answer) = iced::futures::channel::oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("plugin-load".to_owned())
        .spawn(move || {
            let _ = reply.send(Plugins::load());
        });
    if spawned.is_err() {
        return Task::none();
    }
    Task::perform(
        async move { answer.await.unwrap_or_default() },
        move |plugins| {
            Message::Plugin(PluginMessage::Loaded {
                plugins: Arc::new(plugins),
                announce,
            })
        },
    )
}

impl App {
    /// プラグインのメニューの操作
    pub(super) fn plugin_message(&mut self, message: PluginMessage) -> Task<Message> {
        match message {
            PluginMessage::Run(index) => return self.run_plugin_command(index),
            PluginMessage::OpenFolder => {
                let Some(dir) = self.plugins.dir.clone() else {
                    self.notice = Some(notice::Notice::plain(
                        "プラグインの置き場が決められません（設定のフォルダが取れません）",
                    ));
                    return Task::none();
                };
                if let Err(error) = std::fs::create_dir_all(&dir) {
                    self.notice = Some(notice::Notice::plain(format!(
                        "プラグインのフォルダーを作れません（{error}）"
                    )));
                    return Task::none();
                }
                if let Err(error) = self.launch_external(&dir.display().to_string()) {
                    self.notice = Some(notice::Notice::plain(format!(
                        "プラグインのフォルダーを開けません（{error}）"
                    )));
                }
            }
            PluginMessage::Reload => return load_later(true),
            PluginMessage::Loaded { plugins, announce } => {
                // 読み込み直しても、動いているスクリプトの処理系は鍵（中身の指紋）で見分けるので捨てなくてよい
                self.plugins = Arc::unwrap_or_clone(plugins);
                self.install_code_blocks();
                let count = self.plugins.catalog.plugins.len();
                let problems = self.plugins.problems(&self.keymap).len();
                if announce {
                    self.notice = Some(notice::Notice::plain(if problems == 0 {
                        format!("プラグインを読み込み直しました（{count} 個）")
                    } else {
                        format!(
                            "プラグインを読み込み直しました（{count} 個。問題 {problems} 件は「プラグイン › 読み込みの問題を見る」）"
                        )
                    }));
                } else if problems > 0 && self.notice.is_none() {
                    // 起動時は問題があるときだけ（ほかの知らせを上書きしない）
                    self.notice = Some(notice::Notice::plain(format!(
                        "プラグインの読み込みで問題が {problems} 件ありました（「プラグイン › 読み込みの問題を見る」）"
                    )));
                }
            }
            PluginMessage::ShowProblems => {
                let problems = self.plugins.problems(&self.keymap);
                self.notice = Some(notice::Notice::plain(if problems.is_empty() {
                    "プラグインの読み込みに問題はありません".to_owned()
                } else {
                    format!("プラグインの読み込みの問題:\n{}", problems.join("\n"))
                }));
            }
            PluginMessage::ShowLog => {
                // **新しいものを 20 行まで**（知らせの欄に収める）
                let start = self.plugin_logs.len().saturating_sub(20);
                self.notice = Some(notice::Notice::plain(if self.plugin_logs.is_empty() {
                    "スクリプトのログはありません".to_owned()
                } else {
                    format!(
                        "スクリプトのログ:\n{}",
                        self.plugin_logs[start..].join("\n")
                    )
                }));
            }
            PluginMessage::Answer(allowed) => return self.answer_plugin_confirm(allowed),
            PluginMessage::ClosePanel => {
                self.plugin_panel = None;
                return self.focus_editor_now();
            }
            PluginMessage::Trust(index) => {
                let Some(plugin) = self.plugins.catalog.plugins.get(index) else {
                    return Task::none();
                };
                match read_script(plugin) {
                    Ok(info) => {
                        self.open_menu = None;
                        self.plugin_confirm = Some(PluginConfirm {
                            command: None,
                            key: info.key,
                            source: info.source,
                            plugin: plugin.manifest.name.clone(),
                            permissions: info.permissions,
                            process: info.process,
                        });
                    }
                    Err(error) => self.notice = Some(notice::Notice::plain(error)),
                }
            }
            PluginMessage::Finished {
                command,
                stamp,
                outcome,
            } => self.script_finished(command, stamp, &outcome),
        }
        Task::none()
    }

    /// 操作を動かす
    pub(super) fn run_plugin_command(&mut self, index: usize) -> Task<Message> {
        let Some(command) = self.plugins.catalog.commands.get(index).cloned() else {
            return Task::none();
        };
        self.open_menu = None;
        match command.action {
            Action::Snippet(body) => {
                self.insert_snippet(
                    &Snippet {
                        name: command.title,
                        prefix: String::new(),
                        body,
                    },
                    None,
                );
            }
            Action::Script => return self.prepare_script(index),
        }
        self.focus_editor_now()
    }

    /// スクリプトを読み、許してあれば動かす。**許していなければ聞く**
    fn prepare_script(&mut self, index: usize) -> Task<Message> {
        let Some(command) = self.plugins.catalog.commands.get(index) else {
            return Task::none();
        };
        let plugin = &self.plugins.catalog.plugins[command.plugin];
        // **押すたびに読み直す**（書き換えたら許可を聞き直す）
        let info = match read_script(plugin) {
            Ok(info) => info,
            Err(error) => {
                self.notice = Some(notice::Notice::plain(error));
                return Task::none();
            }
        };
        if !self.settings.plugins_trusted.contains(&info.key) {
            self.plugin_confirm = Some(PluginConfirm {
                command: Some(index),
                key: info.key,
                source: info.source,
                plugin: plugin.manifest.name.clone(),
                permissions: info.permissions,
                process: info.process,
            });
            return Task::none();
        }
        self.start_script(index, info.key, info.source, info.permissions, info.process)
    }

    /// スクリプトを動かす糸を起こしておく（起こせなければ理由）
    fn ensure_host(&mut self) -> Result<plugin_script::Host, String> {
        if self.plugin_host.is_none() {
            let host = plugin_script::Host::start()
                .map_err(|error| format!("スクリプトを動かす糸を起こせません（{error}）"))?;
            self.plugin_host = Some(host);
        }
        Ok(self.plugin_host.clone().expect("上で入れた"))
    }

    /// コードブロックを描く言語と関数を土台に挿す（読み込んだとき・許したとき）。
    ///
    /// **許していないプラグインの言語も挿す**（描かずに「許可すると描けます」と出す。コードのまま見せると、
    /// 描けるプラグインがあることに気づけない）。糸は、許したものがあるときだけ起こす
    pub(super) fn install_code_blocks(&mut self) {
        use mdview_core::embed::plugin as blocks;
        if self.plugins.catalog.code_blocks.is_empty() {
            self.plugins.untrusted.clear();
            blocks::clear();
            return;
        }
        let mut table: std::collections::HashMap<String, Result<ScriptInfo, String>> =
            std::collections::HashMap::new();
        let mut untrusted = Vec::new();
        for block in &self.plugins.catalog.code_blocks {
            let name = &self.plugins.catalog.plugins[block.plugin].manifest.name;
            let entry = match self.plugins.scripts.get(block.plugin).cloned().flatten() {
                Some(Ok(info)) if self.settings.plugins_trusted.contains(&info.key) => Ok(info),
                Some(Ok(_)) => {
                    if !untrusted.contains(&block.plugin) {
                        untrusted.push(block.plugin);
                    }
                    Err(format!(
                        "プラグイン「{name}」のスクリプトを許可すると描けます（プラグイン › 「{name}」のスクリプトを許可する…）"
                    ))
                }
                Some(Err(error)) => Err(error),
                None => Err(format!("プラグイン「{name}」のスクリプトを読めません")),
            };
            table.insert(block.language.clone(), entry);
        }
        self.plugins.untrusted = untrusted;
        let host = if table.values().any(Result::is_ok) {
            match self.ensure_host() {
                Ok(host) => Some(host),
                Err(error) => {
                    self.notice = Some(notice::Notice::plain(error));
                    None
                }
            }
        } else {
            None
        };
        let languages: Vec<String> = table.keys().cloned().collect();
        blocks::install(
            languages,
            std::sync::Arc::new(move |language: &str, code: &str| {
                let info = table.get(language).cloned().unwrap_or_else(|| {
                    Err(format!("言語 {language} を描くプラグインがありません"))
                })?;
                let host = host
                    .as_ref()
                    .ok_or_else(|| "スクリプトを動かす糸がありません".to_owned())?;
                let (reply, answer) = std::sync::mpsc::channel();
                host.submit(plugin_script::Job {
                    key: info.key,
                    source: info.source,
                    file_name: info.file_name,
                    permissions: info.permissions,
                    work: plugin_script::Work::Render {
                        language: language.to_owned(),
                        code: code.to_owned(),
                    },
                    snapshot: plugin_script::Snapshot::default(),
                    process: info.process,
                    reply: Box::new(move |outcome| {
                        let _ = reply.send(outcome);
                    }),
                })?;
                // **描画のワーカーで待つ**（画面の糸ではない）。止まらないスクリプトで待ち続けない
                let outcome = answer
                    .recv_timeout(std::time::Duration::from_secs(10))
                    .map_err(|_| "10 秒で描き終わりませんでした".to_owned())?;
                if let Some(error) = outcome.error {
                    return Err(error);
                }
                outcome
                    .value
                    .ok_or_else(|| "描く関数が SVG を返しませんでした".to_owned())
            }),
        );
    }

    /// 許すかの答え
    fn answer_plugin_confirm(&mut self, allowed: bool) -> Task<Message> {
        let Some(confirm) = self.plugin_confirm.take() else {
            return Task::none();
        };
        if !allowed {
            return self.focus_editor_now();
        }
        // 同じプラグインの前の許可は消す（中身が変わったもの）
        let prefix = format!("{}@", confirm.key.split('@').next().unwrap_or_default());
        self.settings
            .plugins_trusted
            .retain(|key| !key.starts_with(&prefix));
        self.settings.plugins_trusted.push(confirm.key.clone());
        self.touch_settings();
        // コードブロックを描けるようにする（スクリプトは読み直す。許したものと同じ中身なら描ける）
        self.plugins.read_block_scripts();
        self.install_code_blocks();
        let task = match confirm.command {
            Some(command) => self.start_script(
                command,
                confirm.key,
                confirm.source,
                confirm.permissions,
                confirm.process,
            ),
            None => Task::none(),
        };
        Task::batch([self.focus_editor_now(), task])
    }

    /// 文書の印
    fn plugin_stamp(&self) -> Stamp {
        Stamp {
            length: self.document.text().len_bytes(),
            caret: self.caret_byte(),
            selection: self.selected(),
            multi: self.is_multi(),
        }
    }

    /// 糸へ頼む
    fn start_script(
        &mut self,
        index: usize,
        key: String,
        source: String,
        permissions: Vec<String>,
        process: Option<ProcessSpec>,
    ) -> Task<Message> {
        if self.plugin_running {
            self.notice = Some(notice::Notice::plain(
                "前のスクリプトが終わるまで待ってください",
            ));
            return Task::none();
        }
        let Some(command) = self.plugins.catalog.commands.get(index).cloned() else {
            return Task::none();
        };
        let plugin = &self.plugins.catalog.plugins[command.plugin];
        let file_name = match &process {
            Some(spec) => spec.label(),
            None => plugin
                .script
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
        };
        if let Err(error) = self.ensure_host() {
            self.notice = Some(notice::Notice::plain(error));
            return Task::none();
        }
        // **読む許可が無ければ本文を写さない**
        let readable = permissions.iter().any(|p| p == plugin_script::READ);
        let snapshot = if readable {
            plugin_script::Snapshot {
                text: self.document.text().to_string(),
                selection: self
                    .selected()
                    .map(|range| self.document.text().byte_slice(range).to_string())
                    .unwrap_or_default(),
                path: self.meta.path.as_ref().map(|p| p.display().to_string()),
            }
        } else {
            plugin_script::Snapshot::default()
        };
        let (reply, answer) = iced::futures::channel::oneshot::channel();
        let job = plugin_script::Job {
            key,
            source,
            file_name,
            permissions,
            work: plugin_script::Work::Command(command.id.clone()),
            snapshot,
            process,
            reply: Box::new(move |outcome| {
                let _ = reply.send(outcome);
            }),
        };
        let submitted = self
            .plugin_host
            .as_ref()
            .map_or(Err(String::new()), |host| host.submit(job));
        if let Err(error) = submitted {
            // **次は糸を起こし直す**
            self.plugin_host = None;
            self.notice = Some(notice::Notice::plain(error));
            return Task::none();
        }
        self.plugin_running = true;
        let stamp = self.plugin_stamp();
        Task::perform(
            async move {
                answer.await.unwrap_or_else(|_| Outcome {
                    error: Some("スクリプトを動かす糸が止まりました".to_owned()),
                    ..Outcome::default()
                })
            },
            move |outcome| {
                Message::Plugin(PluginMessage::Finished {
                    command: index,
                    stamp: stamp.clone(),
                    outcome: Arc::new(outcome),
                })
            },
        )
    }

    /// 終わったスクリプトの変更を当てる
    fn script_finished(&mut self, index: usize, stamp: Stamp, outcome: &Outcome) {
        self.plugin_running = false;
        let Some(command) = self.plugins.catalog.commands.get(index).cloned() else {
            return;
        };
        let id = self.plugins.catalog.plugins[command.plugin]
            .manifest
            .id
            .clone();
        for line in &outcome.logs {
            self.plugin_logs.push(format!("[{id}] {line}"));
        }
        let over = self
            .plugin_logs
            .len()
            .saturating_sub(plugin_script::LOG_MAX * 5);
        self.plugin_logs.drain(..over);
        let mut messages: Vec<String> = outcome
            .effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Notify(text) => Some(text.clone()),
                _ => None,
            })
            .collect();
        // パネル（最後に出したもの）。読めなければ理由を知らせる
        if let Some(json) = outcome
            .effects
            .iter()
            .rev()
            .find_map(|effect| match effect {
                Effect::Panel(json) => Some(json),
                _ => None,
            })
        {
            match parse_panel(json, command.plugin, &self.plugins.catalog) {
                Ok(panel) => self.plugin_panel = Some(panel),
                Err(error) => messages.push(format!("「{}」: {error}", command.title)),
            }
        }
        let edits: Vec<&Effect> = outcome
            .effects
            .iter()
            .filter(|effect| !matches!(effect, Effect::Notify(_) | Effect::Panel(_)))
            .collect();
        if let Some(error) = &outcome.error {
            self.plugin_logs.push(format!("[{id}] [error] {error}"));
            messages.push(format!("「{}」が失敗しました: {error}", command.title));
        } else if !edits.is_empty() {
            if self.plugin_stamp() != stamp {
                messages.push(format!(
                    "「{}」の間に文書が変わったので、変更は当てませんでした",
                    command.title
                ));
            } else {
                for effect in edits {
                    match effect {
                        Effect::ReplaceSelection(text) => self.replace_selection(text),
                        Effect::SetText(text) => self.replace_whole_text(text),
                        Effect::Notify(_) | Effect::Panel(_) => {}
                    }
                }
            }
        }
        if !messages.is_empty() {
            self.notice = Some(notice::Notice::plain(messages.join("\n")));
        }
    }

    /// 選んでいる所を置き換える（空なら選んでいる所を消す）
    fn replace_selection(&mut self, text: &str) {
        if text.is_empty() {
            if self.selected().is_some() || self.is_multi() {
                self.backspace();
            }
        } else {
            self.insert(text);
        }
    }

    /// 文書全体を置き換える。**キャレットはなるべく元の位置に**
    fn replace_whole_text(&mut self, text: &str) {
        if *self.document.text() == *text {
            return;
        }
        let caret = self.caret_byte();
        self.editor.extra.clear();
        self.select_all();
        self.replace_selection(text);
        let mut target = caret.min(text.len());
        while !text.is_char_boundary(target) {
            target -= 1;
        }
        self.move_caret_to_byte(target);
    }

    /// スクリプトが出したパネル（本文の上に浮かべる）
    pub(super) fn plugin_panel_view<'a>(&'a self, panel: &'a Panel) -> Element<'a, Message> {
        let items = column(panel.items.iter().map(|item| {
            match item {
                PanelItem::Text(value) => text(value.as_str()).size(12).into(),
                PanelItem::Separator => iced::widget::rule::horizontal(1).into(),
                PanelItem::Button { label, command } => button(text(label.as_str()).size(12))
                    .padding([4, 10])
                    .style(fluent::standard)
                    .on_press(Message::Plugin(PluginMessage::Run(*command)))
                    .into(),
            }
        }))
        .spacing(6);
        container(
            column![
                row![
                    container(text(panel.title.as_str()).size(13)).width(Length::Fill),
                    button(text("閉じる").size(12))
                        .padding([4, 10])
                        .on_press(Message::Plugin(PluginMessage::ClosePanel)),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center),
                container(fluent::scrollable(items)).max_height(320.0),
            ]
            .spacing(8),
        )
        .width(Length::Fixed(480.0))
        .into()
    }

    /// スクリプトを動かしてよいかを聞く（本文を覆う）
    pub(super) fn plugin_confirm_view<'a>(
        &'a self,
        confirm: &'a PluginConfirm,
    ) -> Element<'a, Message> {
        let permissions = if confirm.permissions.is_empty() {
            "許可: なし（知らせを出すことだけができます）".to_owned()
        } else {
            format!(
                "許可: {}",
                confirm
                    .permissions
                    .iter()
                    .map(|p| permission_label(p))
                    .collect::<Vec<_>>()
                    .join("・")
            )
        };
        // **別のプロセスは何でもできる**ことを隠さない（アプリの許可は、アプリが渡す文書の範囲にしか効かない）
        let (heading, body, footer) = match &confirm.process {
            Some(spec) => (
                format!("プラグイン「{}」のプログラムを起こしますか", confirm.plugin),
                format!(
                    "「{}」を別のプロセスとして起こします。このプログラムはパソコンの上で自由に動けます（ファイル・ネットワーク・ほかのプログラムにも触れられます）。作った人を信頼できるときだけ許可してください。",
                    spec.label()
                ),
                "許すと、起こし方かプログラムが変わるまでは聞きません。",
            ),
            None => (
                format!("プラグイン「{}」のスクリプトを動かしますか", confirm.plugin),
                "スクリプトはこのアプリの中で動きます。ファイル・ネットワーク・ほかのプログラムには触れません。".to_owned(),
                "許すと、スクリプトか許可が変わるまでは聞きません。",
            ),
        };
        let card = container(
            column![
                text(heading).size(16),
                text(body).size(13),
                text(permissions).size(13),
                text(footer).size(11),
                row![
                    container(text("")).width(Length::Fill),
                    button(text("許可する").size(13))
                        .padding([6, 16])
                        .style(fluent::accent)
                        .on_press(Message::Plugin(PluginMessage::Answer(true))),
                    button(text("許可しない").size(13))
                        .padding([6, 16])
                        .style(fluent::standard)
                        .on_press(Message::Plugin(PluginMessage::Answer(false))),
                ]
                .spacing(8),
            ]
            .spacing(12),
        )
        .padding(24)
        .width(Length::Fixed(560.0))
        .style(fluent::card);
        container(card)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
    }

    /// 打鍵がプラグインの操作に割り当たっていれば動かす。動かしたら `Some`
    pub(super) fn plugin_chord(&mut self, chord: &Chord, free: bool) -> Option<Task<Message>> {
        let index = self.plugins.lookup(&self.keymap, chord)?;
        // **OS のメニューが受け持つ打鍵は扱わない**（macOS。メニューが先に取るので、二重に動く）
        if self.native_menu_bar() && self.native_taken.contains(&chord.label()) {
            return Some(Task::none());
        }
        // 入力欄が受け取ったもの・編集できないときは動かさない（本文を変える操作なので）
        if !free || self.editing_blocked() {
            return Some(Task::none());
        }
        Some(self.run_plugin_command(index))
    }

    /// 配色を名前で引く（自分の配色が先。無ければプラグインの配色）
    pub(super) fn palette_named(&self, name: &str) -> Option<&CustomPalette> {
        self.settings
            .palettes
            .iter()
            .find(|palette| palette.name == name)
            .or_else(|| self.plugins.palettes().iter().find(|p| p.name == name))
    }

    /// スニペットを位置で引く（設定のものの後ろにプラグインのもの）
    pub(super) fn snippet_at(&self, index: usize) -> Option<&Snippet> {
        let own = self.settings.snippets.len();
        if index < own {
            self.settings.snippets.get(index)
        } else {
            self.plugins.snippets().get(index - own)
        }
    }

    /// 使えるスニペットすべて（設定のものの後ろにプラグインのもの）
    pub(super) fn all_snippets(&self) -> impl Iterator<Item = &Snippet> {
        self.settings
            .snippets
            .iter()
            .chain(self.plugins.snippets().iter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn samples() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("samples")
            .join("plugins")
    }

    /// 見本（samples/plugins）は問題なく読め、組み込みの打鍵とも重ならない
    #[test]
    fn the_samples_load_without_problems() {
        let keymap = Keymap::new(&BTreeMap::new());
        let plugins = Plugins::from_catalog(def::load_dir(&samples()), None);
        assert_eq!(plugins.catalog.plugins.len(), 3);
        assert_eq!(plugins.problems(&keymap), Vec::<String>::new());
        assert_eq!(plugins.catalog.code_blocks.len(), 2);
    }

    /// JavaScript の見本の操作とグラフが、組み込みの処理系で動く
    #[test]
    fn the_javascript_sample_runs() {
        let catalog = def::load_dir(&samples());
        let plugin = catalog
            .plugins
            .iter()
            .find(|p| p.manifest.id == "sample.javascript")
            .unwrap();
        let info = read_script(plugin).unwrap();
        let host = plugin_script::Host::start().unwrap();
        let submit = |work: plugin_script::Work, text: &str, selection: &str| {
            let (reply, answer) = std::sync::mpsc::channel();
            host.submit(plugin_script::Job {
                key: info.key.clone(),
                source: info.source.clone(),
                file_name: info.file_name.clone(),
                permissions: info.permissions.clone(),
                work,
                snapshot: plugin_script::Snapshot {
                    text: text.to_owned(),
                    selection: selection.to_owned(),
                    path: None,
                },
                process: None,
                reply: Box::new(move |outcome| {
                    let _ = reply.send(outcome);
                }),
            })
            .unwrap();
            answer.recv().unwrap()
        };
        let count = submit(
            plugin_script::Work::Command("sample.javascript.count".to_owned()),
            "ab c\nあ😀",
            "",
        );
        assert_eq!(count.error, None);
        assert_eq!(
            count.effects,
            vec![Effect::Notify("5 字（空白を除く）・2 行".to_owned())]
        );
        let upper = submit(
            plugin_script::Work::Command("sample.javascript.upper".to_owned()),
            "abc",
            "abc",
        );
        assert_eq!(
            upper.effects,
            vec![Effect::ReplaceSelection("ABC".to_owned())]
        );
        let panel = submit(
            plugin_script::Work::Command("sample.javascript.panel".to_owned()),
            "",
            "",
        );
        let Some(Effect::Panel(json)) = panel.effects.first() else {
            panic!("パネルが出ない: {panel:?}");
        };
        let index = catalog
            .plugins
            .iter()
            .position(|p| p.manifest.id == "sample.javascript")
            .unwrap();
        assert_eq!(parse_panel(json, index, &catalog).unwrap().items.len(), 4);
        let bar = submit(
            plugin_script::Work::Render {
                language: "bar".to_owned(),
                code: "東京: 10\n大阪：5".to_owned(),
            },
            "",
            "",
        );
        let svg = bar.value.unwrap_or_else(|| panic!("{:?}", bar.error));
        assert!(svg.contains("東京") && svg.contains("<rect"));
        mdview_core::embed::diagram::rasterize(&svg).expect("画素にできる SVG");
    }

    /// 別のプロセスの指紋は、引数が指すフォルダの中のファイルの中身でも変わる
    #[test]
    fn process_keys_follow_the_files() {
        let root = std::env::temp_dir().join(format!(
            "{}-plugin-process-key-{}",
            mdview_core::APP_NAME,
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.dll"), "1").unwrap();
        let manifest = r#"{"id":"p","name":"P","process":{"command":"dotnet","args":["a.dll"]}}"#;
        let mut catalog = Catalog::default();
        catalog.add(
            def::parse_manifest(manifest.as_bytes()).unwrap(),
            root.clone(),
        );
        let first = read_script(&catalog.plugins[0]).unwrap();
        assert_eq!(
            first.process.as_ref().map(|p| p.label()).as_deref(),
            Some("dotnet a.dll")
        );
        std::fs::write(root.join("a.dll"), "2").unwrap();
        let second = read_script(&catalog.plugins[0]).unwrap();
        assert_ne!(first.key, second.key);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// パネルは決まった部品だけ読み、ボタンは同じプラグインの操作だけを指せる
    #[test]
    fn panels_are_parsed() {
        let catalog = catalog(SAMPLE);
        let panel = parse_panel(
            r#"{"title":"T","items":[{"type":"text","text":"a"},{"type":"separator"},{"type":"button","label":"B","command":"p.b"}]}"#,
            0,
            &catalog,
        )
        .unwrap();
        assert_eq!(panel.title, "T");
        assert_eq!(
            panel.items,
            vec![
                PanelItem::Text("a".to_owned()),
                PanelItem::Separator,
                PanelItem::Button {
                    label: "B".to_owned(),
                    command: 1
                }
            ]
        );
        assert!(parse_panel(
            r#"{"items":[{"type":"button","command":"x"}]}"#,
            0,
            &catalog
        )
        .is_err());
        assert!(parse_panel(r#"{"items":[{"type":"html"}]}"#, 0, &catalog).is_err());
        assert!(parse_panel("null", 0, &catalog).is_err());
    }

    /// コードブロックの登録は全体で 1 つ。**登録に触る試験は順に動かす**
    fn registry_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// 許すまでは描かずに理由を返し、許すとスクリプトの SVG で描く
    #[test]
    fn code_blocks_are_drawn_after_trust() {
        use mdview_core::embed::plugin as blocks;
        let _lock = registry_lock();
        let root = std::env::temp_dir().join(format!(
            "{}-plugin-blocks-{}",
            mdview_core::APP_NAME,
            std::process::id()
        ));
        let folder = root.join("abc");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join(def::MANIFEST),
            r#"{"id":"abc","name":"ABC","main":"main.js","contributes":{"codeBlocks":[{"language":"abc"}]}}"#,
        )
        .unwrap();
        std::fs::write(
            folder.join("main.js"),
            r#"mdview.preview.registerCodeBlock("abc", (code) =>
                `<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><text>${code}</text></svg>`);"#,
        )
        .unwrap();
        let mut plugins = Plugins::from_catalog(def::load_dir(&root), None);
        plugins.read_block_scripts();
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        let _ = app.update(Message::Plugin(PluginMessage::Loaded {
            plugins: Arc::new(plugins),
            announce: false,
        }));
        assert!(blocks::handles("abc"));
        let text = blocks::source_text("abc", "x");
        assert!(blocks::svg(&text)
            .unwrap_err()
            .to_string()
            .contains("許可すると"));
        let keymap = Keymap::new(&BTreeMap::new());
        assert!(app
            .plugins
            .menu_items(&keymap, true)
            .iter()
            .any(|item| matches!(
                item,
                Item::Action {
                    message: Message::Plugin(PluginMessage::Trust(0)),
                    ..
                }
            )));
        let _ = app.update(Message::Plugin(PluginMessage::Trust(0)));
        assert!(app
            .plugin_confirm
            .as_ref()
            .is_some_and(|c| c.command.is_none()));
        let _ = app.update(Message::Plugin(PluginMessage::Answer(true)));
        assert_eq!(app.settings.plugins_trusted.len(), 1);
        assert!(blocks::svg(&text).unwrap().contains("<text>x</text>"));
        assert!(app.plugins.untrusted.is_empty());
        blocks::clear();
        let _ = std::fs::remove_dir_all(&root);
    }

    fn catalog(json: &str) -> Catalog {
        let mut catalog = Catalog::default();
        catalog.add(
            def::parse_manifest(json.as_bytes()).unwrap(),
            PathBuf::from("p"),
        );
        catalog
    }

    const SAMPLE: &str = r##"{"id":"p","name":"試し","contributes":{
        "commands":[{"id":"p.a","title":"A","snippet":"[${selection}]"},{"id":"p.b","title":"B","snippet":"b"}],
        "keybindings":[
          {"command":"p.a","key":"Ctrl+Alt+K"},
          {"command":"p.b","key":"Ctrl+B"},
          {"command":"p.b","key":"x"},
          {"command":"p.b","key":"Ctrl+Alt+K"},
          {"command":"p.b","key":"Ctrl+?+?"}
        ],
        "themes":[{"name":"砂","base":"light","colors":{"ui.background":"#fdf6e3"}}],
        "snippets":[{"name":"注","prefix":"note","body":"> $0"}]
    }}"##;

    /// 組み込みの割り当てが勝ち、文字だけ・重なり・読めない書き方は問題として残る
    #[test]
    fn builtin_keys_win_and_problems_are_listed() {
        let keymap = Keymap::new(&BTreeMap::new());
        let plugins = Plugins::from_catalog(catalog(SAMPLE), None);
        let chord = |text: &str| Chord::parse(text).unwrap();
        assert_eq!(plugins.lookup(&keymap, &chord("Ctrl+Alt+K")), Some(0));
        assert_eq!(
            plugins.lookup(&keymap, &chord("Ctrl+B")),
            None,
            "太字が勝つ"
        );
        assert_eq!(plugins.accel(&keymap, 0), "Ctrl + Alt + K");
        assert_eq!(plugins.accel(&keymap, 1), "", "負けている打鍵は併記しない");
        let problems = plugins.problems(&keymap);
        assert_eq!(problems.len(), 4, "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("太字")));
    }

    /// メニューはプラグインの名前の見出しの下に操作を並べ、置き場の操作を後ろに付ける
    #[test]
    fn the_menu_lists_the_commands() {
        let keymap = Keymap::new(&BTreeMap::new());
        let items = Plugins::from_catalog(catalog(SAMPLE), None).menu_items(&keymap, true);
        assert!(matches!(&items[0], Item::Heading(name) if name == "試し"));
        assert!(matches!(
            &items[1],
            Item::Action { label, message: Message::Plugin(PluginMessage::Run(0)), .. } if label == "A"
        ));
        assert!(items.iter().any(|item| matches!(
            item,
            Item::Action {
                message: Message::Plugin(PluginMessage::ShowProblems),
                ..
            }
        )));
        let empty = Plugins::default().menu_items(&keymap, true);
        assert!(matches!(&empty[0], Item::Heading(text) if text == "プラグインはありません"));
        assert!(!empty.iter().any(|item| matches!(
            item,
            Item::Action {
                message: Message::Plugin(PluginMessage::ShowProblems),
                ..
            }
        )));
    }

    /// 裏の糸で読んだものが届いたら差し替える。起動時は問題があるときだけ知らせる
    #[test]
    fn loaded_plugins_replace_the_current_ones() {
        let _lock = registry_lock();
        let mut app = App::new().0;
        assert!(app.plugins.catalog.plugins.is_empty(), "起動では読まない");
        let plugins = Arc::new(Plugins::from_catalog(catalog(SAMPLE), None));
        app.notice = None;
        let _ = app.update(Message::Plugin(PluginMessage::Loaded {
            plugins: plugins.clone(),
            announce: false,
        }));
        assert_eq!(app.plugins.catalog.commands.len(), 2);
        assert!(app
            .notice
            .as_ref()
            .is_some_and(|n| n.text.contains("問題が 4 件")));
        let _ = app.update(Message::Plugin(PluginMessage::Loaded {
            plugins,
            announce: true,
        }));
        assert!(app
            .notice
            .as_ref()
            .is_some_and(|n| n.text.contains("読み込み直しました（1 個")));
    }

    /// 操作を押すとスニペットとして入る（選んでいた文字は `${selection}` に）。配色とスニペットが引ける
    #[test]
    fn a_command_inserts_its_snippet() {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        app.plugins = Plugins::from_catalog(catalog(SAMPLE), None);
        app.replace_document(
            "abc".to_owned(),
            super::super::file::DocumentMeta::untitled(),
        );
        app.move_caret_to_byte(3);
        app.editor.anchor = Some(0);
        let _ = app.update(Message::Plugin(PluginMessage::Run(0)));
        assert_eq!(app.document.text().to_string(), "[abc]");
        assert!(app.palette_named("砂").is_some());
        let own = app.settings.snippets.len();
        assert_eq!(app.snippet_at(own).map(|s| s.prefix.as_str()), Some("note"));
        assert_eq!(app.all_snippets().count(), own + 1);
    }
}

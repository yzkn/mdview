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
use super::plugin_form::{Form, FormMessage};
use super::plugin_process::ProcessSpec;
use super::plugin_script::{self, Effect, Outcome, Reveal};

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
    /// 値を添えて操作を動かす（パネルのボタンの `args`。JSON の字）
    RunWith(usize, String),
    /// パネルの行リンクを押した
    Reveal(Reveal),
    /// 設定のフォームを出す（プラグインの位置）
    OpenSettings(usize),
    /// フォームの操作
    Form(FormMessage),
    /// 付属のプラグインを置き場へ書き出す
    InstallBundled,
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
    /// 有効・無効を切り替える（id・定義の既定値・切り替えた後に有効か）
    Switch {
        id: String,
        default_on: bool,
        on: bool,
    },
    /// すべてを有効（`true`）・無効にする（v3.5.1）
    SwitchAll(bool),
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
    /// エラーに出すファイルの名前
    pub file_name: String,
    /// 許したら動かす操作（許すだけのときは `None`。コードブロックを描くため）
    pub command: Option<usize>,
    /// 操作に渡す値
    pub args: Option<String>,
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
        /// 操作に渡す値（JSON の字）
        args: Option<String>,
    },
    /// 押すとその行へ移る（**操作を動かさない**ので、許可も待ち時間も要らない）
    Link {
        label: String,
        to: Reveal,
    },
    Separator,
}

/// パネルに並べる部品の数の上限
const PANEL_MAX: usize = 300;

/// スクリプトが渡したパネルの JSON を読む。**ボタンは同じプラグインの操作だけ**を指せる
fn parse_panel(json: &str, plugin: usize, catalog: &Catalog) -> Result<Panel, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|_| "showPanel の内容を解釈できません".to_owned())?;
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
                    args: item
                        .get("args")
                        .filter(|args| !args.is_null())
                        .map(ToString::to_string),
                });
            }
            "link" => items.push(PanelItem::Link {
                label: text_of("text"),
                to: Reveal::read(item)
                    .ok_or_else(|| "パネルの link には 1 以上の line を渡します".to_owned())?,
            }),
            other => {
                return Err(format!(
                    "パネルの要素 {other} は使えません（text・link・button・separator）"
                ))
            }
        }
    }
    Ok(Panel { title, items })
}

/// パネルのボタンを押したときのメッセージ
pub fn press_message(command: usize, args: Option<&String>) -> PluginMessage {
    match args {
        Some(args) => PluginMessage::RunWith(command, args.clone()),
        None => PluginMessage::Run(command),
    }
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
                .map_err(|error| format!("{} を読み込めません（{error}）", path.display()))?,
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
        .map_err(|error| format!("{} を読み込めません（{error}）", path.display()))?;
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
    /// 置き場に無い・版の違う付属のプラグインの数（メニューに出す）
    bundled: usize,
}

impl Plugins {
    /// 置き場から読む（コードブロックを描くスクリプトも読む）。**無効のものは読み込まない**
    pub fn load(switches: &def::Switches) -> Self {
        let dir = crate::io::settings::plugins_dir();
        let catalog = dir
            .as_deref()
            .map(|dir| def::load_dir_switched(dir, switches))
            .unwrap_or_default();
        let bundled = dir.as_deref().map_or(0, super::bundled_plugins::pending);
        let mut plugins = Self::from_catalog(catalog, dir);
        plugins.bundled = bundled;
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
                    "{source}: ショートカットキー「{}」の書式を解釈できません（Ctrl+Alt+S のように書きます）",
                    binding.key
                ));
                continue;
            };
            if !chord.is_shortcut_candidate() {
                key_problems.push(format!(
                    "{source}: ショートカットキー「{}」は文字の入力になるので割り当てられません（Ctrl・Alt・F キーと組み合わせます）",
                    binding.key
                ));
                continue;
            }
            if let Some((_, other)) = chords.iter().find(|(c, _)| *c == chord) {
                key_problems.push(format!(
                    "{source}: ショートカットキー「{}」は {} が先に使っています",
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
            bundled: 0,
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
                    "{}: ショートカットキー「{}」は組み込みの「{}」に割り当てられているため使いません",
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

    /// 右クリックのメニューに足す項目（組み込みの項目の後ろ）。`enabled` が偽なら押せない（出力中・読み取り専用）。
    /// `when: editorHasSelection` のものは、選んでいるときだけ押せる
    pub fn context_items(
        &self,
        keymap: &Keymap,
        menu: def::ContextMenu,
        enabled: bool,
        has_selection: bool,
    ) -> Vec<Item> {
        self.catalog
            .context_items
            .iter()
            .filter(|item| item.menu == menu)
            .filter_map(|item| {
                let command = self.catalog.commands.get(item.command)?;
                let ready = match item.when {
                    def::When::Always => true,
                    def::When::EditorHasSelection => has_selection,
                };
                Some(Item::Action {
                    label: command.title.clone(),
                    accel: self.accel(keymap, item.command),
                    message: Message::Plugin(PluginMessage::Run(item.command)),
                    enabled: enabled && ready,
                    checked: false,
                    indent: false,
                    access: None,
                    tooltip: None,
                })
            })
            .collect()
    }

    /// プラグインのメニューの中身。**直下にはプラグインの名前だけを並べ、操作はその下の階層に出す**（v3.5.1）。
    /// `open` は開いている下の階層（見出しの開いた印に使う）
    pub fn menu_items(
        &self,
        keymap: &Keymap,
        enabled: bool,
        open: Option<crate::app::menu::Submenu>,
    ) -> Vec<Item> {
        use crate::app::menu::Submenu;
        let mut out = Vec::new();
        for (index, plugin) in self.catalog.plugins.iter().enumerate() {
            if self.catalog.commands_of(index).next().is_none() && plugin.settings.is_empty() {
                continue;
            }
            out.push(Item::Fold {
                label: plugin.manifest.name.clone(),
                open: open == Some(Submenu::Plugin(index)),
                accel: String::new(),
                message: Message::ToggleSubmenu(Submenu::Plugin(index)),
                enabled: !self.plugin_items(index, keymap, enabled).is_empty(),
                access: None,
            });
        }
        if out.is_empty() {
            out.push(Item::Heading(
                if self.catalog.plugins.is_empty() && self.catalog.off.is_empty() {
                    "プラグインはありません".to_owned()
                } else if self.catalog.plugins.is_empty() {
                    "有効なプラグインはありません".to_owned()
                } else {
                    "操作を追加するプラグインはありません".to_owned()
                },
            ));
        }
        // **有効・無効の切り替え**は下の階層にまとめる（v3.5.1。中身は `switch_items`）
        if !self.catalog.plugins.is_empty() || !self.catalog.off.is_empty() {
            out.push(Item::Separator);
            out.push(Item::Fold {
                label: Submenu::PluginSwitch.label().to_owned(),
                open: open == Some(Submenu::PluginSwitch),
                accel: String::new(),
                message: Message::ToggleSubmenu(Submenu::PluginSwitch),
                enabled: true,
                access: Some('S'),
            });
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
            tooltip: None,
        };
        out.push(plain(
            "プラグインのフォルダーを開く",
            PluginMessage::OpenFolder,
            'O',
        ));
        out.push(plain("プラグインを再読み込み", PluginMessage::Reload, 'R'));
        if self.bundled > 0 {
            out.push(plain(
                &format!("付属のプラグインを追加・更新（{} 個）", self.bundled),
                PluginMessage::InstallBundled,
                'B',
            ));
        }
        // コードブロックを描くのに許可が要るもの（操作を動かさずに許す）
        for index in &self.untrusted {
            let name = &self.catalog.plugins[*index].manifest.name;
            out.push(Item::Action {
                label: format!("「{name}」のスクリプトを許可…"),
                accel: String::new(),
                message: Message::Plugin(PluginMessage::Trust(*index)),
                enabled: true,
                checked: false,
                indent: false,
                access: None,
                tooltip: None,
            });
        }
        out.push(plain("スクリプトのログを表示", PluginMessage::ShowLog, 'L'));
        let count = self.problems(keymap).len();
        if count > 0 {
            out.push(plain(
                &format!("読み込みの問題を表示（{count} 件）"),
                PluginMessage::ShowProblems,
                'E',
            ));
        }
        out
    }

    /// プラグイン 1 つの操作（v3.5.1。プラグインのメニューの下の階層）
    pub fn plugin_items(&self, index: usize, keymap: &Keymap, enabled: bool) -> Vec<Item> {
        let mut items: Vec<Item> = self
            .catalog
            .commands_of(index)
            .map(|(at, command)| Item::Action {
                label: command.title.clone(),
                accel: self.accel(keymap, at),
                message: Message::Plugin(PluginMessage::Run(at)),
                enabled,
                checked: false,
                indent: false,
                access: None,
                tooltip: None,
            })
            .collect();
        // 設定の欄があるもの（API 2）。文書は変えないので、読み取り専用でも押せる
        if self
            .catalog
            .plugins
            .get(index)
            .is_some_and(|plugin| !plugin.settings.is_empty())
        {
            if !items.is_empty() {
                items.push(Item::Separator);
            }
            items.push(Item::Action {
                label: "設定…".to_owned(),
                accel: String::new(),
                message: Message::Plugin(PluginMessage::OpenSettings(index)),
                enabled: true,
                checked: false,
                indent: false,
                access: None,
                tooltip: None,
            });
        }
        items
    }

    /// 有効・無効の切り替え（印の付いているものが有効。押すと切り替えて読み込み直す。v3.5.1 から下の階層）
    pub fn switch_items(&self) -> Vec<Item> {
        let on = self.catalog.plugins.iter().map(|p| (&p.manifest, true));
        let off = self.catalog.off.iter().map(|(m, _)| (m, false));
        let mut items: Vec<Item> = on
            .chain(off)
            .map(|(manifest, enabled)| Item::Action {
                label: manifest.name.clone(),
                accel: String::new(),
                message: Message::Plugin(PluginMessage::Switch {
                    id: manifest.id.clone(),
                    default_on: manifest.enabled_by_default,
                    on: !enabled,
                }),
                enabled: true,
                checked: enabled,
                indent: false,
                access: None,
                tooltip: None,
            })
            .collect();
        // **すべて有効化・すべて無効化**（v3.5.1）。もうそうなっていれば押せない
        if !items.is_empty() {
            items.push(Item::Separator);
            items.push(Item::Action {
                label: "すべて有効化".to_owned(),
                accel: String::new(),
                message: Message::Plugin(PluginMessage::SwitchAll(true)),
                enabled: !self.catalog.off.is_empty(),
                checked: false,
                indent: false,
                access: Some('E'),
                tooltip: None,
            });
            items.push(Item::Action {
                label: "すべて無効化".to_owned(),
                accel: String::new(),
                message: Message::Plugin(PluginMessage::SwitchAll(false)),
                enabled: !self.catalog.plugins.is_empty(),
                checked: false,
                indent: false,
                access: Some('D'),
                tooltip: None,
            });
        }
        items
    }
}

/// 置き場を裏の糸で読み、読み終えたら `Loaded` を流す。
///
/// **画面の糸では読まない。** フォルダを数え、定義を読んで検査するので、プラグインの数だけ時間が掛かる
/// （ネットワークのフォルダならなおさら）。起動を遅らせないため
pub fn load_later(announce: bool, switches: def::Switches) -> Task<Message> {
    let (reply, answer) = iced::futures::channel::oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("plugin-load".to_owned())
        .spawn(move || {
            let _ = reply.send(Plugins::load(&switches));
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
    /// 設定にある有効・無効の切り替え
    pub(super) fn plugin_switches(&self) -> def::Switches {
        def::Switches {
            enabled: self.settings.plugins_enabled.clone(),
            disabled: self.settings.plugins_disabled.clone(),
        }
    }

    /// 有効・無効を切り替えて設定に残す。**既定値と同じになったら設定から消す**（定義の既定値に任せる）
    fn switch_plugin(&mut self, id: &str, default_on: bool, on: bool) {
        self.settings.plugins_enabled.retain(|x| x != id);
        self.settings.plugins_disabled.retain(|x| x != id);
        if on != default_on {
            if on {
                self.settings.plugins_enabled.push(id.to_owned());
            } else {
                self.settings.plugins_disabled.push(id.to_owned());
            }
        }
        self.touch_settings();
    }

    /// プラグインのメニューの操作
    pub(super) fn plugin_message(&mut self, message: PluginMessage) -> Task<Message> {
        match message {
            PluginMessage::Run(index) => return self.run_plugin_command(index),
            PluginMessage::RunWith(index, args) => {
                return self.run_plugin_command_with(index, Some(args))
            }
            PluginMessage::Reveal(to) => {
                self.reveal_for_plugin(&to);
                return self.focus_editor_now();
            }
            PluginMessage::OpenSettings(index) => self.open_plugin_settings(index),
            PluginMessage::Form(message) => return self.plugin_form_message(message),
            PluginMessage::InstallBundled => {
                self.open_menu = None;
                let Some(dir) = self.plugins.dir.clone() else {
                    return Task::none();
                };
                match super::bundled_plugins::install(&dir) {
                    Ok(count) => {
                        self.notice = Some(notice::Notice::plain(format!(
                            "付属のプラグイン {count} 個を追加・更新しました。使うものを「プラグイン › 有効・無効の切り替え」で有効にしてください"
                        )));
                        return load_later(false, self.plugin_switches());
                    }
                    Err(error) => {
                        self.notice = Some(notice::Notice::plain(format!(
                            "付属のプラグインを書き込めません（{error}）"
                        )))
                    }
                }
            }
            PluginMessage::OpenFolder => {
                let Some(dir) = self.plugins.dir.clone() else {
                    self.notice = Some(notice::Notice::plain(
                        "プラグインの保存先を決められません（設定のフォルダーを取得できません）",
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
            PluginMessage::Reload => return load_later(true, self.plugin_switches()),
            PluginMessage::Switch { id, default_on, on } => {
                self.open_menu = None;
                self.switch_plugin(&id, default_on, on);
                return load_later(true, self.plugin_switches());
            }
            PluginMessage::SwitchAll(on) => {
                self.open_menu = None;
                let all: Vec<(String, bool)> = self
                    .plugins
                    .catalog
                    .plugins
                    .iter()
                    .map(|p| &p.manifest)
                    .chain(self.plugins.catalog.off.iter().map(|(m, _)| m))
                    .map(|m| (m.id.clone(), m.enabled_by_default))
                    .collect();
                for (id, default_on) in all {
                    self.switch_plugin(&id, default_on, on);
                }
                return load_later(true, self.plugin_switches());
            }
            PluginMessage::Loaded { plugins, announce } => {
                // 読み込み直しても、動いているスクリプトの処理系は鍵（中身の指紋）で見分けるので捨てなくてよい
                self.plugins = Arc::unwrap_or_clone(plugins);
                // **パネルとフォームは操作を位置で指している**ので、並びが変わったら閉じる
                self.plugin_panel = None;
                self.plugin_form = None;
                self.install_code_blocks();
                let count = self.plugins.catalog.plugins.len();
                let off = self.plugins.catalog.off.len();
                let counts = if off == 0 {
                    format!("{count} 個")
                } else {
                    format!("有効 {count} 個・無効 {off} 個")
                };
                let problems = self.plugins.problems(&self.keymap).len();
                if announce {
                    self.notice = Some(notice::Notice::plain(if problems == 0 {
                        format!("プラグインを再読み込みしました（{counts}）")
                    } else {
                        format!(
                            "プラグインを再読み込みしました（{counts}。問題 {problems} 件は「プラグイン › 読み込みの問題を表示」）"
                        )
                    }));
                } else if problems > 0 && self.notice.is_none() {
                    // 起動時は問題があるときだけ（ほかの知らせを上書きしない）
                    self.notice = Some(notice::Notice::plain(format!(
                        "プラグインの読み込みで問題が {problems} 件ありました（「プラグイン › 読み込みの問題を表示」）"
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
                            args: None,
                            file_name: info.file_name,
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
        self.run_plugin_command_with(index, None)
    }

    /// 値（JSON の字）を添えて操作を動かす
    pub(super) fn run_plugin_command_with(
        &mut self,
        index: usize,
        args: Option<String>,
    ) -> Task<Message> {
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
            Action::Script => return self.prepare_script(index, args),
        }
        self.focus_editor_now()
    }

    /// スクリプトを読み、許してあれば動かす。**許していなければ聞く**
    fn prepare_script(&mut self, index: usize, args: Option<String>) -> Task<Message> {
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
                args,
                file_name: info.file_name,
                key: info.key,
                source: info.source,
                plugin: plugin.manifest.name.clone(),
                permissions: info.permissions,
                process: info.process,
            });
            return Task::none();
        }
        self.start_script(index, args, info)
    }

    /// スクリプトを動かす糸を起こしておく（起こせなければ理由）
    fn ensure_host(&mut self) -> Result<plugin_script::Host, String> {
        if self.plugin_host.is_none() {
            let host = plugin_script::Host::start().map_err(|error| {
                format!("スクリプトを実行するスレッドを起動できません（{error}）")
            })?;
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
        let mut table: std::collections::HashMap<String, Result<(ScriptInfo, String), String>> =
            std::collections::HashMap::new();
        let mut untrusted = Vec::new();
        for block in &self.plugins.catalog.code_blocks {
            let name = &self.plugins.catalog.plugins[block.plugin].manifest.name;
            let entry = match self.plugins.scripts.get(block.plugin).cloned().flatten() {
                Some(Ok(info)) if self.settings.plugins_trusted.contains(&info.key) => {
                    Ok((info, self.plugin_settings_json(block.plugin)))
                }
                Some(Ok(_)) => {
                    if !untrusted.contains(&block.plugin) {
                        untrusted.push(block.plugin);
                    }
                    Err(format!(
                        "プラグイン「{name}」のスクリプトを許可すると描画できます（プラグイン › 「{name}」のスクリプトを許可…）"
                    ))
                }
                Some(Err(error)) => Err(error),
                None => Err(format!("プラグイン「{name}」のスクリプトを読み込めません")),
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
                let (info, settings) = table.get(language).cloned().unwrap_or_else(|| {
                    Err(format!("言語 {language} を描画するプラグインがありません"))
                })?;
                let host = host
                    .as_ref()
                    .ok_or_else(|| "スクリプトを実行するスレッドがありません".to_owned())?;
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
                    args: None,
                    settings,
                    process: info.process,
                    reply: Box::new(move |outcome| {
                        let _ = reply.send(outcome);
                    }),
                })?;
                // **描画のワーカーで待つ**（画面の糸ではない）。止まらないスクリプトで待ち続けない
                let outcome = answer
                    .recv_timeout(std::time::Duration::from_secs(10))
                    .map_err(|_| "10 秒以内に描画が終わりませんでした".to_owned())?;
                if let Some(error) = outcome.error {
                    return Err(error);
                }
                outcome
                    .value
                    .ok_or_else(|| "描画する関数が SVG を返しませんでした".to_owned())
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
                confirm.args,
                ScriptInfo {
                    key: confirm.key,
                    source: confirm.source,
                    permissions: confirm.permissions,
                    file_name: confirm.file_name,
                    process: confirm.process,
                },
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
        args: Option<String>,
        info: ScriptInfo,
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
        if let Err(error) = self.ensure_host() {
            self.notice = Some(notice::Notice::plain(error));
            return Task::none();
        }
        // **読む許可が無ければ本文を写さない**
        let readable = info.permissions.iter().any(|p| p == plugin_script::READ);
        let snapshot = if readable {
            let before = self.document.byte_at(self.editor.cursor_line, 0)..self.caret_byte();
            plugin_script::Snapshot {
                line: self.editor.cursor_line + 1,
                column: self
                    .document
                    .text()
                    .byte_slice(before)
                    .chars()
                    .map(char::len_utf16)
                    .sum::<usize>()
                    + 1,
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
            key: info.key,
            source: info.source,
            file_name: info.file_name,
            permissions: info.permissions,
            work: plugin_script::Work::Command(command.id.clone()),
            snapshot,
            args,
            settings: self.plugin_settings_json(command.plugin),
            process: info.process,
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
                    error: Some("スクリプトを実行するスレッドが停止しました".to_owned()),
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
        // フォームも最後に出したもの
        if let Some(json) = outcome
            .effects
            .iter()
            .rev()
            .find_map(|effect| match effect {
                Effect::Form(json) => Some(json),
                _ => None,
            })
        {
            match Form::parse(json, command.plugin, &self.plugins.catalog) {
                Ok(form) => self.plugin_form = Some(form),
                Err(error) => messages.push(format!("「{}」: {error}", command.title)),
            }
        }
        let edits: Vec<&Effect> = outcome
            .effects
            .iter()
            .filter(|effect| {
                matches!(
                    effect,
                    Effect::ReplaceSelection(_) | Effect::Insert(_) | Effect::SetText(_)
                )
            })
            .collect();
        if let Some(error) = &outcome.error {
            self.plugin_logs.push(format!("[{id}] [error] {error}"));
            messages.push(format!("「{}」が失敗しました: {error}", command.title));
        } else if !edits.is_empty() {
            if self.plugin_stamp() != stamp {
                messages.push(format!(
                    "「{}」の実行中に文書が変更されたため、変更は適用しませんでした",
                    command.title
                ));
            } else {
                for effect in edits {
                    match effect {
                        Effect::ReplaceSelection(text) => self.replace_selection_keeping(text),
                        Effect::Insert(text) => self.replace_selection(text),
                        Effect::SetText(text) => self.replace_whole_text(text),
                        _ => {}
                    }
                }
            }
        }
        // 移動は変更を当てた後（行の番号は変えた後の文書のもの）
        if let Some(to) = outcome
            .effects
            .iter()
            .rev()
            .find_map(|effect| match effect {
                Effect::Reveal(to) => Some(to.clone()),
                _ => None,
            })
        {
            self.reveal_for_plugin(&to);
        }
        if !messages.is_empty() {
            self.notice = Some(notice::Notice::plain(messages.join("\n")));
        }
    }

    /// プラグインが指した行へ移る。**ほかのファイルなら別の窓で開く**（在るファイルの絶対の道筋だけ）
    fn reveal_for_plugin(&mut self, to: &Reveal) {
        if let Some(path) = &to.path {
            let path = PathBuf::from(path);
            if self.meta.path.as_ref() != Some(&path) {
                if path.is_absolute() && path.is_file() {
                    self.spawn_window_at(&path, to.line);
                } else {
                    self.notice = Some(notice::Notice::plain(format!(
                        "{} を開けません（ファイルが見つかりません）",
                        path.display()
                    )));
                }
                return;
            }
        }
        self.jump_to_line(to.line);
        let Some(column) = to.column else {
            return;
        };
        // 桁は UTF-16 の単位（JavaScript の文字列の位置）なので、バイトの位置に直す
        let line = self.editor.cursor_line;
        let start = self.document.byte_at(line, 0);
        let end = self.document.byte_at(line, usize::MAX);
        let content = self.document.text().byte_slice(start..end).to_string();
        let offset = |units: usize| {
            let mut seen = 0;
            for (at, c) in content.char_indices() {
                if seen >= units {
                    return at;
                }
                seen += c.len_utf16();
            }
            content.len()
        };
        let from = start + offset(column - 1);
        let until = start + offset(column - 1 + to.length);
        self.move_caret_to_byte(until);
        if until > from {
            self.editor.anchor = Some(from);
        }
    }

    /// 選んでいる所を置き換え、**置き換えた所を選んだままにする**（組み込みの「選んだ範囲を変換」と同じ。
    /// 続けて別の変換を掛けられる）。選んでいない・複数の選択・空の文字なら `replace_selection` と同じ
    pub(super) fn replace_selection_keeping(&mut self, text: &str) {
        match self.selected() {
            Some(range) if !self.is_multi() && !text.is_empty() => {
                let removed = self.document.text().byte_slice(range.clone()).to_string();
                self.replace_range(range, removed, text.to_owned());
            }
            _ => self.replace_selection(text),
        }
    }

    /// 選んでいる所を置き換える（空なら選んでいる所を消す）。入れた後は選ばない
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
                PanelItem::Button {
                    label,
                    command,
                    args,
                } => button(text(label.as_str()).size(12))
                    .padding([4, 10])
                    .style(fluent::standard)
                    .on_press(Message::Plugin(press_message(*command, args.as_ref())))
                    .into(),
                PanelItem::Link { label, to } => button(text(label.as_str()).size(12))
                    .padding([2, 4])
                    .width(Length::Fill)
                    .style(button::text)
                    .on_press(Message::Plugin(PluginMessage::Reveal(to.clone())))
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
        .width(Length::Fixed(560.0))
        .into()
    }

    /// スクリプトを動かしてよいかを聞く（本文を覆う）
    pub(super) fn plugin_confirm_view<'a>(
        &'a self,
        confirm: &'a PluginConfirm,
    ) -> Element<'a, Message> {
        let permissions = if confirm.permissions.is_empty() {
            "許可: なし（通知の表示だけができます）".to_owned()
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
                format!("プラグイン「{}」のプログラムを起動しますか?", confirm.plugin),
                format!(
                    "「{}」を別のプロセスとして起動します。このプログラムはコンピューター上で自由に動作できます（ファイル・ネットワーク・ほかのプログラムにもアクセスできます）。作成者を信頼できる場合だけ許可してください。",
                    spec.label()
                ),
                "許可すると、起動方法かプログラムが変わるまでは確認しません。",
            ),
            None => (
                format!("プラグイン「{}」のスクリプトを実行しますか?", confirm.plugin),
                "スクリプトはこのアプリの中で動作します。ファイル・ネットワーク・ほかのプログラムにはアクセスしません。".to_owned(),
                "許可すると、スクリプトか許可が変わるまでは確認しません。",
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
                    button(text("許可").size(13))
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
pub(super) mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn samples() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("samples")
            .join("plugins")
    }

    /// 見本（samples/plugins）があるか。**見本を入れない一式（業務配布用。名前が mdview でない）でだけ、無くてよい**
    /// （そのときは見本の試験を飛ばす）。名前が mdview のまま見本が無ければ、置き忘れなので落とす
    fn samples_present() -> bool {
        if samples().is_dir() {
            return true;
        }
        assert_ne!(
            mdview_core::APP_NAME,
            "mdview",
            "見本 {} がありません",
            samples().display()
        );
        eprintln!("見本のプラグインが無い一式なので、見本の試験を飛ばす");
        false
    }

    /// 見本（samples/plugins）の id（既定で無効のものも含む）
    fn all_sample_switches() -> def::Switches {
        let catalog = def::load_dir(&samples());
        def::Switches {
            enabled: catalog.off.iter().map(|(m, _)| m.id.clone()).collect(),
            disabled: Vec::new(),
        }
    }

    /// 見本（samples/plugins）は問題なく読め、組み込みの打鍵とも重ならない。
    /// **v3.2.0 の後に足した見本は既定で無効**（置いただけでは読み込まない）
    #[test]
    fn the_samples_load_without_problems() {
        if !samples_present() {
            return;
        }
        let keymap = Keymap::new(&BTreeMap::new());
        let plugins = Plugins::from_catalog(def::load_dir(&samples()), None);
        assert_eq!(plugins.catalog.plugins.len(), 3);
        assert_eq!(plugins.catalog.off.len(), 6, "足した見本は既定で無効");
        assert_eq!(plugins.problems(&keymap), Vec::<String>::new());
        assert_eq!(plugins.catalog.code_blocks.len(), 2);
        // 全部を有効にしても、問題・重なりは無い
        let all = Plugins::from_catalog(
            def::load_dir_switched(&samples(), &all_sample_switches()),
            None,
        );
        assert_eq!(all.catalog.plugins.len(), 9);
        assert!(all.catalog.off.is_empty());
        assert_eq!(all.problems(&keymap), Vec::<String>::new());
        assert_eq!(all.catalog.code_blocks.len(), 3);
        assert_eq!(all.catalog.palettes.len(), 13, "配色 1 + 6 + 6");
    }

    /// 無効のプラグインもメニューの切り替えの欄に出て、押すと設定に残り、既定値に戻すと設定から消える
    #[test]
    fn plugins_can_be_switched_from_the_menu() {
        if !samples_present() {
            return;
        }
        let keymap = Keymap::new(&BTreeMap::new());
        let plugins = Plugins::from_catalog(def::load_dir(&samples()), None);
        let _ = &keymap;
        let switches: Vec<(String, bool, bool)> = plugins
            .switch_items()
            .into_iter()
            .filter_map(|item| match item {
                Item::Action {
                    message: Message::Plugin(PluginMessage::Switch { id, default_on, .. }),
                    checked,
                    ..
                } => Some((id, default_on, checked)),
                _ => None,
            })
            .collect();
        assert_eq!(switches.len(), 9);
        // 末尾に区切り線・すべて有効化・すべて無効化（v3.5.1）。無効のものがあるので有効化は押せる
        let items = plugins.switch_items();
        let tail: Vec<(String, bool)> = items[items.len() - 2..]
            .iter()
            .filter_map(|item| match item {
                Item::Action { label, enabled, .. } => Some((label.clone(), *enabled)),
                _ => None,
            })
            .collect();
        assert!(matches!(items[items.len() - 3], Item::Separator));
        assert_eq!(
            tail,
            [
                ("すべて有効化".to_owned(), true),
                ("すべて無効化".to_owned(), true)
            ]
        );
        assert!(switches
            .iter()
            .any(|(id, default_on, checked)| id == "sample.lint" && !default_on && !checked));
        assert!(switches
            .iter()
            .any(|(id, default_on, checked)| id == "sample.javascript" && *default_on && *checked));

        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        let _ = app.update(Message::Plugin(PluginMessage::Switch {
            id: "sample.lint".to_owned(),
            default_on: false,
            on: true,
        }));
        assert_eq!(app.settings.plugins_enabled, vec!["sample.lint".to_owned()]);
        let _ = app.update(Message::Plugin(PluginMessage::Switch {
            id: "sample.javascript".to_owned(),
            default_on: true,
            on: false,
        }));
        assert_eq!(
            app.settings.plugins_disabled,
            vec!["sample.javascript".to_owned()]
        );
        let _ = app.update(Message::Plugin(PluginMessage::Switch {
            id: "sample.lint".to_owned(),
            default_on: false,
            on: false,
        }));
        assert!(
            app.settings.plugins_enabled.is_empty(),
            "既定値と同じになったら設定から消す"
        );
        let switched = app.plugin_switches();
        assert_eq!(switched.disabled, vec!["sample.javascript".to_owned()]);

        // すべて有効化・すべて無効化（v3.5.1）。既定と違うものだけ設定に残る
        app.plugins = plugins;
        let _ = app.update(Message::Plugin(PluginMessage::SwitchAll(true)));
        assert!(app.settings.plugins_disabled.is_empty());
        assert!(app
            .settings
            .plugins_enabled
            .contains(&"sample.lint".to_owned()));
        assert!(!app
            .settings
            .plugins_enabled
            .contains(&"sample.javascript".to_owned()));
        let _ = app.update(Message::Plugin(PluginMessage::SwitchAll(false)));
        assert!(app.settings.plugins_enabled.is_empty());
        assert!(app
            .settings
            .plugins_disabled
            .contains(&"sample.javascript".to_owned()));
        assert!(!app
            .settings
            .plugins_disabled
            .contains(&"sample.lint".to_owned()));
    }

    /// 見本のスクリプトを 1 回動かす（既定で無効のものも読む）
    fn run_sample(
        plugin_id: &str,
        work: plugin_script::Work,
        text: &str,
        selection: &str,
        path: Option<&str>,
    ) -> Outcome {
        let catalog = def::load_dir_switched(&samples(), &all_sample_switches());
        let plugin = catalog
            .plugins
            .iter()
            .find(|p| p.manifest.id == plugin_id)
            .unwrap();
        let info = read_script(plugin).unwrap();
        let host = plugin_script::Host::start().unwrap();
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
                path: path.map(str::to_owned),
                ..plugin_script::Snapshot::default()
            },
            args: None,
            settings: String::new(),
            process: None,
            reply: Box::new(move |outcome| {
                let _ = reply.send(outcome);
            }),
        })
        .unwrap();
        answer.recv().unwrap()
    }

    fn command(id: &str) -> plugin_script::Work {
        plugin_script::Work::Command(id.to_owned())
    }

    /// 文字列加工の見本: 選んだ所を変え、選んでいなければ文書全体を変える
    #[test]
    fn the_text_tools_sample_transforms_text() {
        if !samples_present() {
            return;
        }
        let cases = [
            ("half-width", "ＡＢＣ１２３！", "ABC123!"),
            ("full-width", "Ab1", "Ａｂ１"),
            ("half-kana", "ｶﾞｷﾞﾊﾟｳﾞｱ", "ガギパヴア"),
            ("katakana", "ひらがな", "ヒラガナ"),
            ("hiragana", "カタカナ", "かたかな"),
            ("camel", "user_name_id", "userNameId"),
            ("snake", "userNameID", "user_name_id"),
            ("kebab", "UserName", "user-name"),
            ("constant", "userName", "USER_NAME"),
            ("pascal", "user name", "UserName"),
            ("sort-asc", "第10章\n第2章\n第1章", "第1章\n第2章\n第10章"),
            ("unique", "a\nb\na", "a\nb"),
            ("numbered", "- a\n- b", "1. a\n2. b"),
            ("checklist", "a\nb", "- [ ] a\n- [ ] b"),
            ("unmark", "> a\n- [x] b\n3. c", "a\nb\nc"),
            (
                "csv-table",
                "名前,数\n東京,\"1,000\"",
                "| 名前 | 数    |\n| ---- | ----- |\n| 東京 | 1,000 |",
            ),
            (
                "format-table",
                "|a|b|\n|:-|-:|\n|あい|1|",
                "| a    |   b |\n| :--- | --: |\n| あい |   1 |",
            ),
            (
                "table-csv",
                "| a | b |\n|---|---|\n| x,y | z |",
                "a,b\n\"x,y\",z\n",
            ),
            ("url-encode", "a b&日", "a%20b%26%E6%97%A5"),
            ("url-decode", "a%20b%26%E6%97%A5", "a b&日"),
            ("base64-encode", "日本語😀", "5pel5pys6Kqe8J+YgA=="),
            ("base64-decode", "5pel5pys6Kqe8J+YgA==", "日本語😀"),
            (
                "html-escape",
                "<a href=\"x\">&</a>",
                "&lt;a href=&quot;x&quot;&gt;&amp;&lt;/a&gt;",
            ),
            ("html-unescape", "&lt;&#x41;&#66;&amp;&nbsp;", "<AB&\u{a0}"),
            (
                "json-pretty",
                "{\"a\":[1,2]}",
                "{\n  \"a\": [\n    1,\n    2\n  ]\n}",
            ),
            ("json-compact", "{ \"a\" : 1 }", "{\"a\":1}"),
            (
                "digits",
                "1234567 と 12.34567 と 999",
                "1,234,567 と 12.34567 と 999",
            ),
            ("kakko", "本", "「本」"),
            ("json-escape", "a\"b\\c\n", "a\\\"b\\\\c\\n"),
            ("json-unescape", "a\\\"b\\n\\u3042", "a\"b\nあ"),
            ("unicode-escape", "aあ😀", "a\\u3042\\uD83D\\uDE00"),
            ("unicode-unescape", "\\u3042\\u{1F600}", "あ😀"),
            ("train", "user_name_id", "User-Name-Id"),
            ("spaced-lower", "userNameId", "user name id"),
            ("spaced-upper", "user-name", "USER NAME"),
            (
                "kanji-to-arabic",
                "二千二十六年、二〇二六年、三億五千万",
                "2026年、2026年、350000000",
            ),
            (
                "arabic-to-kanji",
                "2026年、1,234,567、3.14",
                "二千二十六年、百二十三万四千五百六十七、3.14",
            ),
            (
                "romaji",
                "しんばし きゃっと ちゃわん ほっちきす ジャンプ",
                "shimbashi kyatto chawan hotchikisu jampu",
            ),
        ];
        for (tool, input, expected) in cases {
            let outcome = run_sample(
                "sample.text-tools",
                command(&format!("sample.text-tools.{tool}")),
                input,
                input,
                None,
            );
            assert_eq!(outcome.error, None, "{tool}");
            assert_eq!(
                outcome.effects,
                vec![Effect::ReplaceSelection(expected.to_owned())],
                "{tool}"
            );
        }
        // 選んでいなければ文書全体（知らせも出す）
        let whole = run_sample(
            "sample.text-tools",
            command("sample.text-tools.trim"),
            "a  \nb\t\n",
            "",
            None,
        );
        assert_eq!(whole.effects[0], Effect::SetText("a\nb\n".to_owned()));
        // 選んだ所だけの操作は、選んでいなければ断る（文書は変えない）
        let refused = run_sample(
            "sample.text-tools",
            command("sample.text-tools.csv-table"),
            "a,b",
            "",
            None,
        );
        assert!(matches!(refused.effects.as_slice(), [Effect::Notify(_)]));
        // 読めない JSON は理由を返し、文書は変えない
        let broken = run_sample(
            "sample.text-tools",
            command("sample.text-tools.json-pretty"),
            "{",
            "{",
            None,
        );
        assert!(broken.error.is_some() && broken.effects.is_empty());
        // 一覧のパネルのボタンは、どれも plugin.json にある操作を指す
        let panel = run_sample(
            "sample.text-tools",
            command("sample.text-tools.panel"),
            "",
            "",
            None,
        );
        let Some(Effect::Panel(json)) = panel.effects.first() else {
            panic!("パネルが出ない: {panel:?}");
        };
        let catalog = def::load_dir_switched(&samples(), &all_sample_switches());
        let index = catalog
            .plugins
            .iter()
            .position(|p| p.manifest.id == "sample.text-tools")
            .unwrap();
        let parsed = parse_panel(json, index, &catalog).unwrap();
        assert!(parsed.items.len() > 40);
    }

    /// 簡易 linter の見本: 言語ごとに問題を見つけ、行を文書の行にずらしてパネルに出す
    #[test]
    fn the_lint_sample_finds_problems() {
        if !samples_present() {
            return;
        }
        let text = [
            "# 題",                                                     // 1
            "### 飛んだ見出し",                                         // 2
            "",                                                         // 3
            "```json",                                                  // 4
            "{\"a\": 1, \"a\": 2,}",                                    // 5
            "```",                                                      // 6
            "",                                                         // 7
            "```python",                                                // 8
            "def f(x=[]):",                                             // 9
            "    if x == None:",                                        // 10
            "        print \"hi\"",                                     // 11
            "    s = \"a == None\"",                                    // 12
            "```",                                                      // 13
            "",                                                         // 14
            "```js",                                                    // 15
            "var a = 1",                                                // 16
            "if (a == 2) { debugger }",                                 // 17
            "```",                                                      // 18
            "",                                                         // 19
            "```sql",                                                   // 20
            "DELETE FROM users;",                                       // 21
            "SELECT * FROM t WHERE x = NULL;",                          // 22
            "```",                                                      // 23
            "",                                                         // 24
            "```yaml",                                                  // 25
            "a: 1",                                                     // 26
            "a: 2",                                                     // 27
            "b: yes",                                                   // 28
            "```",                                                      // 29
            "",                                                         // 30
            "```html",                                                  // 31
            "<div><img src=\"x\"></span>",                              // 32
            "```",                                                      // 33
            "",                                                         // 34
            "```dockerfile",                                            // 35
            "FROM ubuntu",                                              // 36
            "RUN apt-get install curl",                                 // 37
            "```",                                                      // 38
            "",                                                         // 39
            "```rust",                                                  // 40
            "fn main() { let s = r#\"{\"#; let c = '{'; x.unwrap(); }", // 41
            "```",                                                      // 42
        ]
        .join("\n");
        let outcome = run_sample(
            "sample.lint",
            command("sample.lint.document"),
            &text,
            "",
            None,
        );
        assert_eq!(outcome.error, None, "{:?}", outcome.logs);
        let Some(Effect::Panel(json)) = outcome.effects.first() else {
            panic!("パネルが出ない: {outcome:?}");
        };
        let value: serde_json::Value = serde_json::from_str(json).unwrap();
        let lines: Vec<String> = value["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["text"].as_str().map(str::to_owned))
            .collect();
        let has = |line: usize, rule: &str| {
            lines.iter().any(|text| {
                text.starts_with(&format!("{line} 行目")) && text.contains(&format!("（{rule}）"))
            })
        };
        for (line, rule) in [
            (2, "MD001"),
            (5, "duplicate-key"),
            (5, "trailing-comma"),
            (9, "mutable-default"),
            (10, "none-compare"),
            (11, "py2-print"),
            (16, "no-var"),
            (17, "eqeqeq"),
            (17, "no-debugger"),
            (21, "delete-without-where"),
            (22, "select-star"),
            (22, "null-compare"),
            (27, "duplicate-key"),
            (28, "truthy"),
            (32, "img-alt"),
            (32, "tag-mismatch"),
            (36, "from-tag"),
            (37, "apt-yes"),
            (41, "unwrap"),
        ] {
            assert!(has(line, rule), "{line} 行目の {rule} が無い: {lines:#?}");
        }
        assert!(!has(12, "none-compare"), "文字列の中は見ない: {lines:#?}");
        assert!(
            !lines
                .iter()
                .any(|t| t.starts_with("41 行目") && t.contains("bracket")),
            "Rust の生の文字列・文字の中の括弧は数えない: {lines:#?}"
        );

        // 文書の言語が拡張子で決まるとき（.py）は全体を検査する。JavaScript は構文も見る
        let python = run_sample(
            "sample.lint",
            command("sample.lint.document"),
            "x = (1,\n",
            "",
            Some("a.py"),
        );
        let Some(Effect::Panel(json)) = python.effects.first() else {
            panic!("パネルが出ない: {python:?}");
        };
        assert!(json.contains("bracket"), "{json}");
        let script = run_sample(
            "sample.lint",
            command("sample.lint.document"),
            "let a = ;\n",
            "",
            Some("a.js"),
        );
        let Some(Effect::Panel(json)) = script.effects.first() else {
            panic!("パネルが出ない: {script:?}");
        };
        assert!(json.contains("syntax"), "{json}");
        // 問題が無ければ知らせだけ
        let clean = run_sample(
            "sample.lint",
            command("sample.lint.document"),
            "# 題\n\n```json\n{\"a\": 1}\n```\n",
            "",
            None,
        );
        assert!(
            matches!(clean.effects.as_slice(), [Effect::Notify(_)]),
            "{clean:?}"
        );
        // 言語の一覧のパネルは読める
        let languages = run_sample(
            "sample.lint",
            command("sample.lint.languages"),
            "",
            "",
            None,
        );
        assert!(matches!(languages.effects.first(), Some(Effect::Panel(_))));
    }

    /// 配色づくりの見本: コントラスト比・色見本のブロック
    #[test]
    fn the_color_tools_sample_works() {
        if !samples_present() {
            return;
        }
        let contrast = run_sample(
            "sample.color-tools",
            command("sample.color-tools.contrast"),
            "",
            "#000000 と #ffffff",
            None,
        );
        assert_eq!(
            contrast.effects,
            vec![Effect::Notify(
                "#000000 と #ffffff: 21.00 : 1（AAA）".to_owned()
            )]
        );
        let list = run_sample(
            "sample.color-tools",
            command("sample.color-tools.list"),
            "#fff と #ffffff と #0969da",
            "",
            None,
        );
        let Some(Effect::Panel(json)) = list.effects.first() else {
            panic!("パネルが出ない: {list:?}");
        };
        assert!(json.contains("2 色"), "#fff と #ffffff は同じ色: {json}");
        let swatch = run_sample(
            "sample.color-tools",
            plugin_script::Work::Render {
                language: "colors".to_owned(),
                code: "#0969da 強調色\n#fff\nこれは読まない".to_owned(),
            },
            "",
            "",
            None,
        );
        let svg = swatch.value.unwrap_or_else(|| panic!("{:?}", swatch.error));
        assert!(svg.contains("強調色") && svg.contains("#ffffff"));
        mdview_core::embed::diagram::rasterize(&svg).expect("画素にできる SVG");
    }

    /// JavaScript の見本の操作とグラフが、組み込みの処理系で動く
    #[test]
    fn the_javascript_sample_runs() {
        if !samples_present() {
            return;
        }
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
                    ..plugin_script::Snapshot::default()
                },
                args: None,
                settings: String::new(),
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
                    command: 1,
                    args: None,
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
    pub(in crate::app) fn registry_lock() -> std::sync::MutexGuard<'static, ()> {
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
            plugin_script::for_this_app(
                r#"mdview.preview.registerCodeBlock("abc", (code) =>
                `<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><text>${code}</text></svg>`);"#,
            ),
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
            .menu_items(&keymap, true, None)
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
        assert_eq!(
            plugins.accel(&keymap, 1),
            "",
            "負けているショートカットキーは併記しない"
        );
        let problems = plugins.problems(&keymap);
        assert_eq!(problems.len(), 4, "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("太字")));
    }

    /// メニューの直下はプラグインの名前（下の階層に操作）。置き場の操作を後ろに付ける（v3.5.1）
    #[test]
    fn the_menu_lists_the_commands() {
        let keymap = Keymap::new(&BTreeMap::new());
        let plugins = Plugins::from_catalog(catalog(SAMPLE), None);
        let items = plugins.menu_items(&keymap, true, None);
        assert!(matches!(
            &items[0],
            Item::Fold { label, message: Message::ToggleSubmenu(crate::app::menu::Submenu::Plugin(0)), .. } if label == "試し"
        ));
        let inside = plugins.plugin_items(0, &keymap, true);
        assert!(matches!(
            &inside[0],
            Item::Action { label, message: Message::Plugin(PluginMessage::Run(0)), .. } if label == "A"
        ));
        assert!(!items.iter().any(|item| matches!(
            item,
            Item::Action {
                message: Message::Plugin(PluginMessage::Run(_)),
                ..
            }
        )));
        assert!(items.iter().any(|item| matches!(
            item,
            Item::Action {
                message: Message::Plugin(PluginMessage::ShowProblems),
                ..
            }
        )));
        let empty = Plugins::default().menu_items(&keymap, true, None);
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
            .is_some_and(|n| n.text.contains("再読み込みしました（1 個")));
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

    /// 「あいうえおかきくけこさしすせそ」の「かきくけこ」を選んだ文書（選択は 15..30 バイト）
    fn select_kakikukeko(app: &mut App) {
        app.replace_document(
            "あいうえおかきくけこさしすせそ".to_owned(),
            super::super::file::DocumentMeta::untitled(),
        );
        app.move_caret_to_byte(30);
        app.editor.anchor = Some(15);
        assert_eq!(app.selected(), Some(15..30));
    }

    const ENCODED: &str = "%E3%81%8B%E3%81%8D%E3%81%8F%E3%81%91%E3%81%93";

    /// 変換した後の文書と、**変換した所だけが選ばれたまま**か
    fn assert_encoded_and_selected(app: &App) {
        assert_eq!(
            app.document.text().to_string(),
            format!("あいうえお{ENCODED}さしすせそ")
        );
        let range = app.selected().expect("選んだまま");
        assert_eq!(range, 15..15 + ENCODED.len());
        assert_eq!(
            app.document.text().byte_slice(range).to_string(),
            ENCODED,
            "エンコードした所だけを選んでいる"
        );
    }

    /// 右クリックのメニューの項目から、名前で押すものを探す。**押せる下の階層の見出し（「選んだ範囲を変換 ▸」など）は
    /// 開いて中も探す**（画面で見出しを押して横の欄を開くのと同じ）
    fn context_message(app: &App, label: &str) -> Message {
        let context = app.menu_context();
        let mut items = Vec::new();
        for item in crate::app::menu::items(crate::app::menu::Menu::EditorContext, context) {
            if let Item::Fold {
                message: Message::ToggleSubmenu(which),
                enabled: true,
                ..
            } = &item
            {
                items.extend(crate::app::menu::submenu_items(*which, context));
            }
            items.push(item);
        }
        items
            .into_iter()
            .find_map(|item| match item {
                Item::Action {
                    label: found,
                    message,
                    enabled: true,
                    ..
                } if found == label => Some(message),
                _ => None,
            })
            .unwrap_or_else(|| panic!("右クリックのメニューに押せる「{label}」が無い"))
    }

    /// 組み込み: 右クリック › 選んだ範囲を変換 › URL エンコード。置き換えた所が選ばれたまま
    #[test]
    fn builtin_url_encoding_from_the_context_menu_keeps_the_selection() {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        select_kakikukeko(&mut app);
        let message = context_message(&app, "URL エンコード");
        assert!(matches!(message, Message::Transform(_)));
        let _ = app.update(message);
        assert_encoded_and_selected(&app);
        // 選んだままなので、続けてデコードすると元に戻り、戻した所が選ばれる
        let decode = context_message(&app, "URL デコード");
        let _ = app.update(decode);
        assert_eq!(
            app.document.text().to_string(),
            "あいうえおかきくけこさしすせそ"
        );
        assert_eq!(app.selected(), Some(15..30));
        // 読めない Base64 は文書を変えずに理由を知らせる（選んだまま）
        let _ = app.update(Message::Transform(
            crate::edit::transform::Transform::Base64Decode,
        ));
        assert_eq!(
            app.document.text().to_string(),
            "あいうえおかきくけこさしすせそ"
        );
        assert_eq!(app.selected(), Some(15..30));
        assert!(app.notice.is_some());
    }

    /// プラグイン: 右クリックに足した「URL エンコードする」（text-tools）。置き換えた所が選ばれたまま
    #[test]
    fn plugin_url_encoding_from_the_context_menu_keeps_the_selection() {
        if !samples_present() {
            return;
        }
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        let catalog = def::load_dir_switched(&samples(), &all_sample_switches());
        app.plugins = Plugins::from_catalog(catalog, None);
        let plugin = app
            .plugins
            .catalog
            .plugins
            .iter()
            .find(|p| p.manifest.id == "sample.text-tools")
            .unwrap();
        let key = read_script(plugin).unwrap().key;
        app.settings.plugins_trusted.push(key);

        // 選んでいなければ、選んだときだけの項目は押せない
        app.replace_document(
            "abc".to_owned(),
            super::super::file::DocumentMeta::untitled(),
        );
        let context = app.menu_context();
        let disabled = crate::app::menu::items(crate::app::menu::Menu::EditorContext, context)
            .into_iter()
            .any(|item| matches!(item, Item::Action { label, enabled: false, .. } if label == "URL エンコードする"));
        assert!(disabled, "選んでいないので押せない");

        select_kakikukeko(&mut app);
        let Message::Plugin(PluginMessage::Run(index)) =
            context_message(&app, "URL エンコードする")
        else {
            panic!("プラグインの操作ではない");
        };
        assert_eq!(
            app.plugins.catalog.commands[index].id,
            "sample.text-tools.url-encode"
        );
        // スクリプトは組み込みの処理系で本当に動かし、その結果を画面の側で当てる
        let outcome = run_sample(
            "sample.text-tools",
            command("sample.text-tools.url-encode"),
            "あいうえおかきくけこさしすせそ",
            "かきくけこ",
            None,
        );
        assert_eq!(
            outcome.effects,
            vec![Effect::ReplaceSelection(ENCODED.to_owned())]
        );
        let stamp = app.plugin_stamp();
        app.script_finished(index, stamp, &outcome);
        assert_encoded_and_selected(&app);
        // 1 回の取り消しで元に戻る
        let _ = app.update(Message::Undo);
        assert_eq!(
            app.document.text().to_string(),
            "あいうえおかきくけこさしすせそ"
        );
    }

    /// insert は選択を残さない（打ったのと同じ）。replaceSelection は残す
    #[test]
    fn insert_does_not_keep_the_selection() {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        select_kakikukeko(&mut app);
        app.replace_selection(ENCODED);
        assert_eq!(app.selected(), None);
        assert_eq!(app.caret_byte(), 15 + ENCODED.len());
    }

    /// プレビューの右クリックにも足せる（lint の「文書を検査する」）
    #[test]
    fn plugins_can_extend_the_preview_context_menu() {
        if !samples_present() {
            return;
        }
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        app.plugins = Plugins::from_catalog(
            def::load_dir_switched(&samples(), &all_sample_switches()),
            None,
        );
        let context = app.menu_context();
        let labels: Vec<String> =
            crate::app::menu::items(crate::app::menu::Menu::PreviewContext, context)
                .into_iter()
                .filter_map(|item| match item {
                    Item::Action { label, .. } => Some(label),
                    _ => None,
                })
                .collect();
        assert!(labels.iter().any(|l| l == "文書を検査する"), "{labels:?}");
        assert!(
            !labels.iter().any(|l| l == "URL エンコードする"),
            "編集画面のものは出さない"
        );
    }
}

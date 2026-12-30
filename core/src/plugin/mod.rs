//! プラグインの定義（`plugin.json`）を読む。
//!
//! # 置き場
//!
//! 設定と同じフォルダの `plugins/<フォルダ>/plugin.json`（`io::settings::plugins_dir`）。
//! フォルダ 1 つがプラグイン 1 つ。**フォルダの名前の順に読む**（毎回同じ順でメニューに並ぶ）。
//!
//! # ここで扱うもの
//!
//! - 定義の読み取りと検査だけ。**コードは動かさない**（`main` のスクリプトを動かすのは本体）
//! - 読めないもの・決まりに合わないものは**捨てて理由を `Problem` に残す**。1 つの書き損じで
//!   ほかのプラグインまで読めなくなるのは避ける
//!
//! # 形（API 1）
//!
//! ```json
//! {
//!   "id": "example.hello",
//!   "name": "こんにちは",
//!   "version": "1.0.0",
//!   "apiVersion": 1,
//!   "description": "説明",
//!   "main": "main.js",
//!   "contributes": {
//!     "commands": [
//!       { "id": "example.hello.sign", "title": "署名を入れる", "snippet": "-- \n${date}\n" },
//!       { "id": "example.hello.count", "title": "文字数を数える" }
//!     ],
//!     "keybindings": [{ "command": "example.hello.sign", "key": "Ctrl+Alt+S" }],
//!     "themes": [{ "name": "砂浜", "base": "light", "colors": { "ui.background": "#fdf6e3" } }],
//!     "snippets": [{ "name": "注意", "prefix": "note", "body": "> **注意**: $0" }],
//!     "codeBlocks": [{ "language": "abc" }]
//!   }
//! }
//! ```
//!
//! `snippet` の無い操作は `main` のスクリプトか `process` の別のプログラムが受け持つ（どちらも無ければ捨てる）。
//!
//! `process`（段 4）は、C#（`dotnet run main.cs`）など好きな言語で書いたプログラムを別のプロセスで起こし、
//! 標準入出力で 1 行 1 件の JSON をやりとりする。`command` はフォルダの中のファイルか、PATH にあるプログラムの名前:
//!
//! ```json
//! { "process": { "command": "dotnet", "args": ["run", "main.cs"] } }
//! ```
//! `codeBlocks` の言語のブロックは、`main` のスクリプトが返す SVG でプレビューに描く（`embed::plugin`）。

pub mod field;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::edit::snippet::Snippet;
use crate::io::palette::{self, CustomPalette};

/// この版が分かる定義の版（`apiVersion`）。
///
/// 2 で足したもの: 行リンク・行への移動・キャレットの位置・プラグインごとの設定・入力フォーム・アプリの名前によらない入口 `host`
pub const API_VERSION: u32 = 2;

/// スクリプトに許せること（`permissions`）
pub const PERMISSIONS: [&str; 2] = ["document.read", "document.write"];

/// 定義のファイルの名前
pub const MANIFEST: &str = "plugin.json";

/// 読む定義の大きさの上限（これより大きいものは読まない。誤って大きいファイルを置いたとき固まらない）
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

/// 定義のファイル（`plugin.json`）の中身
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default = "default_api")]
    pub api_version: u32,
    #[serde(default)]
    pub description: String,
    /// 操作を受け持つスクリプト（フォルダからの相対の道筋）
    #[serde(default)]
    pub main: Option<String>,
    /// 操作を受け持つ別のプログラム（段 4。`main` と同時には使えない）
    #[serde(default)]
    pub process: Option<ProcessDef>,
    /// スクリプトに許すこと（`document.write` など。本体が見る）
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub contributes: Contributes,
    /// 置いただけで有効にするか（省略時は有効）。偽なら、メニューで有効にするまで読み込まない。
    /// 利用者が切り替えたら設定（`plugins_enabled`・`plugins_disabled`）が勝つ
    #[serde(default = "default_enabled")]
    pub enabled_by_default: bool,
}

fn default_enabled() -> bool {
    true
}

/// 利用者が切り替えたプラグイン（設定の `plugins_enabled`・`plugins_disabled` の id）
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Switches {
    pub enabled: Vec<String>,
    pub disabled: Vec<String>,
}

impl Switches {
    /// 有効か。**利用者の切り替えが、定義の既定値（`enabledByDefault`）に勝つ**
    pub fn is_on(&self, manifest: &Manifest) -> bool {
        if self.disabled.contains(&manifest.id) {
            false
        } else if self.enabled.contains(&manifest.id) {
            true
        } else {
            manifest.enabled_by_default
        }
    }
}

/// 別のプログラムの起こし方
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ProcessDef {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

/// 起こすプログラム
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    /// プラグインのフォルダの中のファイル
    Bundled(PathBuf),
    /// PATH にあるプログラムの名前（`dotnet`・`node` など）
    OnPath(String),
}

/// 読めた起こし方
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub program: Program,
    pub args: Vec<String>,
}

/// 書いていなければ 1（API 2 より前に作られたもの）
fn default_api() -> u32 {
    1
}

/// 足すもの
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Contributes {
    #[serde(default)]
    pub commands: Vec<CommandDef>,
    #[serde(default)]
    pub keybindings: Vec<KeyDef>,
    #[serde(default)]
    pub themes: Vec<ThemeDef>,
    #[serde(default)]
    pub snippets: Vec<SnippetDef>,
    #[serde(default)]
    pub code_blocks: Vec<CodeBlockDef>,
    /// 右クリックのメニューに足す操作（VS Code の `contributes.menus` と同じ形）
    #[serde(default)]
    pub menus: MenusDef,
    /// プラグインごとの設定（API 2。「プラグイン › 名前 › 設定…」で変える）
    #[serde(default)]
    pub settings: Vec<field::FieldDef>,
}

/// 右クリックのメニューに足す操作（メニューの名前ごと）
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct MenusDef {
    /// 編集画面の右クリック
    #[serde(default, rename = "editor/context")]
    pub editor_context: Vec<MenuItemDef>,
    /// プレビューの右クリック
    #[serde(default, rename = "preview/context")]
    pub preview_context: Vec<MenuItemDef>,
}

/// 右クリックのメニューの項目 1 つ
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct MenuItemDef {
    /// 同じプラグインの操作の id
    pub command: String,
    /// 押せる条件（`editorHasSelection` だけ。省けばいつでも）
    #[serde(default)]
    pub when: Option<String>,
}

/// 右クリックのメニューの種類
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextMenu {
    Editor,
    Preview,
}

/// 押せる条件
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    Always,
    /// 編集画面で選んでいるときだけ
    EditorHasSelection,
}

/// 読めた右クリックの項目
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextItem {
    pub menu: ContextMenu,
    /// `Catalog::commands` の位置
    pub command: usize,
    pub when: When,
}

/// スクリプトが描くコードブロックの言語 1 つ
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct CodeBlockDef {
    pub language: String,
}

/// 読めたコードブロックの言語
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeBlock {
    /// どのプラグインのものか（`Catalog::plugins` の位置）
    pub plugin: usize,
    /// 小文字にそろえた言語の名前
    pub language: String,
}

/// 操作 1 つ（プラグインのメニュー・コマンドパレットに出る）
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct CommandDef {
    pub id: String,
    pub title: String,
    /// 入れる中身（スニペットと同じ書き方。`${selection}`・`${date}`・`$1`）。無ければスクリプトが受け持つ
    #[serde(default)]
    pub snippet: Option<String>,
}

/// 打鍵の割り当て 1 つ
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct KeyDef {
    pub command: String,
    /// 設定ファイルと同じ書き方（`Ctrl+Alt+S`）
    pub key: String,
}

/// 配色 1 つ（自分の配色と同じ形。設定の配色の一覧に出る）
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ThemeDef {
    pub name: String,
    #[serde(default = "default_base")]
    pub base: String,
    #[serde(default)]
    pub colors: BTreeMap<String, String>,
}

fn default_base() -> String {
    "light".to_owned()
}

/// スニペット 1 つ（設定のスニペットに足して使える。設定ファイルには書かない）
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct SnippetDef {
    pub name: String,
    #[serde(default)]
    pub prefix: String,
    pub body: String,
}

/// 操作がすること
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// スニペットとして入れる
    Snippet(String),
    /// スクリプトが受け持つ
    Script,
}

/// 読めた操作
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// どのプラグインのものか（`Catalog::plugins` の位置）
    pub plugin: usize,
    pub id: String,
    pub title: String,
    pub action: Action,
}

/// 読めた打鍵の割り当て（打鍵の書き方の検査は本体が行う）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// `Catalog::commands` の位置
    pub command: usize,
    pub key: String,
}

/// 読めたプラグイン 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct Plugin {
    pub manifest: Manifest,
    /// プラグインのフォルダ
    pub dir: PathBuf,
    /// スクリプトのファイル（`main` があり、フォルダの中に在るときだけ）
    pub script: Option<PathBuf>,
    /// 別のプログラム（`process` があり、起こし方が読めたときだけ。`main` があれば使わない）
    pub process: Option<Process>,
    /// 設定の欄（使えるものだけ）
    pub settings: Vec<field::FieldDef>,
}

impl Plugin {
    /// 操作・コードブロックを受け持つものがあるか（スクリプトか別のプログラム）
    pub fn has_runner(&self) -> bool {
        self.script.is_some() || self.process.is_some()
    }
}

/// 読めなかったもの・捨てたもの
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// どこのものか（フォルダの名前か、プラグインの id）
    pub source: String,
    pub reason: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.source, self.reason)
    }
}

/// 読めたものすべて
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalog {
    pub plugins: Vec<Plugin>,
    pub commands: Vec<Command>,
    pub bindings: Vec<Binding>,
    pub palettes: Vec<CustomPalette>,
    pub snippets: Vec<Snippet>,
    pub code_blocks: Vec<CodeBlock>,
    pub problems: Vec<Problem>,
    /// 右クリックのメニューに足す操作（メニューごとに、読んだ順）
    pub context_items: Vec<ContextItem>,
    /// 無効にしてあるので読み込まなかったもの（定義とフォルダ。メニューで有効にできる）
    pub off: Vec<(Manifest, PathBuf)>,
}

/// id に使える字か（英数字・`.`・`-`・`_`。1〜100 字）
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// 置き場のプラグインをすべて読む。**置き場が無ければ空**（作りはしない）
pub fn load_dir(dir: &Path) -> Catalog {
    load_dir_switched(dir, &Switches::default())
}

/// 置き場のプラグインを読む。**無効のものは検査せずに `off` へ置く**（スクリプトも読まない）
pub fn load_dir_switched(dir: &Path, switches: &Switches) -> Catalog {
    let mut catalog = Catalog::default();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return catalog;
    };
    let mut folders: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();
    for folder in folders {
        let source = folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        match read_manifest(&folder.join(MANIFEST)) {
            Ok(Some(manifest)) if switches.is_on(&manifest) => catalog.add(manifest, folder),
            Ok(Some(manifest)) => catalog.off.push((manifest, folder)),
            // 定義の無いフォルダは黙って飛ばす（作りかけ・ほかの物置き）
            Ok(None) => {}
            Err(reason) => catalog.problems.push(Problem { source, reason }),
        }
    }
    catalog
}

/// 定義を読む。ファイルが無ければ `Ok(None)`
fn read_manifest(path: &Path) -> Result<Option<Manifest>, String> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(_) => return Ok(None),
    };
    if metadata.len() > MAX_MANIFEST_BYTES {
        return Err(format!("{MANIFEST} が大きすぎます（1 MB まで）"));
    }
    let bytes =
        std::fs::read(path).map_err(|error| format!("{MANIFEST} を読み込めません（{error}）"))?;
    parse_manifest(&bytes).map(Some)
}

/// 定義の文字列を読む（先頭の BOM は許す）
pub fn parse_manifest(bytes: &[u8]) -> Result<Manifest, String> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    serde_json::from_slice(bytes)
        .map_err(|error| format!("{MANIFEST} の書式が正しくありません（{error}）"))
}

impl Catalog {
    /// 定義 1 つを検査して足す
    pub fn add(&mut self, manifest: Manifest, dir: PathBuf) {
        let source = if manifest.id.is_empty() {
            dir.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            manifest.id.clone()
        };
        let mut problem = |reason: String| {
            self.problems.push(Problem {
                source: source.clone(),
                reason,
            })
        };
        if !valid_id(&manifest.id) {
            problem("id には英数字と . - _ だけを使ってください".to_owned());
            return;
        }
        if manifest.name.trim().is_empty() {
            problem("name が空です".to_owned());
            return;
        }
        if manifest.api_version > API_VERSION {
            problem(format!(
                "apiVersion {} はこの版では使えません（{API_VERSION} まで）",
                manifest.api_version
            ));
            return;
        }
        if self.plugins.iter().any(|p| p.manifest.id == manifest.id) {
            problem("同じ id のプラグインがすでに読み込まれています".to_owned());
            return;
        }
        // スクリプトは**フォルダの中のものだけ**（`../` で外を指させない）
        let script = match &manifest.main {
            None => None,
            Some(main) => match script_path(&dir, main) {
                Some(path) => Some(path),
                None => {
                    problem(format!("main「{main}」がフォルダの中に見つかりません"));
                    None
                }
            },
        };
        let process = match (&manifest.process, &manifest.main) {
            (None, _) => None,
            (Some(_), Some(_)) => {
                problem("main と process は同時に使えません（main を使います）".to_owned());
                None
            }
            (Some(def), None) => match program_of(&dir, &def.command) {
                Some(program) => Some(Process {
                    program,
                    args: def.args.clone(),
                }),
                None => {
                    problem(format!(
                        "process の command「{}」はフォルダの中のファイルか、PATH にあるプログラムの名前で書きます",
                        def.command
                    ));
                    None
                }
            },
        };
        let runner = script.is_some() || process.is_some();
        for permission in &manifest.permissions {
            if !PERMISSIONS.contains(&permission.as_str()) {
                problem(format!(
                    "permissions の「{permission}」は知らない許可です（使えるのは {}）",
                    PERMISSIONS.join("・")
                ));
            }
        }
        let index = self.plugins.len();
        let mut taken: HashSet<String> = self.commands.iter().map(|c| c.id.clone()).collect();
        let mut problems = Vec::new();
        let mut commands = Vec::new();
        for def in &manifest.contributes.commands {
            if !valid_id(&def.id) {
                problems.push(format!(
                    "操作「{}」の id には英数字と . - _ だけを使ってください",
                    def.title
                ));
                continue;
            }
            if def.title.trim().is_empty() {
                problems.push(format!("操作 {} の title が空です", def.id));
                continue;
            }
            if !taken.insert(def.id.clone()) {
                problems.push(format!("操作 {} は別のところで使われています", def.id));
                continue;
            }
            let action = match &def.snippet {
                Some(body) => Action::Snippet(body.clone()),
                None if runner => Action::Script,
                None => {
                    problems.push(format!(
                        "操作 {} には snippet も main のスクリプトも process もありません",
                        def.id
                    ));
                    continue;
                }
            };
            commands.push(Command {
                plugin: index,
                id: def.id.clone(),
                title: def.title.trim().to_owned(),
                action,
            });
        }
        let first = self.commands.len();
        let mut bindings = Vec::new();
        for def in &manifest.contributes.keybindings {
            match commands.iter().position(|c| c.id == def.command) {
                Some(at) => bindings.push(Binding {
                    command: first + at,
                    key: def.key.clone(),
                }),
                None => problems.push(format!(
                    "ショートカットキー {} の操作 {} がこのプラグインにありません",
                    def.key, def.command
                )),
            }
        }
        let mut context_items = Vec::new();
        for (menu, name, defs) in [
            (
                ContextMenu::Editor,
                "editor/context",
                &manifest.contributes.menus.editor_context,
            ),
            (
                ContextMenu::Preview,
                "preview/context",
                &manifest.contributes.menus.preview_context,
            ),
        ] {
            for def in defs {
                let Some(at) = commands.iter().position(|c| c.id == def.command) else {
                    problems.push(format!(
                        "メニュー {name} の操作 {} がこのプラグインにありません",
                        def.command
                    ));
                    continue;
                };
                let when = match def.when.as_deref().map(str::trim) {
                    None | Some("") => When::Always,
                    Some("editorHasSelection") => When::EditorHasSelection,
                    Some(other) => {
                        problems.push(format!(
                            "メニュー {name} の when「{other}」は知らない条件です（使えるのは editorHasSelection）"
                        ));
                        continue;
                    }
                };
                context_items.push(ContextItem {
                    menu,
                    command: first + at,
                    when,
                });
            }
        }
        let (settings, setting_problems) = field::check(&manifest.contributes.settings);
        problems.extend(setting_problems.into_iter().map(|p| format!("設定の{p}")));
        let mut palettes = Vec::new();
        for def in &manifest.contributes.themes {
            if !palette::valid_name(&def.name) {
                problems.push(format!("配色の名前「{}」は使えません", def.name));
                continue;
            }
            let mut colors = BTreeMap::new();
            for (key, value) in &def.colors {
                if !palette::is_key(key) {
                    problems.push(format!(
                        "配色「{}」の {key} は知らない色の名前です",
                        def.name
                    ));
                } else if palette::parse_hex(value).is_none() {
                    problems.push(format!(
                        "配色「{}」の {key} の値 {value} は #rrggbb ではありません",
                        def.name
                    ));
                } else {
                    colors.insert(key.clone(), value.clone());
                }
            }
            palettes.push(CustomPalette {
                name: def.name.trim().to_owned(),
                base: def.base.clone(),
                colors,
            });
        }
        let mut code_blocks = Vec::new();
        for def in &manifest.contributes.code_blocks {
            let language = def.language.trim().to_ascii_lowercase();
            if language.is_empty()
                || !language
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '.'))
            {
                problems.push(format!(
                    "コードブロックの言語「{}」は使えません",
                    def.language
                ));
            } else if crate::embed::plugin::BUILTIN.contains(&language.as_str()) {
                problems.push(format!(
                    "コードブロックの言語 {language} は組み込みで描画するため使えません"
                ));
            } else if !runner {
                problems.push(format!(
                    "コードブロックの言語 {language} を描画する main のスクリプトも process もありません"
                ));
            } else if self
                .code_blocks
                .iter()
                .chain(code_blocks.iter())
                .any(|block: &CodeBlock| block.language == language)
            {
                problems.push(format!(
                    "コードブロックの言語 {language} は別のところで使われています"
                ));
            } else {
                code_blocks.push(CodeBlock {
                    plugin: index,
                    language,
                });
            }
        }
        let snippets: Vec<Snippet> = manifest
            .contributes
            .snippets
            .iter()
            .filter(|def| {
                let ok = !def.name.trim().is_empty() && !def.body.is_empty();
                if !ok {
                    problems.push("name か body の空のスニペットがあります".to_owned());
                }
                ok
            })
            .map(|def| Snippet {
                name: def.name.trim().to_owned(),
                prefix: def.prefix.split_whitespace().collect(),
                body: def.body.clone(),
            })
            .collect();
        for reason in problems {
            problem(reason);
        }
        self.commands.extend(commands);
        self.bindings.extend(bindings);
        self.context_items.extend(context_items);
        self.palettes.extend(palettes);
        self.snippets.extend(snippets);
        self.code_blocks.extend(code_blocks);
        self.plugins.push(Plugin {
            manifest,
            dir,
            script,
            process,
            settings,
        });
    }

    /// そのプラグインの操作（並びのまま）
    pub fn commands_of(&self, plugin: usize) -> impl Iterator<Item = (usize, &Command)> {
        self.commands
            .iter()
            .enumerate()
            .filter(move |(_, command)| command.plugin == plugin)
    }
}

/// `process` の `command` を読む。区切りを含めばフォルダの中のファイル、含まなければ PATH の名前
fn program_of(dir: &Path, command: &str) -> Option<Program> {
    let command = command.trim();
    if command.is_empty() {
        return None;
    }
    if command.contains(['/', '\\']) || Path::new(command).is_absolute() {
        return script_path(dir, command).map(Program::Bundled);
    }
    // フォルダの中に同じ名前のファイルがあればそちらを使う（`plugin.exe` のように書いたとき）
    match script_path(dir, command) {
        Some(path) => Some(Program::Bundled(path)),
        None => Some(Program::OnPath(command.to_owned())),
    }
}

/// `main` の道筋をフォルダの中のファイルにする。**外を指していたら `None`**
fn script_path(dir: &Path, main: &str) -> Option<PathBuf> {
    let relative = Path::new(main);
    if relative.is_absolute()
        || relative
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return None;
    }
    let path = dir.join(relative);
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(text: &str) -> Manifest {
        parse_manifest(text.as_bytes()).expect("読める")
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "{}-plugin-test-{name}-{}",
            crate::APP_NAME,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 書いたものが読め、省いたものは既定になる
    #[test]
    fn a_manifest_is_read_with_defaults() {
        let m = manifest(r#"{"id":"a.b","name":"A"}"#);
        assert_eq!(m.api_version, 1, "書いていなければ 1");
        assert!(m.main.is_none() && m.contributes.commands.is_empty());
        let m = manifest(
            "\u{feff}{\"id\":\"a\",\"name\":\"A\",\"contributes\":{\"themes\":[{\"name\":\"t\"}]}}",
        );
        assert_eq!(m.contributes.themes[0].base, "light", "BOM 付きも読める");
        assert!(parse_manifest(b"{").is_err());
        assert!(m.enabled_by_default, "省けば置いただけで有効");
    }

    /// 右クリックのメニューの項目が読め、知らない操作・条件は理由付きで捨てる
    #[test]
    fn context_menu_items_are_checked() {
        let mut catalog = Catalog::default();
        catalog.add(
            manifest(r#"{"id":"first","name":"F","contributes":{"commands":[{"id":"first.a","title":"A","snippet":"a"}]}}"#),
            PathBuf::from("first"),
        );
        catalog.add(
            manifest(
                r#"{"id":"m","name":"M","contributes":{
                "commands":[{"id":"m.enc","title":"符号化","snippet":"x"},{"id":"m.doc","title":"文書","snippet":"y"}],
                "menus":{
                  "editor/context":[{"command":"m.enc","when":"editorHasSelection"},{"command":"m.doc"},
                                    {"command":"first.a"},{"command":"m.doc","when":"nope"}],
                  "preview/context":[{"command":"m.doc"}]
                }
            }}"#,
            ),
            PathBuf::from("m"),
        );
        assert_eq!(
            catalog.context_items,
            vec![
                ContextItem {
                    menu: ContextMenu::Editor,
                    command: 1,
                    when: When::EditorHasSelection
                },
                ContextItem {
                    menu: ContextMenu::Editor,
                    command: 2,
                    when: When::Always
                },
                ContextItem {
                    menu: ContextMenu::Preview,
                    command: 2,
                    when: When::Always
                },
            ]
        );
        assert_eq!(
            catalog.problems.len(),
            2,
            "ほかのプラグインの操作・知らない条件: {:?}",
            catalog.problems
        );
    }

    /// 既定で無効のものは読み込まずに off へ置き、利用者の切り替えが既定値に勝つ
    #[test]
    fn switches_override_the_default() {
        let dir = temp_dir("switches");
        for (folder, json) in [
            ("a", r#"{"id":"p.on","name":"On"}"#),
            (
                "b",
                r#"{"id":"p.off","name":"Off","enabledByDefault":false,"main":"none.js"}"#,
            ),
        ] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            std::fs::write(dir.join(folder).join(MANIFEST), json).unwrap();
        }
        let catalog = load_dir(&dir);
        assert_eq!(catalog.plugins.len(), 1);
        assert_eq!(catalog.off.len(), 1);
        assert!(
            catalog.problems.is_empty(),
            "無効のものは検査しない（main が無くても問題にしない）"
        );
        let switches = Switches {
            enabled: vec!["p.off".to_owned()],
            disabled: vec!["p.on".to_owned()],
        };
        let catalog = load_dir_switched(&dir, &switches);
        assert_eq!(catalog.plugins.len(), 1);
        assert_eq!(catalog.plugins[0].manifest.id, "p.off");
        assert_eq!(catalog.off[0].0.id, "p.on");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 操作・打鍵・配色・スニペットが読め、決まりに合わないものは理由付きで捨てる
    #[test]
    fn contributions_are_checked() {
        let mut catalog = Catalog::default();
        catalog.add(
            manifest(
                r##"{"id":"x","name":"X","contributes":{
                "commands":[
                  {"id":"x.sign","title":"署名","snippet":"--"},
                  {"id":"x.run","title":"動かす"},
                  {"id":"bad id","title":"悪い"}
                ],
                "keybindings":[{"command":"x.sign","key":"Ctrl+Alt+S"},{"command":"y","key":"F5"}],
                "themes":[{"name":"砂","colors":{"ui.background":"#fdf6e3","nope":"#000000","ui.text":"red"}}],
                "snippets":[{"name":"注","prefix":" no te ","body":"> $0"},{"name":"","body":"x"}]
            }}"##,
            ),
            PathBuf::from("x"),
        );
        assert_eq!(catalog.plugins.len(), 1);
        assert_eq!(
            catalog.commands.len(),
            1,
            "main の無い操作と悪い id は捨てる"
        );
        assert_eq!(catalog.commands[0].action, Action::Snippet("--".to_owned()));
        assert_eq!(
            catalog.bindings,
            vec![Binding {
                command: 0,
                key: "Ctrl+Alt+S".to_owned()
            }]
        );
        assert_eq!(catalog.palettes[0].colors.len(), 1, "読める色だけ残す");
        assert_eq!(catalog.snippets.len(), 1);
        assert_eq!(catalog.snippets[0].prefix, "note", "略語の空白は除く");
        assert_eq!(catalog.problems.len(), 6, "{:?}", catalog.problems);
    }

    /// コードブロックの言語は小文字にそろえ、組み込み・重なり・スクリプトの無いものは捨てる
    #[test]
    fn code_blocks_are_checked() {
        let root = temp_dir("blocks");
        std::fs::write(root.join("main.js"), "").unwrap();
        let mut catalog = Catalog::default();
        catalog.add(
            manifest(
                r#"{"id":"a","name":"A","main":"main.js","contributes":{"codeBlocks":[
                {"language":"ABC"},{"language":"mermaid"},{"language":"abc"},{"language":"a b"}]}}"#,
            ),
            root.clone(),
        );
        catalog.add(
            manifest(r#"{"id":"b","name":"B","contributes":{"codeBlocks":[{"language":"x"}]}}"#),
            root.clone(),
        );
        assert_eq!(
            catalog.code_blocks,
            vec![CodeBlock {
                plugin: 0,
                language: "abc".to_owned()
            }]
        );
        assert_eq!(catalog.problems.len(), 4, "{:?}", catalog.problems);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 別のプログラムはフォルダの中か PATH の名前。main と同時なら main を使う
    #[test]
    fn processes_are_checked() {
        let root = temp_dir("process");
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join("bin").join("p.exe"), "").unwrap();
        std::fs::write(root.join("main.js"), "").unwrap();
        let mut catalog = Catalog::default();
        let add = |catalog: &mut Catalog, id: &str, extra: &str| {
            catalog.add(
                manifest(&format!(
                    r#"{{"id":"{id}","name":"N","contributes":{{"commands":[{{"id":"{id}.c","title":"C"}}]}},{extra}}}"#
                )),
                root.clone(),
            )
        };
        add(
            &mut catalog,
            "a",
            r#""process":{"command":"dotnet","args":["run","main.cs"]}"#,
        );
        add(&mut catalog, "b", r#""process":{"command":"bin/p.exe"}"#);
        add(&mut catalog, "c", r#""process":{"command":"../x.exe"}"#);
        add(
            &mut catalog,
            "d",
            r#""main":"main.js","process":{"command":"node"}"#,
        );
        assert_eq!(
            catalog.plugins[0].process,
            Some(Process {
                program: Program::OnPath("dotnet".to_owned()),
                args: vec!["run".to_owned(), "main.cs".to_owned()]
            })
        );
        assert_eq!(
            catalog.plugins[1]
                .process
                .as_ref()
                .map(|p| p.program.clone()),
            Some(Program::Bundled(root.join("bin").join("p.exe")))
        );
        assert!(catalog.plugins[2].process.is_none());
        assert!(catalog.plugins[3].process.is_none() && catalog.plugins[3].script.is_some());
        assert_eq!(catalog.commands.len(), 3, "c は受け持つものが無い");
        assert_eq!(catalog.problems.len(), 3, "{:?}", catalog.problems);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 知らない許可は問題に残す（プラグインは読む。知らない許可は処理系が使わせない）
    #[test]
    fn unknown_permissions_are_reported() {
        let mut catalog = Catalog::default();
        catalog.add(
            manifest(r#"{"id":"p","name":"P","permissions":["document.read","net"]}"#),
            PathBuf::from("p"),
        );
        assert_eq!(catalog.plugins.len(), 1);
        assert_eq!(catalog.problems.len(), 1);
        assert!(catalog.problems[0].reason.contains("net"));
    }

    /// id の重なり・新しすぎる版・悪い id は、プラグインごと読まない
    #[test]
    fn broken_plugins_are_skipped() {
        let mut catalog = Catalog::default();
        catalog.add(manifest(r#"{"id":"a","name":"A"}"#), PathBuf::from("a"));
        catalog.add(manifest(r#"{"id":"a","name":"A2"}"#), PathBuf::from("a2"));
        catalog.add(
            manifest(r#"{"id":"b","name":"B","apiVersion":99}"#),
            PathBuf::from("b"),
        );
        catalog.add(manifest(r#"{"id":"../c","name":"C"}"#), PathBuf::from("c"));
        catalog.add(manifest(r#"{"id":"d","name":" "}"#), PathBuf::from("d"));
        assert_eq!(catalog.plugins.len(), 1);
        assert_eq!(catalog.problems.len(), 4);
    }

    /// スクリプトはフォルダの中のものだけ。操作の id はプラグインをまたいでも重ねない
    #[test]
    fn scripts_stay_inside_the_folder() {
        let root = temp_dir("scripts");
        let one = root.join("1-one");
        let two = root.join("2-two");
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        std::fs::create_dir_all(root.join("3-empty")).unwrap();
        std::fs::write(one.join("main.js"), "").unwrap();
        std::fs::write(
            one.join(MANIFEST),
            r#"{"id":"one","name":"1","main":"main.js","contributes":{"commands":[{"id":"c","title":"C"}]}}"#,
        )
        .unwrap();
        std::fs::write(
            two.join(MANIFEST),
            r#"{"id":"two","name":"2","main":"../1-one/main.js","contributes":{"commands":[{"id":"c","title":"C","snippet":"x"}]}}"#,
        )
        .unwrap();
        let catalog = load_dir(&root);
        assert_eq!(
            catalog.plugins.len(),
            2,
            "名前の順に読む・定義の無いフォルダは飛ばす"
        );
        assert_eq!(catalog.plugins[0].script, Some(one.join("main.js")));
        assert_eq!(catalog.plugins[1].script, None, "外は指せない");
        assert_eq!(catalog.commands.len(), 1, "同じ操作の id は先のものだけ");
        assert_eq!(catalog.commands[0].action, Action::Script);
        assert_eq!(catalog.problems.len(), 2, "{:?}", catalog.problems);
        assert!(load_dir(&root.join("none")).plugins.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}

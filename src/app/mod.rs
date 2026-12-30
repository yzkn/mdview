//! アプリ層。状態・メッセージ・更新（§13.1）。
//!
//! 窓 1 つぶんの状態（文書・エディタ・プレビュー・設定・ダイアログ）を持ち、
//! `update` でメッセージを受けて状態を変える。画面の組み立ては `view`。
//!
//!   - 起動引数は `window::parse_launch`（ファイル・`-g`・`-r`・`-t`）
//!   - **本文を書き換える入口は `apply_edits` 1 つ。** 読み取り専用（v2.1.3）も
//!     ここと `save_now`（上書き）・画像の貼り付けで断る
//!   - 試験の口（`--automation`）は `automation`

use iced::widget::{button, column, container, row, text};
use iced::{Element, Length, Task};

use std::path::Path;

use crate::document::{history, Document};
use crate::embed::{DiagramRenderer, Dispatch, EmbedPool, ImageRenderer, MathRenderer};
use crate::io::settings::{Settings, ThemePreference};
use crate::layout::{Metrics, ScrollAnchor};
use crate::render::SaveAs;
pub use export_dialog::{Format, RangeKind};
pub use file::Answer;
use file::{decide, needs_save_as, DocumentMeta, Next, Pending};
pub use menu::Menu;
// 常駐とクイックメモ（v5.2.0 R-12）
mod cursor;
mod resident_view;
// 検索バーの状態（§8.2）
mod search;
// エディタとプレビューの対応づけ（§16.14）
mod sync;
// 出力範囲のダイアログ（SCR-005）
mod export_dialog;
// メニューの中身（§7.2）
pub mod menu;
// 画面に出す知らせ
mod notice;
// 選択（§4.4 / §4.6）
pub(crate) mod selection;
// ステータスバーの中身（§7.4）
mod status;
// 窓の題名とステータスバーの書式（v2.2.0）
mod template;
// 起動時に開くファイルを、窓と GPU の準備と並べて読む（v2.2.2）
pub mod preload;
// ファイル選択ダイアログの組み立て（§14.1）
mod browser;
mod picker;
// 目次の中身（受入条件 §23.1）
mod toc;
// 文書の状態とファイル操作の判断（§18.2）
mod file;
mod follow;
// v2.1.0
// キー割り当て（R-10）
pub mod keymap;
// プラグイン（plugin.json の操作・打鍵・配色・スニペット）
pub(crate) mod plugins;
// 付属のプラグイン（実行ファイルに埋めたもの）
mod bundled_plugins;
// プラグインの入力フォームと設定（API 2）
pub(crate) mod plugin_form;
// プラグインのスクリプト（JavaScript。専用の糸で動かす）
mod plugin_script;
// 別のプロセスで動くプラグイン（C# など。標準入出力で JSON をやりとりする）
mod plugin_process;
// 見出しの折りたたみ（R-20）。描画層も段と行の読み替えに使う
pub(crate) mod fold;
// 編集の補助（R-06 / R-14 / R-15 / R-16 / R-17）
mod features;
// 移動（R-07 / R-18 / R-19 / R-20）
mod navigation;
// 窓とファイルの見張り（R-02 / R-05 / R-08 / R-09 / R-21 / R-22）
mod window;
// 設定画面（R-03）
mod settings_view;
// 文字コード・改行コードのダイアログ（R-04）
mod encoding_dialog;
// 設定画面の「自分の配色」（v2.3.0 R-05）
mod palette_view;
// 目 grep（v2.3.0 R-05）
mod eyegrep;
// Fluent Design を考えた光と影（v2.3.0 R-12）
pub(crate) mod fluent;
// OS に寄せた見た目（v3 R-07）
pub(crate) mod look;
// 背景画像（v2.4.0 R-01）
mod backdrop_view;
// Mica 風の地（v2.4.0 R-05）
mod mica_view;
// Acrylic（後ろのウィンドウを透かす。Windows 11）
pub mod acrylic;
// MCP サーバーからの頼みに答える（v2.4.0 R-06 6b）
mod ipc_view;
// 設定画面の「MCP」（v2.4.0 R-06 6c）
mod mcp_settings;
pub(crate) use ipc_view::position_of;
// コマンドパレット（v2.4.0 R-02）
mod command_palette;
// 打鍵の一覧（v3 R-16）
mod key_list;
// メニューの幅を中身に合わせる（v3 R-04）
mod menu_width;
// メニューの階層（v3 R-05）
mod menu_view;
// macOS では OS のメニュー（v3 R-06）
mod native_menu;
pub use menu_view::MenuKey;
// 選ばずに行ごと切り取る・写す（v3 R-17）
mod line_copy;
// プレビューから編集の行へ・キャレットを追う（v2.4.0 R-03）
mod preview_jump;
// 図を拡大して見る・PNG で写す（v2.4.0 R-04）
mod figure_view;
pub use figure_view::FigureMessage;
// コードスニペット（v2.3.0 R-08 / R-09）
mod egg;
mod marp_assist;
mod present;
pub(crate) mod reading;
mod slides;
mod snippets;
mod structure;
// 表と図・数式を直す（v2.5.1 R-01）
mod table;
mod tidy;
mod url_open;
// AI パネル（v4.0.0）
pub mod ai;
mod ai_view;
// 一般的なエディタに揃える編集の手助け（v3.4.0）
pub mod aids;
// 設定画面の v3.5.0 の手助けの項目
mod aid_settings_view;
mod wysiwyg;
// 目次を作る・見出しに番号を振る（v2.3.0 R-10）
mod doc_toc;
pub use doc_toc::TocCommand;
// Markdown の検査（v2.3.0 R-11）
mod lint_view;
pub use lint_view::LintMessage;
// 試験用の操作口（GUI 自動テスト。`--automation` のときだけ働く）
pub(crate) mod automation;
// diff の画面（v2.3.0 R-02）
pub mod diff;

pub use crate::edit::navigate::Seek;
pub use encoding_dialog::{EncodingAction, EncodingChoice};
pub use features::{ClipImage, FormatKind};
// 使っているソフトウェアの著作権表示（v2.6.0 R-01）
mod licenses;
pub use licenses::{AboutItem, AboutLicense};
// `<details>` を開く・畳む（v2.9.0 R-03）
mod details;
// ファイルごとの位置の記憶（v3 R-10）
mod positions;
// マルチカーソル（v3 R-11）
mod multi;
// 大きすぎるファイル（v3 R-12）
mod large;
// 図のファイルを描いて開く（v3 R-13）
mod file_figure;
// 権限の要る場所への保存（v3 R-14）
mod elevated_save;
// 外で変わったファイルの扱い（v5.0.0）
mod external;
use elevated_save::readonly_attribute;
pub use elevated_save::ElevatedSave;
pub use external::{ConflictAnswer, Reloaded};
pub use file_figure::FileFigureMessage;
// frontmatter の欄（v2.6.0 R-03）
mod front_panel;
pub use front_panel::FrontAction;
// フォルダーの比較・3 つのファイルのマージ（v2.6.0 R-04）
mod folder_compare;
mod folder_search;
mod merge_compare;
pub use folder_compare::FolderMessage;
pub use folder_search::FolderSearchMessage;
pub use merge_compare::MergeMessage;

/// 本文に重ねて、ドラッグで動かせるもの（v3.5.1）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    /// 検索窓（右上の角から）
    Search,
    /// 通知（右下の角から）
    Notice,
}

/// 検索窓のずれを本文の領域に収める（v3.5.1）。**窓はまるごと領域の中に**、上下は少なくとも上端の帯が見えるように
fn clamp_search_offset((x, y): (f32, f32), area: iced::Size, width: f32) -> (f32, f32) {
    (
        x.clamp(0.0, (area.width - width - 12.0).max(0.0)),
        y.clamp(0.0, (area.height - OVERLAY_VISIBLE).max(0.0)),
    )
}

/// 通知のずれを本文の領域に収める（v3.5.1）。右に字の幅（200px）を残し、上下は少なくとも一部が見えるように
fn clamp_notice_offset((x, y): (f32, f32), area: iced::Size) -> (f32, f32) {
    (
        x.clamp(0.0, (area.width - 200.0).max(0.0)),
        y.clamp(0.0, (area.height - OVERLAY_VISIBLE).max(0.0)),
    )
}

/// ずらしても見えている高さ（v3.5.1）
const OVERLAY_VISIBLE: f32 = 40.0;

/// 検索の相手（v2.8.0 R-02）。比べる画面では、いま入力のある面を探す
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SearchTarget {
    /// 編集中の文書
    #[default]
    Main,
    /// 2 面の比較の左・右
    Diff(crate::diff::Side),
    /// 1 列に混ぜた比較
    Unified,
    /// マージの面
    Merge(merge_compare::MergePane),
}
pub use look::ui_font;
pub use settings_view::{SettingChange, SettingsPage};

/// 見た目の組を決める（v3 R-07。起動時）
pub fn use_look(os: bool) {
    look::set(look::Look::chosen(os));
}

/// 新しい窓を起こす（常駐するプロセスから。v5.2.0 R-12）
pub fn spawn_window(path: Option<&Path>) -> std::io::Result<u32> {
    window::spawn(path, false, false)
}
pub use window::{focus_existing_on_launch, initial as initial_window, FileStamp, OpenNext};

use crate::render::{
    Action, Divider, EditorState, EditorView, FileCommand, ImeAction, Message, PreviewAction,
    PreviewState, PreviewView, ViewMode,
};

/// 目次の幅の下限・上限（px）。**設定ファイルが受け付ける範囲と揃える**（§13.5）。
/// 揃えないと、掴んで広げた幅が次回起動時に捨てられる
const TOC_MIN_WIDTH: f32 = 120.0;
const TOC_MAX_WIDTH: f32 = 800.0;

/// 分割比の下限・上限。同じく設定ファイルの範囲に揃える
const SPLIT_MIN: f32 = 0.1;
const SPLIT_MAX: f32 = 0.9;

/// 表示倍率の下限・上限（§4.13）。
///
/// **設定ファイルの検査と同じ範囲にする**（`io::settings`）。
/// 片方だけ広げると、手で書いた値を画面から戻せなくなる
pub const ZOOM_MIN: f32 = 0.5;
pub const ZOOM_MAX: f32 = 3.0;

/// 選べる倍率。**連続では動かさない。**
///
/// 1% ずつ動かすと、押した回数と見た目が結びつかない
const ZOOM_STEPS: [f32; 9] = [0.5, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 2.0, 3.0];

/// いまの倍率の 1 つ上（`up`）／下を返す。
///
/// **端では止まる。** 押し続けても範囲の外へは出ない
fn next_zoom(current: f32, up: bool) -> f32 {
    const EPS: f32 = 0.001;
    if up {
        ZOOM_STEPS
            .iter()
            .find(|step| **step > current + EPS)
            .copied()
            .unwrap_or(ZOOM_MAX)
    } else {
        ZOOM_STEPS
            .iter()
            .rev()
            .find(|step| **step < current - EPS)
            .copied()
            .unwrap_or(ZOOM_MIN)
    }
}

/// 検索の入力欄の識別子。`Ctrl + F` で焦点を移すために要る
/// 行番号の入力欄。
fn goto_input_id() -> iced::advanced::widget::Id {
    iced::advanced::widget::Id::new("goto-input")
}

fn search_input_id() -> iced::advanced::widget::Id {
    iced::advanced::widget::Id::new("search-input")
}

/// 自前のファイル選択の入力欄。
fn browser_input_id() -> iced::advanced::widget::Id {
    iced::advanced::widget::Id::new("browser-input")
}

/// 見出しの絞り込みの入力欄（R-18）。
fn heading_picker_id() -> iced::advanced::widget::Id {
    iced::advanced::widget::Id::new("heading-picker-input")
}

/// 目次の絞り込みの入力欄（R-18）。
fn toc_filter_id() -> iced::advanced::widget::Id {
    iced::advanced::widget::Id::new("toc-filter-input")
}

/// 設定で選んだフォント名を、iced が受け取れる形にする（R-11）。
///
/// **iced はフォント名を `&'static str` で受ける。** 名前ごとに一度だけ
/// 留め置き、同じ名前では使い回す（打つたびに漏らさない）
fn font_named(name: &str) -> iced::Font {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static NAMES: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let names = NAMES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut names = names
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let leaked = *names
        .entry(name.to_owned())
        .or_insert_with(|| Box::leak(name.to_owned().into_boxed_str()));
    iced::Font::with_name(leaked)
}

/// 知らせに出すパスの長さ（文字）。**これを超えたら真ん中を省く**
const NOTICE_PATH_CHARS: usize = 60;
/// 検索の欄の高さの上限（v3.5.1。8 行ほど。超えたら欄の中で送る）
const SEARCH_BOX_MAX_HEIGHT: f32 = 8.0 * 17.0 + 8.0;

/// 検索の欄の中身（改行は LF にそろえる。貼り付けた CRLF も本文の改行に当たるように）
fn search_box_text(content: &iced::widget::text_editor::Content) -> String {
    content.text().replace("\r\n", "\n").replace('\r', "\n")
}

/// 検索の欄の打鍵（v3.5.1）。**Esc・F キーは欄で受けない**（検索を閉じる・F3 で次へ）。
/// 1 行のときの ↑ / ↓ も受けない（履歴をたどる）
fn search_box_binding(
    press: iced::widget::text_editor::KeyPress,
    single: bool,
) -> Option<iced::widget::text_editor::Binding<Message>> {
    use iced::keyboard::key::Named;
    use iced::keyboard::Key;
    match press.key.as_ref() {
        Key::Named(
            Named::Escape
            | Named::F1
            | Named::F2
            | Named::F3
            | Named::F4
            | Named::F5
            | Named::F6
            | Named::F7
            | Named::F8
            | Named::F9
            | Named::F10
            | Named::F11
            | Named::F12,
        ) => None,
        Key::Named(Named::ArrowUp | Named::ArrowDown) if single && press.modifiers.is_empty() => {
            None
        }
        _ => iced::widget::text_editor::Binding::from_key_press(press),
    }
}

/// 本文の右上に重ねる検索の欄の幅（v3.5.1。窓が狭ければ縮める）
const SEARCH_WIDTH: f32 = 440.0;
/// 本文の右下に重ねる通知の幅の上限（v3.5.1）
const NOTICE_WIDTH: f32 = 520.0;

/// 分割比を動かすときの、想定しうる最小の幅（px）。
///
/// **0 除算を避ける。** 窓が極端に狭いときでも比率は動かせる必要がある
const MIN_SPLIT_AREA: f32 = 200.0;

pub struct App {
    document: Document,
    editor: EditorState,
    preview: PreviewState,
    mode: ViewMode,
    /// 文書の素性（パス・書式・未保存フラグ）
    meta: DocumentMeta,
    /// 未保存の確認を出している最中の操作（§18.2）
    pending: Option<Pending>,
    /// 画面に出す知らせ（読み込み・保存・出力の結果）
    notice: Option<notice::Notice>,
    /// 確認ダイアログの答え（保留中の操作へ渡す）
    queued_answer: Option<Answer>,
    /// 未保存の確認を出しているか（§18.2 / SCR-004）
    confirming: bool,
    /// 保存される設定（§13.5）
    settings: Settings,
    /// OS の外観が暗いか。**起動時に 1 度だけ見る**
    ///
    /// iced は OS のテーマを内部で追うが、アプリへ渡す口が無い。
    /// §10.4 は「検知できない環境では次回起動時に反映する」
    /// としており、その扱いに寄せる
    system_dark: bool,
    /// 設定を変えた時刻。**1 秒のデバウンスで書く**（§13.5）
    settings_touched: Option<std::time::Instant>,
    metrics: Metrics,
    /// 自前のファイル選択を出している最中（§14.1 の退避路）
    browser: Option<browser::Browser>,
    /// その答えを返す口。**一度だけ送る**
    browser_reply: Option<iced::futures::channel::oneshot::Sender<Option<std::path::PathBuf>>>,
    /// スクロール性能の計測（`--bench-scroll`）。設計メモ PERF-02
    bench: Option<Bench>,
    /// 図・数式・画像の非同期描画（§4.3）
    embeds: EmbedPool,
    /// 目次の中身。**編集のたびに作り直さない**（閉じている間は空）
    toc: Vec<toc::Entry>,
    /// いまのウィンドウ幅。つまみの px を比率へ直すために持つ
    window_width: f32,
    /// 検索の状態（§8.2）
    search: search::SearchState,
    /// 出力の進み具合（§17.10）。出力中だけ入る
    export: Option<ExportJob>,
    /// 出力範囲を選んでいる最中（SCR-005）
    export_dialog: Option<export_dialog::ExportDialog>,
    /// 保存先を聞いたあと、保留していた操作へ戻るか
    resume_after_save: bool,
    /// 取り消しとやり直し（§4.7）
    history: crate::document::history::History,
    /// 前回の異常終了で残ったもの（§18.3）。**答えるまで本文を触らせない**
    draft: Option<crate::io::recover::Draft>,
    /// 最後に編集した時刻。**止まってから書き出す**ための印（§18.3）
    draft_touched: Option<std::time::Instant>,
    /// 行番号を聞く欄（`None` なら出していない）
    goto: Option<String>,
    /// いま押されている修飾キー（§10.40）。
    ///
    /// **`on_submit` は修飾キーを運ばない**ため、別に覚えておく
    modifiers: iced::keyboard::Modifiers,
    /// 検索バーへ焦点があるか（§10.40）。
    ///
    /// **アプリが持つ。** iced の焦点だけに任せると、本文を触っても
    /// 入力欄が焦点を持ったままになり、打鍵が両方へ届く
    search_focused: bool,
    /// 検索の相手（v2.8.0 R-02。比べる画面ではいま入力のある面）
    search_target: SearchTarget,
    /// 開いているファイルメニューの折りたたみ
    open_submenu: Option<menu::Submenu>,
    /// メニューの中でいまいる行（v3 R-05。矢印と乗った所で動く）
    menu_cursor: Option<menu_view::MenuCursor>,
    /// 乗ってから下の階層を切り替えるまでの待ち（v3 R-05。切り替える先と時刻）
    menu_pending: Option<(Option<menu::Submenu>, std::time::Instant)>,
    /// メニューの欄を巻き上げた量（v3.5.1。上の階層・下の階層。下の階層の欄を見出しの行に揃えるのに使う）
    menu_scroll: (f32, f32),
    /// メニューの欄の `▲` `▼` に乗っているか（`(下の階層か, 上か)`。v3.5.1）
    menu_arrow: Option<(bool, bool)>,
    /// 出している通知の文と、数え始めた時刻（v3.5.1。自動で消す）
    notice_since: Option<(String, std::time::Instant)>,
    /// 通知にマウスを乗せているか（v3.5.1）
    notice_hover: bool,
    /// ポインタの下のリンクの行き先（v3.5.1。本文の左下に出す）
    link_hover: Option<String>,
    /// 変数付きコピー・機密値のマスク・リンク先のプレビュー（v5.1.0 R-05〜R-07）
    reading: reading::ReadingState,
    /// 末尾への追従（v5.2.0 R-08）
    follow: follow::Follow,
    /// 検索の欄の中身（v3.5.1。複数行を打てる。正は `search.query`。ずれたら出口で作り直す）
    search_box: iced::widget::text_editor::Content,
    /// 検索窓・通知をドラッグしているか（v3.5.1。種類と、最後に見たマウスの位置）
    overlay_drag: Option<(OverlayKind, Option<iced::Point>)>,
    /// 置換の欄の中身（v3.5.1。正は `search.replacement`）
    replace_box: iced::widget::text_editor::Content,
    /// OS のメニュー（v3 R-06。macOS だけ）。中身の写し・押された項目のメッセージ・受け持つ打鍵
    native_signature: String,
    native_messages: std::collections::HashMap<String, Message>,
    native_taken: std::collections::HashSet<String>,
    #[cfg(target_os = "macos")]
    native_menu: Option<crate::native_menu_mac::NativeMenu>,
    /// 開いているメニュー。**1 つだけ開く**
    open_menu: Option<menu::Menu>,
    /// 右クリックのメニューを出す所（窓の中の位置。右クリックのメニューを開いている間だけ使う）
    context_at: iced::Point,
    /// いまのウィンドウの高さ。右クリックのメニューを窓の下端からはみ出させないために持つ
    window_height: f32,
    /// About を出しているか
    about_open: bool,
    /// About の「使っているソフトウェア」の絞り込みと、選んだもの（v2.6.0 R-01）
    about_filter: String,
    about_pick: Option<AboutItem>,
    /// frontmatter の欄（v2.6.0 R-03）
    front: front_panel::FrontPanel,
    /// `<details>` の開き方（v2.9.0 R-03）
    details: details::DetailsState,
    /// Markdown 以外のファイルの言語（v2.8.0 R-01。設定で切っている・分からないなら `None`）と上限（バイト）、
    /// 編集画面の着色の覚え
    code_language: Option<String>,
    code_limit: usize,
    code_cache: crate::render::syntax::CodeCache,
    /// ダイアログを出している最中か。
    ///
    /// **UI は止まらない**（§10.31）ので、押しっぱなしで 2 つ開けてしまう。
    /// 開いている間はファイル操作の口を閉じる
    picking: bool,

    // --- v2.1.0 ---
    /// キー割り当て（R-10）
    keymap: keymap::Keymap,
    /// 読み込んだプラグイン
    plugins: plugins::Plugins,
    /// スクリプトを動かす糸（初めて動かすときに起こす）
    plugin_host: Option<plugin_script::Host>,
    /// スクリプトが動いている最中か（終わるまで次を受けない）
    plugin_running: bool,
    /// スクリプトのログ（新しいものが後ろ）
    plugin_logs: Vec<String>,
    /// スクリプトを動かしてよいかを聞いている最中
    plugin_confirm: Option<plugins::PluginConfirm>,
    /// スクリプトが出したパネル
    plugin_panel: Option<plugins::Panel>,
    /// スクリプトが出した入力フォーム・プラグインの設定
    plugin_form: Option<plugin_form::Form>,
    /// AI パネル（v4.0.0）
    ai: ai::AiPanel,
    /// 畳んでいる見出し（ブロックの番号。R-20）
    folded: std::collections::BTreeSet<u64>,
    /// 隠している行
    folds: fold::FoldMap,
    /// 見出しの一覧（折りたたみと開閉の印に使う）
    fold_headings: Vec<fold::Heading>,
    /// 右端での折り返し（v2.2.0）。**折り返していないときは `None`**
    wrap: Option<crate::render::wrap::Wrap>,
    /// 作ったときの鍵（どれかが変われば作り直す）
    wrap_key: Option<crate::render::wrap::WrapKey>,
    /// 折り返しの表を作ってから書き換えた行（`(最初の行, 消した行の数, 入れた行の数)`。v3 R-12）。
    /// **表を作り直さず、この行だけを数え直す**（`sync_wrap`）
    wrap_edits: Vec<(usize, usize, usize)>,
    /// 図のファイル（`.mmd`・`.svg`）をプレビューの欄に描いたもの（v3 R-13）
    file_figure: Option<file_figure::FileFigure>,
    /// 権限を上げて保存している最中か（v3 R-14）。`Some(true)` なら、書けたら保留していた操作を続ける
    elevating: Option<bool>,
    /// 1 段に入る桁。**エディタが測って知らせてくる**（幅を知るのは描画層だけ）
    wrap_columns: Option<usize>,
    /// プレビューで選んだ文字（v2.2.0）。**最後に触ったのがプレビューのときだけ**写す
    preview_selection: Option<String>,
    /// 最後に行ごとに写した字（v3 R-17）。**貼る字がこれと同じなら行の頭に貼る**
    line_clip: Option<String>,
    /// 小窓を開いている図・数式（原文の頭と、前に描けた原文。v2.5.1 R-01）
    figure_hold: Option<(usize, String)>,
    /// 中で打った表（原文の頭。桁をそろえ直す設定のとき、キャレットが出たらそろえる。v2.5.1 R-01）
    table_touched: Option<usize>,
    /// 最後に見た文書の版（表で打ったかを見分ける）
    table_seen: Option<u64>,
    /// 起動時のファイルを裏で読んでいる最中か（v2.2.2。`preload`）。
    ///
    /// **この間は本文を書き換えず、上書き保存もしない**（空の本文で元のファイルを上書きしない）
    preloading: bool,
    /// 読み終わってから行く行（`-g`。v2.2.2）
    pending_goto: Option<usize>,
    /// 設定画面（R-03）
    settings_screen: Option<settings_view::SettingsScreen>,
    /// 文字コード・改行コードのダイアログ（R-04）
    encoding_dialog: Option<encoding_dialog::EncodingDialog>,
    /// diff の画面（v2.3.0 R-02）
    diff_screen: Option<diff::DiffScreen>,
    /// フォルダーの比較・3 つのファイルのマージの画面（v2.6.0 R-04）
    folder_screen: Option<folder_compare::FolderScreen>,
    /// フォルダーの検索の画面（v5.3.0 R-14）と、前に使った条件
    folder_search: Option<folder_search::FolderSearch>,
    folder_search_last: folder_search::Query,
    merge_screen: Option<merge_compare::MergeScreen>,
    /// 外（ほかの窓・試験の口）から比べ方が変わったか（v2.3.0 R-02）。**`update` の出口で比べ直す**
    diff_resync: bool,
    /// Marp の文書のスライド（v2.4.0 R-07 7a）。**本文の版が変わったら作り直す**（`sync_deck`）
    deck: Option<crate::marp::Deck>,
    /// `deck` を作ったときの本文の版と設定（作り直すかの目印）
    deck_stamp: Option<(u64, bool)>,
    /// 1 枚の高さと枠の間（プレビューが測った値。見えていないスライドの見積もりに使う）
    slide_pitch: f32,
    /// 打っている所の候補（v2.4.0 R-07 7b）と、決め直すかの目印・Esc で閉じたときの目印
    completion: Option<marp_assist::Completion>,
    completion_key: Option<marp_assist::CompletionKey>,
    completion_dismissed: Option<marp_assist::CompletionKey>,
    /// 発表している最中（v2.4.0 R-07 7c）
    presenting: Option<present::Presenting>,
    /// 保存してあるファイルの大きさ（v2.5.0 R-02）。**点滅の刻みで読み直す**（描くたびにディスクを見ない）
    saved_bytes: Option<u64>,
    /// About のイースターエッグ（v2.5.0 R-04）
    egg: egg::EggState,
    /// 「URL を開く」の窓（v2.4.0 R-09）と、URL から開いたので読み取り専用にしたか
    url_dialog: Option<url_open::UrlDialog>,
    read_only_by_url: bool,
    /// 目 grep の探すもの（v2.3.0 R-05）。**`update` の出口で、一覧が変わったときだけ作り直す**
    eye: eyegrep::EyeCompiled,
    /// 背景画像の読み込みの様子（v2.4.0 R-01）
    backdrop: backdrop_view::BackdropImage,
    /// Mica 風の地（v2.4.0 R-05）
    mica: mica_view::MicaState,
    /// Markdown の検査の結果と一覧の窓（v2.3.0 R-11）
    lint: lint_view::LintState,
    /// スニペットの入力位置を移っている最中（v2.3.0 R-08）
    snippet_session: Option<snippets::Session>,
    /// 編集の手助けの状態（v3.4.0。括弧の強調・自動で閉じた印・検索の履歴など）
    aids: aids::AidState,
    /// スニペットの一覧の欄（絞り込みの文字。出していなければ `None`）
    snippet_picker: Option<String>,
    /// コマンドパレットの絞り込みの文字（開いているときだけ。v2.4.0 R-02）
    command_palette: Option<String>,
    /// コマンドパレットを打鍵の一覧（`F1`）として開いているか（v3.5.1。v3 R-16 の一覧を統合）
    palette_keys: bool,
    /// MCP から頼まれた確認（v2.4.0 R-06 6c）
    mcp_confirm: Option<ipc_view::McpConfirm>,
    /// 図を拡大して見る画面（v2.4.0 R-04）と、描く依頼の番号
    figure: Option<figure_view::FigureScreen>,
    figure_generation: u64,
    /// 設定画面で直しているスニペットの中身（`text_editor` の状態。複製できないので画面の状態とは別に持つ）
    snippet_body: Option<iced::widget::text_editor::Content>,
    /// どのファイルの部分を当てるか選んでもらっている最中のパッチ（v2.3.0 R-04 D-6）
    patch_choice: Option<Vec<crate::diff::patch::FilePatch>>,
    /// diff の面の文書を本文と入れ替えている最中か（`App::in_pane`）。
    /// **立っている間は、退避・自動保存・目次など本文にしか関わらない後始末をしない**
    diff_own: bool,
    /// 自前のファイル選択で選んだ文字コード（R-04）。**答えと一緒に使う**
    browser_choice: Option<BrowserChoice>,
    /// 見出しの絞り込み（R-18）
    heading_picker: Option<navigation::HeadingPicker>,
    /// 目次の絞り込み（R-18）
    toc_filter: String,
    /// 参照・リンク切れの一覧（R-07 / R-19）
    results: Option<navigation::Results>,
    /// いま最前面か（R-02）
    on_top: bool,
    /// 集中モードか（v2.3.0 R-13）。**全画面にして本文だけを出す**
    focus_mode: bool,
    /// 集中モードに入る前に最大化していたか（終わるときに覚える窓の様子）
    focus_was_maximized: bool,
    /// 読み取り専用か（v2.1.3）。**本文も元のファイルも書き換えない**
    read_only: bool,
    /// 窓の位置と大きさ（R-05 の「前回終了時」に使う）
    window_position: Option<iced::Point>,
    window_size: Option<iced::Size>,
    maximized: bool,
    /// 外での変更の見張り（R-21）
    watch: window::Watch,
    /// 外の変更を読み直している最中か（キャレットを保つ）
    reloading: bool,
    /// 保存先が外で変わっていて、答えを待っている（v5.0.0 R-01）
    save_conflict: Option<external::SaveConflict>,
    /// 利用者が指定して開いた文字コード（v5.0.0 R-03。読み直すときにも使う）と、読み込み中のもの
    forced_encoding: Option<crate::io::Encoding>,
    forced_next: Option<crate::io::Encoding>,
    /// 最後に読み直した時刻（v5.0.0 R-02。ステータスバーに出す）
    reloaded_at: Option<chrono::DateTime<chrono::Local>>,
    /// 外で変わった行の印（v5.0.0 R-03）
    external_marks: Option<external::ExternalMarks>,
    /// 最後に編集した時刻（自動保存。R-22）
    autosave_touched: Option<std::time::Instant>,
    /// 最後にディスクと揃えたときの設定（v2.1.0）。
    ///
    /// **これと比べて変わった項目だけを書く。** 窓は別のプロセスで動くため、
    /// 丸ごと書くと他の窓の変更を古い値で上書きする
    settings_baseline: Settings,
    /// 設定ファイルの印（中身の要約）。**他の窓が書いたことに気づくため**に持つ
    settings_stamp: Option<u64>,
    /// ファイルごとの位置の記憶（v3 R-10）。**戻す直前にファイルから読み直す**（ほかの窓の記憶も取り込む）。試験ではファイルを使わない
    positions: crate::io::positions::Positions,
    /// マルチカーソル（v3 R-11）: 自分で当てている間か（**ほかの道の編集なら追加のキャレットを消す**。位置が古くなるため）
    multi_applying: bool,
    /// `Ctrl` + クリックの前の選択（続けてダブルクリックで語を足すときに戻す。v3 R-11）
    caret_snapshot: Option<Vec<multi::Sel>>,
    /// 「同じ語を選ぶ」をキャレットの語から始めたときの範囲と、語単位で探すか（v3 R-11）
    occurrence_seed: Option<std::ops::Range<usize>>,
    occurrence_whole: bool,
    /// 大きすぎるファイル（v3 R-12）: 先頭だけを開いたので読み取り専用にしたか（全部を開いたら外す）
    truncation_lock: bool,
    /// 「全部を開く」を押して、確認を出しているか
    whole_confirm: bool,
    /// この窓へファイルを落としたか（2 つ目からは別の窓。R-09）
    dropped_here: bool,
    /// 試験用の操作口を開いているか（`--automation`）
    automation: bool,
    /// この窓が起こした窓のプロセス番号（R-09。試験の口が見分けるため）
    spawned: Vec<u32>,
    /// 試験の口のときに、開かずに覚えた外の先（URL・ファイル）
    external_opens: Vec<String>,
}

/// 自前のファイル選択で選んだ文字コード（R-04）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BrowserChoice {
    /// 開くとき（`None` は判定に任せる）
    open: Option<crate::io::Encoding>,
    /// 保存するとき
    save: Option<(crate::io::Encoding, bool, crate::io::LineEnding)>,
}

/// 動いている出力 1 件。
///
/// **原子変数で受け渡す。** 進み具合は 1 秒に何度も変わるので、
/// メッセージにすると画面の更新がそれだけで埋まる
struct ExportJob {
    done: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    total: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    started: std::time::Instant,
    /// 出すもの（表示する文字と、終わったときの知らせが違う）
    format: Format,
    /// プリンターへ送っている（印刷だけ。v5.2.0 R-13）
    sending: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl ExportJob {
    fn new(format: Format) -> Self {
        use std::sync::atomic::{AtomicBool, AtomicUsize};
        use std::sync::Arc;
        Self {
            done: Arc::new(AtomicUsize::new(0)),
            total: Arc::new(AtomicUsize::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
            started: std::time::Instant::now(),
            format,
            sending: Arc::new(AtomicBool::new(false)),
        }
    }

    /// 画面に出す文字（§17.10 の「x / y ページ」と経過時間）。
    fn label(&self) -> String {
        use std::sync::atomic::Ordering;
        let done = self.done.load(Ordering::Relaxed);
        let total = self.total.load(Ordering::Relaxed);
        let elapsed = self.started.elapsed().as_secs_f64();
        let doing = match self.format {
            Format::Print if self.sending.load(Ordering::Relaxed) => "プリンターへ送っています…",
            Format::Print => "印刷を準備しています…",
            _ => "PDF を出力しています…",
        };
        if total == 0 {
            // 割り付けの前。**ページ数はまだ分からない**
            format!("{doing} 準備中（{elapsed:.1} 秒）")
        } else {
            format!("{doing} {done} / {total} ページ（{elapsed:.1} 秒）")
        }
    }

    fn watch(&self) -> ExportWatcher {
        ExportWatcher {
            done: self.done.clone(),
            total: self.total.clone(),
            cancel: self.cancel.clone(),
        }
    }
}

/// ワーカーから進み具合を書き込む口。
struct ExportWatcher {
    done: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    total: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl crate::export::ExportWatch for ExportWatcher {
    fn total(&self, pages: usize) {
        self.total
            .store(pages, std::sync::atomic::Ordering::Relaxed);
    }

    fn done(&self, pages: usize) {
        self.done.store(pages, std::sync::atomic::Ordering::Relaxed);
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// スクロール計測の状態。
///
/// **PoC（§6.2）と同じ条件**にして直接比較できるようにする。
/// 1 フレーム 7 行ずつ送り、15 秒間続ける。
struct Bench {
    started: std::time::Instant,
    ticks: u64,
    frames: std::cell::Cell<u64>,
    /// 1 打鍵ごとに測る（`--bench-edit`）。OPEN-201
    ///
    /// **スクロールではなく編集を駆動する。** 打鍵からプレビューの
    /// レイアウトが終わるまでを直接測るのが目的である。
    edit_mode: bool,
    /// 打鍵した時刻。プレビューの測定結果が返ってきた時点で止める
    pending: Option<std::time::Instant>,
    /// 打鍵ごとのレイテンシ（ms）
    latencies: Vec<f64>,
}

/// 貼り付ける文字列の改行を LF へそろえる。
///
/// **他のアプリからは CRLF で来る。** そのまま入れると、保存のときに
/// 行末が混ざった文書になる（§3.2 は文書ごとに 1 つと決めている）
fn normalize_newlines(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_owned();
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// `Esc` で `message` を流す購読。
///
/// **`listen_with` は捕まえない関数しか取れない**ので、流すものは
/// 関数ごとに作る（引数の `message` は関数ポインタ）
fn escape(message: fn() -> Message) -> iced::Subscription<Message> {
    iced::event::listen_with(|event, _status, _window| {
        let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { ref key, .. }) = event else {
            return None;
        };
        (key.as_ref() == iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape))
            .then_some(Message::Noop)
    })
    .with(message)
    .map(|(message, noop)| match noop {
        Message::Noop => message(),
        other => other,
    })
}

/// 割り当て文字つきのラベル（§7.2）。
///
/// **Windows の作法に合わせる。** `ファイル(F)` のように出し、
/// 割り当て文字へ下線を引く。割り当てが無ければそのまま出す
fn access_label(label: &str, access: Option<char>, size: f32) -> Element<'static, Message> {
    let Some(key) = access else {
        return text(label.to_owned()).size(size).into();
    };
    let size = iced::Pixels(size);
    // **飛び先は持たない。** 下線を引きたいだけなので `Link` は `()`
    let spans: [iced::widget::text::Span<'static, ()>; 3] = [
        iced::widget::span(format!("{label}(")).size(size),
        iced::widget::span(key.to_string())
            .size(size)
            .underline(true),
        iced::widget::span(")").size(size),
    ];
    iced::widget::rich_text(spans).into()
}

/// 押されたら焦点を検索バーへ移す（§10.40）。
///
/// **入力欄そのものだけでは足りない。** 「次へ」を押してから打ち直す
/// ことがあるため、バー全体で受ける
fn focusable<'a>(bar: Element<'a, Message>) -> Element<'a, Message> {
    iced::widget::mouse_area(bar)
        .on_press(Message::FocusSearch)
        .into()
}

/// 保存先のダイアログ（名前を付けて保存）。
fn save_picker(meta: &DocumentMeta) -> picker::Picker {
    let name = meta
        .path
        .as_deref()
        .and_then(std::path::Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "無題.md".to_owned());

    // **テキストとして読む文書は、その拡張子で絞る**（v2.2.0）。Markdown で絞ると
    // `a.txt` に `.md` が付きかねない。拡張子が無ければ絞らない
    let path = meta.path.as_deref();
    let picker = if reads_as_plain(path) {
        let extension = path
            .and_then(Path::extension)
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_else(|| "*".to_owned());
        let mut picker = picker::Picker::save(template::file_kind(path), &extension, name);
        if extension != "*" {
            picker
                .filters
                .push(("すべてのファイル".to_owned(), vec!["*".to_owned()]));
        }
        picker
    } else {
        picker::Picker::save("Markdown", "md", name)
    };
    picker.in_directory(meta.base_dir().map(Path::to_path_buf))
}

/// 出力先のダイアログ。**既定の名前は「題名 + 拡張子」**（§17A.4）。
fn export_picker(meta: &DocumentMeta, format: Format) -> picker::Picker {
    let name = format!("{}.{}", meta.display_title(), format.extension());
    picker::Picker::save(format.label(), format.extension(), name)
        .in_directory(meta.base_dir().map(Path::to_path_buf))
}

/// 読み取り専用のときに書き換えようとしたら出す（v2.1.3）。
const READ_ONLY_NOTICE: &str =
    "読み取り専用です。書き換えるには [表示] → [読み取り専用] をオフにしてください";

/// 画面に出すアプリの名前。
///
/// **1 か所で決める。** 窓の題名・About・今後の通知で同じ名前を使う。
/// 散らすと、片方だけ直して食い違う
/// `Picker` の中身から、自前の選択を組み立てる。
///
/// **絞り込みは最初の組だけ使う。** OS のダイアログは組を選び直せるが、
/// ここでは選び直しの口を作らない。代わりに**打ち込む欄**があり、
/// 絞り込みの外にあるものはそこから開ける。
fn browser_from(picker: &picker::Picker, meta: &DocumentMeta) -> browser::Browser {
    let extensions: Vec<String> = picker
        .filters
        .first()
        .map(|(_, list)| list.iter().filter(|e| *e != "*").cloned().collect())
        .unwrap_or_default();

    // **いま開いている文書の置き場から始める。** 無ければ作業フォルダ
    let start = picker
        .directory
        .clone()
        .or_else(|| meta.base_dir().map(std::path::Path::to_path_buf));

    if picker.folder {
        return browser::Browser::folder(start);
    }
    if picker.save {
        browser::Browser::save(
            start,
            extensions,
            picker.file_name.clone().unwrap_or_default(),
        )
        // **保存の既定はいまの文書の形**（R-04）
        .with_format(&meta.format)
    } else {
        browser::Browser::open(start, extensions)
    }
}

const APP_NAME: &str = mdview_core::APP_NAME;

/// 設定ファイルの印（他の窓が書いたかを見る）。
///
/// **中身の要約にする**（v2.3.0）。更新時刻と大きさでは、他の窓が同じ大きさの中身を
/// 同じ時刻の刻み（Windows は 15.6 ms ほど）のうちに書くと見分けられず、取り込みそこねる。
/// 設定ファイルは数 KB なので、刻みごとに読んでも重くない
fn settings_stamp() -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let bytes = crate::io::settings::settings_path().and_then(|path| std::fs::read(path).ok())?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    Some(hasher.finish())
}

/// プレビューの倍率（表示倍率 × 設定の文字の大きさ ÷ 基準。R-11）。
fn preview_factor(settings: &Settings) -> f32 {
    settings.zoom * settings.preview_font_size / crate::render::PREVIEW_BASE_SIZE
}

/// メニューバーの高さ（px）。中身を重ねる位置に使う
///
/// 見出しと中身の幅は中身に合わせる（v3 R-04。`menu_width`）。v2.9.0 までは見出し 96 px・中身 320 px の決め打ちだった
const MENU_BAR_HEIGHT: f32 = 36.0;

/// この知らせでメニューを閉じるか。
///
/// **周期的に届くものでは閉じない。** キャレットの点滅は 500ms ごとに来るので、
/// これで閉じると開いた瞬間に消える（実際に踏みかけた）
fn closes_menu(message: &Message) -> bool {
    !matches!(
        message,
        Message::OpenMenu(_)
            // 起動時の文書の差し替え（v2.2.2）。利用者の操作ではない
            | Message::Preloaded(_)
            | Message::BlinkCaret
            | Message::BenchTick
            | Message::WindowResized(_)
            | Message::Preview(_)
            | Message::SearchFound { .. }
            // 折りたたみの開閉でメニューを閉じない（開いた先を選べなくなる）
            | Message::ToggleSubmenu(_)
            // メニューの中を動く（v3 R-05。押したかは `menu_key` が決める）
            | Message::MenuHover { .. }
            | Message::MenuScrolled { .. }
            | Message::MenuArrowHover(_)
            | Message::NoticeHover(_)
            | Message::NoticeTick
            | Message::MenuArrowPress { .. }
            | Message::MenuTick
            | Message::MenuKey(_)
            | Message::NativeMenuPoll
            // 右クリックのメニューの外を押した。閉じるのは右クリックのメニューだけ
            | Message::DismissContextMenu
            // 修飾キーを押しただけでメニューを閉じない
            | Message::ModifiersChanged(_)
            // 割り当て文字は、選んだ側で閉じるかどうかを決める
            | Message::AccessKey { .. }
            // 周期的・裏で届くもの（v2.1.0）
            | Message::WindowMoved(_)
            | Message::WindowSized(_)
            | Message::ExternalStamp(..)
            | Message::Reloaded(_)
            | Message::BackdropLoaded(..)
            | Message::MicaWindow(_)
            | Message::AcrylicUnfocused
            | Message::Ipc(_)
            | Message::MicaLoaded(..)
            | Message::ClipboardImage(_)
            | Message::PlaceWindow { .. }
            | Message::Noop
            // 裏で数え終わった・比べ終わった知らせ（v3.5.0 R-08 の字数・変更の印）。
            // 打った直後にメニューを開くと、後から届いて閉じてしまう（GUI 試験で見つかった）
            | Message::Aid(aids::Aid::Counts { .. } | aids::Aid::ChangeMarks { .. })
            // AI パネルの子プロセスから届くもの（v4.0.0）
            | Message::Ai(
                ai::AiMessage::Output(..)
                    | ai::AiMessage::LoginOutput(..)
                    | ai::AiMessage::Probed(_)
                    | ai::AiMessage::LoggedOut(..)
            )
            // **エディタが自分から出すもの**（利用者の操作ではない）。
            // IME の開閉は、Linux（X11）では入力の受け口が変わるたびに届く。
            // キャレットへの追従は再描画のたびに出得る。これで閉じると、
            // 開いた直後に消える（Linux の GUI 試験で見つかった）
            | Message::Editor(
                Action::Ime(ImeAction::Opened | ImeAction::Closed)
                    | Action::ScrollTo { .. }
                    | Action::ScrollToRow { .. }
                    | Action::ScrollXTo { .. }
                    | Action::FollowEnd { .. }
                    | Action::EndShown
                    | Action::WrapColumns(_)
            )
            // diff の面も同じ（v2.3.0 R-02）。裏で比べ終わった知らせでも閉じない
            | Message::Diff(
                diff::DiffMessage::Pane(
                    _,
                    Action::Ime(ImeAction::Opened | ImeAction::Closed)
                        | Action::ScrollTo { .. }
                        | Action::ScrollToRow { .. }
                        | Action::ScrollXTo { .. }
                        | Action::WrapColumns(_)
                ) | diff::DiffMessage::Computed(..)
            )
            // 打鍵は割り当てを引いてから決める（何も無ければ閉じない）
            | Message::KeyChord { .. }
            // 試験の要求は、要求の中身で決める（メニューの項目を押す前に閉じてはいけない）
            | Message::Automation(_)
            | Message::AutomationShot { .. }
            | Message::AutomationReply { .. }
    )
}

/// 起動時に開くファイルを裏で読み始める（v2.2.2）。**`main()` で窓を作る前に呼ぶ**
pub fn start_preload() {
    preload::start();
}

/// **Markdown として読まない**ファイルか（v2.2.0）。
///
/// 拡張子が Markdown（`.md` / `.markdown`）でなければテキストとして読む。
/// **無題は Markdown**（新規作成は Markdown を書く前提）
fn reads_as_plain(path: Option<&Path>) -> bool {
    path.is_some_and(|path| !crate::io::is_markdown(path))
}

/// 新規文書の中身。**空にする**（v2.2.0。以前は `# 新しい文書` の見出しを入れていた）
const NEW_DOCUMENT: &str = "";

/// 計測する秒数。PoC と揃える。
const BENCH_SECS: f64 = 15.0;

/// 計測の駆動間隔（ms）。既定は PoC と同じ 16ms。
///
/// `BENCH_TICK_MS` で変えられる。**vsync（16.67ms）との食い違いが
/// フレーム数に効いていないか**を切り分けるために外から指定できるようにしてある。
fn bench_tick_ms() -> u64 {
    std::env::var("BENCH_TICK_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(16)
}

/// 計測中に行番号を描くか。`BENCH_NO_GUTTER=1` で外す。
///
/// PoC は本文のみを描いていた。**描画量の差がフレーム数に効いているか**の切り分け用。
fn bench_show_gutter() -> bool {
    std::env::var("BENCH_NO_GUTTER").as_deref() != Ok("1")
}

/// 打鍵の計測で使うキャレットの数（`BENCH_CARETS`。既定 1）。**マルチカーソルの 1 打鍵を測る**（v3 R-11）
fn bench_carets() -> usize {
    std::env::var("BENCH_CARETS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
}
/// 1 フレームに送る行数。PoC と揃える。
const BENCH_LINES_PER_FRAME: usize = 7;

/// レイテンシの中央値・最悪値・件数。
///
/// **平均は使わない。** 起動直後の 1 回や、たまたま重なった GC 相当の処理に
/// 引きずられる。中央値と最悪値の両方を出す。
fn latency_summary(values: &mut [f64]) -> (f64, f64, usize) {
    if values.is_empty() {
        return (0.0, 0.0, 0);
    }
    values.sort_by(|a, b| a.partial_cmp(b).expect("NaN は入らない"));
    let median = values[values.len() / 2];
    let worst = *values.last().expect("空でない");
    (median, worst, values.len())
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        // **読み込みに失敗しても既定値で起動する**（§13.5）。
        // **試験では利用者の設定を読まない**（2026-10-29）。読むと、利用者が表示の切り替えや WYSIWYG を
        // 変えただけで試験が落ちる（v3 R-01 の作業中に踏んだ）。保存と読み直しも試験では止めている
        let settings = if cfg!(test) {
            Settings::default()
        } else {
            Settings::load()
        };
        // **手元の HTTP で受けるなら、受け持ちを起こす**（v2.4.0 R-06 6d。既定は受けない）
        if !cfg!(test) {
            crate::mcp::http::want(&settings);
        }
        // **倍率は設定から来る。** 推定の寸法を先に作っておく（§4.13）
        let zoom_metrics = Metrics::scaled(preview_factor(&settings));
        // **ファイルは何個でも受ける**（R-08）。1 つ目はこの窓、
        // 2 つ目以降は別の窓で開く（R-09）
        let args: Vec<String> = std::env::args().skip(1).collect();
        // **行・読み取り専用・最前面も起動引数から取る**（v2.1.3。`-g` / `-r` / `-t`）
        let launch = window::parse_launch(&args);
        let mut files = launch.files.clone().into_iter();
        let path = files.next();
        let mut spawned = Vec::new();
        if !cfg!(test) {
            for extra in files {
                if let Ok(pid) = window::spawn(Some(&extra), launch.read_only, launch.on_top) {
                    spawned.push(pid);
                }
            }
        }

        // **`main()` で読み始めていれば、ここでは待たない**（v2.2.2。`preload`）。
        // 窓と GPU の準備と並べて読み、出来上がったら `Message::Preloaded` で差し替える
        let preload = if cfg!(test) {
            None
        } else {
            path.as_deref().and_then(preload::take)
        };

        // **読み始めていなければ、これまでどおり同期で読む。** 窓が出る前なので UI は止まらない。
        // 開けなければ新規文書として起動する（起動しないよりよい）
        // 大きすぎるファイルの上限（v3 R-12）。読む前に決める
        crate::io::set_size_limit(u64::from(settings.large_file_mb) * 1024 * 1024);
        let loaded = if preload.is_some() {
            None
        } else {
            path.as_deref()
                .map(|path| crate::io::load_limited(path, None))
        };

        let (text, meta, notice) = match loaded {
            // 読んでいる最中。**題名にはファイル名を出す**（本文は空のまま待つ）
            None if preload.is_some() => (
                String::new(),
                DocumentMeta {
                    path: path.clone(),
                    ..DocumentMeta::untitled()
                },
                None,
            ),
            Some(Ok(file)) => {
                let notice = file.oversized.then(|| {
                    notice::Notice::plain(format!(
                        "{} は 10MB を超えています。動作が重くなることがあります",
                        file.path.display()
                    ))
                });
                let meta = DocumentMeta {
                    truncated: file.truncated,
                    ..DocumentMeta::opened(file.path, file.format)
                };
                (file.text, meta, notice)
            }
            Some(Err(error)) => (
                String::new(),
                DocumentMeta::untitled(),
                Some(notice::Notice::plain(format!("{error}"))),
            ),
            None => (NEW_DOCUMENT.to_owned(), DocumentMeta::untitled(), None),
        };

        let document = Document::plain_text(text, reads_as_plain(meta.path.as_deref()));
        // **起動時に作る。** 閉じているなら作らない（rebuild_toc と同じ判断）
        let toc = if settings.toc_visible {
            toc::build(&document)
        } else {
            Vec::new()
        };
        let keymap = keymap::Keymap::new(&settings.keys);
        // `-t` は設定より強い（その起動だけ。設定は書き換えない）
        let on_top = window::initial(&settings).on_top || launch.on_top;
        // 起動引数の読めなかった指定を知らせる（端末が無いことがあるので、窓に出す）
        let notice = if launch.problems.is_empty() {
            notice
        } else {
            Some(notice::Notice::plain(launch.problems.join(" / ")))
        };

        let mut app = (
            Self {
                document,
                editor: EditorState {
                    caret_visible: true,
                    ..EditorState::default()
                },
                preview: PreviewState::default(),
                // **計測は設定に左右させない。**
                //
                // 打鍵のレイテンシは「プレビューへ反映が終わるまで」を測る
                // （OPEN-201）。手元の設定が Edit だとプレビューが無く、
                // 反映の知らせが来ないので 1 打鍵も測れない。
                // 実際に 0 件になって気づいた（2026-10-05）
                mode: if std::env::args().any(|a| a == "--bench-edit-only") {
                    ViewMode::Edit
                } else if std::env::args().any(|a| a == "--bench-edit") {
                    ViewMode::Split
                } else {
                    match settings.view_mode {
                        crate::io::settings::ViewMode::Edit => ViewMode::Edit,
                        crate::io::settings::ViewMode::Preview => ViewMode::Preview,
                        crate::io::settings::ViewMode::Split => ViewMode::Split,
                    }
                },
                meta,
                pending: None,
                notice,
                queued_answer: None,
                confirming: false,
                settings,
                system_dark: matches!(dark_light::detect(), Ok(dark_light::Mode::Dark)),
                settings_touched: None,
                metrics: zoom_metrics,
                browser: None,
                browser_reply: None,
                // 図は merman + resvg で描く（DEC-207）。
                // 数式と画像は P3 の以降の段階で足す
                embeds: EmbedPool::new(std::sync::Arc::new(
                    Dispatch::new()
                        .with_diagram(DiagramRenderer::new())
                        .with_math(MathRenderer::new())
                        .with_image(ImageRenderer::new()),
                )),
                toc,
                window_width: 1100.0,
                search: search::SearchState::default(),
                export: None,
                export_dialog: None,
                resume_after_save: false,
                history: crate::document::history::History::new(),
                modifiers: iced::keyboard::Modifiers::default(),
                // **起動時に 1 度だけ見る。** 残っていれば復元するか尋ねる（§18.3）
                draft: crate::io::recover::pending(),
                draft_touched: None,
                goto: None,
                search_focused: false,
                search_target: SearchTarget::Main,
                open_submenu: None,
                menu_cursor: None,
                menu_pending: None,
                menu_scroll: (0.0, 0.0),
                menu_arrow: None,
                notice_since: None,
                notice_hover: false,
                link_hover: None,
                reading: reading::ReadingState::default(),
                follow: follow::Follow::default(),
                search_box: iced::widget::text_editor::Content::new(),
                overlay_drag: None,
                replace_box: iced::widget::text_editor::Content::new(),
                native_signature: String::new(),
                native_messages: Default::default(),
                native_taken: Default::default(),
                #[cfg(target_os = "macos")]
                native_menu: None,
                open_menu: None,
                context_at: iced::Point::ORIGIN,
                // 窓の既定の高さ（`window.rs` の既定の大きさ）。大きさが届いたら差し替える
                window_height: 800.0,
                about_open: false,
                about_filter: String::new(),
                about_pick: None,
                front: front_panel::FrontPanel::default(),
                details: details::DetailsState::default(),
                code_language: None,
                code_limit: 0,
                code_cache: crate::render::syntax::CodeCache::default(),
                picking: false,
                keymap,
                folded: std::collections::BTreeSet::new(),
                folds: fold::FoldMap::default(),
                fold_headings: Vec::new(),
                wrap: None,
                wrap_key: None,
                wrap_edits: Vec::new(),
                file_figure: None,
                elevating: None,
                wrap_columns: None,
                preview_selection: None,
                line_clip: None,
                figure_hold: None,
                table_touched: None,
                table_seen: None,
                preloading: false,
                pending_goto: None,
                settings_screen: None,
                diff_screen: None,
                folder_screen: None,
                folder_search: None,
                folder_search_last: folder_search::Query::default(),
                merge_screen: None,
                diff_resync: false,
                deck: None,
                deck_stamp: None,
                slide_pitch: 0.0,
                completion: None,
                completion_key: None,
                completion_dismissed: None,
                presenting: None,
                url_dialog: None,
                read_only_by_url: false,
                saved_bytes: None,
                egg: egg::EggState::default(),
                patch_choice: None,
                snippet_session: None,
                aids: aids::AidState::default(),
                // **起動では読まない**（起動を遅らせない）。窓を出す仕事と並べて裏の糸で読み、届いたら差し替える
                plugins: plugins::Plugins::default(),
                plugin_host: None,
                plugin_running: false,
                plugin_logs: Vec::new(),
                plugin_confirm: None,
                plugin_panel: None,
                plugin_form: None,
                ai: ai::AiPanel::new(),
                lint: Default::default(),
                snippet_picker: None,
                command_palette: None,
                palette_keys: false,
                figure: None,
                figure_generation: 0,
                mcp_confirm: None,
                snippet_body: None,
                eye: Default::default(),
                backdrop: Default::default(),
                mica: Default::default(),
                diff_own: false,
                encoding_dialog: None,
                browser_choice: None,
                heading_picker: None,
                toc_filter: String::new(),
                results: None,
                on_top,
                focus_mode: false,
                focus_was_maximized: false,
                read_only: launch.read_only,
                window_position: None,
                window_size: None,
                maximized: false,
                watch: window::Watch::default(),
                reloading: false,
                save_conflict: None,
                forced_encoding: None,
                forced_next: None,
                reloaded_at: None,
                external_marks: None,
                autosave_touched: None,
                settings_baseline: Settings::default(),
                settings_stamp: None,
                positions: Default::default(),
                multi_applying: false,
                caret_snapshot: None,
                occurrence_seed: None,
                occurrence_whole: false,
                truncation_lock: false,
                whole_confirm: false,
                dropped_here: false,
                automation: automation::requested(),
                spawned: Vec::new(),
                external_opens: Vec::new(),
                bench: std::env::args()
                    .any(|arg| arg == "--bench-scroll" || arg == "--bench-edit")
                    .then(|| Bench {
                        started: std::time::Instant::now(),
                        ticks: 0,
                        frames: std::cell::Cell::new(0),
                        edit_mode: std::env::args().any(|arg| arg == "--bench-edit"),
                        pending: None,
                        latencies: Vec::new(),
                    }),
            },
            Task::none(),
        );
        app.0.spawned = spawned;
        app.0.rebuild_folds();
        app.0.code_language = app.0.wanted_code_language();
        // HTML の表（v2.8.0 R-05）。**試験では変えない**（ほかの試験と同じ置き場を使う）
        if !cfg!(test) {
            crate::parse::html_table::set_enabled(app.0.settings.html_tables);
            // 決まった HTML（v2.9.0 R-03）
            crate::parse::html_inline::set_enabled(app.0.settings.html_elements);
            // GitHub のアラート（v3 R-08）
            crate::parse::alert::set_enabled(app.0.settings.github_alerts);
            // プレビューのタブの幅（v2.8.1 R-02）
            crate::layout::set_tab_width(app.0.settings.tab_width);
        }
        app.0.code_limit = app.0.wanted_code_limit();
        // 目 grep（v2.3.0 R-05）。**最初の描画から塗る**（`update` を待たない）
        app.0.refresh_eye();
        app.0.refresh_lint();
        app.0.sync_watch(None);
        // 機密値のマスク（v5.1.0 R-06）。**最初の描画から伏せる**
        app.0.sync_reading();
        app.0.settings_baseline = app.0.settings.clone();
        app.0.settings_stamp = settings_stamp();
        app.0.preloading = preload.is_some();
        // **試験の道具に「話せる」と知らせる**（1 度だけ）。裏で読んでいるなら、差し替えてから
        if app.0.automation && !cfg!(test) && !app.0.preloading {
            automation::emit(&serde_json::json!({
                "event": "ready",
                "version": env!("CARGO_PKG_VERSION"),
            }));
        }
        // 覚えた位置へ戻す（v3 R-10）。**すぐ読んだときは `install_document` を通らない**のでここで戻す
        // （裏で読むときは読み終えて据え付けるときに戻す）。`-g` の行はこのあとで当てるので勝つ
        if !app.0.preloading {
            // 先頭だけを開いたなら読み取り専用に（v3 R-12）
            app.0.settle_truncation();
            app.0.restore_position();
            // タスクバー・Dock の「最近使ったもの」にも（v3 R-18）
            if let Some(path) = app.0.meta.path.clone() {
                app.0.note_recent(&path);
            }
        }
        // **`-g` の行へキャレットを置き、その行を先頭に出す**（v2.1.3）。
        // 行が足りなければ最終行。最終行も先頭まで送れるので、どの行でも先頭に来る
        if let Some(number) = launch.goto {
            if app.0.preloading {
                app.0.pending_goto = Some(number);
            } else {
                app.0.open_at_line(number);
            }
        }
        // `--url` なら URL から開く（v2.4.0 R-09）
        let from_url = match launch.url.clone() {
            Some(url) if !cfg!(test) => app.0.fetch_url(url),
            _ => Task::none(),
        };
        // **窓が出てから左半分・右半分へ寄せる**（R-05）。アイコンも窓が出てから当てる
        app.1 = Task::batch([
            from_url,
            // **最大化で始める窓は、ここで見せる**（隠して作っている。Windows）
            app.0.show_maximized(),
            app.0.begin_placement(),
            app.0.apply_window_icon(),
            // Mica 風の地の位置合わせに、窓のハンドルを聞く（v2.4.0 R-05）
            app.0.ask_mica_window(),
        ]);
        // **起動時の最前面も、窓が出てから当てる**（R-02）。窓を作るときの指定だけでは、
        // OS から見て最前面にならないことがあった（GUI の要件試験で見つかった）
        if app.0.on_top {
            let placement = std::mem::replace(&mut app.1, Task::none());
            app.1 = Task::batch([placement, app.0.apply_on_top()]);
        }
        // 常駐する設定なら、動いていなければ起こす（v5.2.0 R-12）
        if app.0.settings.aid.resident {
            let placement = std::mem::replace(&mut app.1, Task::none());
            app.1 = Task::batch([placement, app.0.sync_resident()]);
        }
        // **プラグインは裏の糸で読む**（起動を遅らせない。試験では利用者のプラグインを読まない）
        if !cfg!(test) {
            let placement = std::mem::replace(&mut app.1, Task::none());
            let switches = app.0.plugin_switches();
            app.1 = Task::batch([placement, plugins::load_later(false, switches)]);
        }
        // **裏で読んだ文書を受け取る**（v2.2.2）
        if let Some(receiver) = preload {
            let placement = std::mem::replace(&mut app.1, Task::none());
            let arrival = Task::perform(
                async move {
                    receiver.await.unwrap_or_else(|_| {
                        Err("ファイルの読み込みが途中で終わりました".to_owned())
                    })
                },
                |outcome| Message::Preloaded(preload::Preloaded::new(outcome)),
            );
            app.1 = Task::batch([placement, arrival]);
        }
        app
    }

    /// 裏で読んだ文書へ差し替える（v2.2.2。`preload`）。
    ///
    /// **その間に別の文書を開いていたら捨てる**（`install_document` が `preloading` を下ろす）
    fn finish_preload(&mut self, outcome: preload::Outcome) {
        if !self.preloading {
            return;
        }
        match outcome {
            Ok((file, document)) => {
                if file.oversized {
                    self.notice = Some(notice::Notice::plain(format!(
                        "{} は 10MB を超えています。動作が重くなることがあります",
                        file.path.display()
                    )));
                }
                // タスクバー・Dock の「最近使ったもの」にも（v3 R-18）
                self.note_recent(&file.path);
                let meta = DocumentMeta {
                    truncated: file.truncated,
                    ..DocumentMeta::opened(file.path, file.format)
                };
                self.install_document(document, meta);
                self.sync_watch(file.stamp);
            }
            Err(reason) => {
                self.notice = Some(notice::Notice::plain(reason));
                self.install_document(
                    Document::plain_text(String::new(), false),
                    DocumentMeta::untitled(),
                );
            }
        }
        if let Some(number) = self.pending_goto.take() {
            self.open_at_line(number);
        }
        // **試験の道具に「話せる」と知らせる**（差し替えてから。空の本文を見せない）
        if self.automation {
            automation::emit(&serde_json::json!({
                "event": "ready",
                "version": env!("CARGO_PKG_VERSION"),
            }));
        }
    }

    /// 目次を作り直す。
    ///
    /// **閉じている間は作らない。** 10MB の文書では全ブロックの走査になるため、
    /// 見えていないものに 1 打鍵ぶんの時間を使わない
    fn rebuild_toc(&mut self) {
        self.toc = if self.settings.toc_visible {
            toc::build(&self.document)
        } else {
            Vec::new()
        };
    }

    /// 未保存の確認（§18.2 / SCR-004）。
    ///
    /// **3 択である。** 保存して続ける / 破棄して続ける / 操作を中止する。
    /// 前回の異常終了で残ったものを、戻すか捨てるか尋ねる（§18.3）。
    ///
    /// **答えるまで本文を触らせない。** 触れると、戻す前に打った文字が
    /// 消えることになる
    fn draft_view(&self, draft: &crate::io::recover::Draft) -> Element<'_, Message> {
        // **どれだけ戻るのかを出す。** 空の文書を戻されると不安になる
        let lines = draft.text.lines().count();
        let bytes = status::human_bytes(draft.text.len());

        container(
            container(
                column![
                    text("前回、保存せずに終了しました").size(15),
                    text(format!(
                        "{} の編集内容が残っています（{lines} 行・{bytes}）。",
                        draft.name()
                    ))
                    .size(13),
                    text("復元すると、保存されていない状態で開きます。").size(12),
                    fluent::dialog_buttons(vec![
                        button(text("復元").size(13))
                            .padding(look::current().button_padding())
                            .style(fluent::accent)
                            .on_press(Message::RestoreDraft)
                            .into(),
                        button(text("破棄").size(13))
                            .padding(look::current().button_padding())
                            .style(fluent::standard)
                            .on_press(Message::DiscardDraft)
                            .into(),
                    ]),
                ]
                .spacing(12),
            )
            .padding(24)
            .width(Length::Fixed(520.0))
            .style(fluent::card),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    }

    fn confirm_view(&self) -> Element<'_, Message> {
        let name = self
            .meta
            .path
            .as_deref()
            .and_then(std::path::Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "無題".to_owned());

        let answer = |label: &'static str, answer: Answer| {
            button(text(label).size(13))
                .padding(look::current().button_padding())
                // **保存が主な操作**（Fluent の強調）
                .style(if answer == Answer::Save {
                    fluent::accent
                } else {
                    fluent::standard
                })
                .on_press(Message::Answer(answer))
        };

        container(
            container(
                column![
                    text("保存していない変更があります").size(15),
                    text(format!("{name} の変更を保存しますか?")).size(13),
                    fluent::dialog_buttons(vec![
                        answer("保存して続ける", Answer::Save).into(),
                        answer("破棄して続ける", Answer::Discard).into(),
                        answer("中止", Answer::Cancel).into(),
                    ]),
                ]
                .spacing(12),
            )
            .padding(24)
            .width(Length::Fixed(520.0))
            .style(fluent::card),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    }

    /// 行番号を聞く欄（§4.8）。
    fn goto_view(&self, input: &str) -> Element<'_, Message> {
        row![
            text("行番号").size(12),
            fluent::text_input("1", input)
                .id(goto_input_id())
                .on_input(Message::GotoInput)
                // **Enter で決まる。** 入力欄が受け取るので本文へは流れない
                .on_submit(Message::GotoSubmit)
                .size(13)
                .width(Length::Fixed(100.0)),
            text(format!("/ {} 行", self.document.text().len_lines())).size(12),
            button(text("移動").size(12))
                .padding([4, 10])
                .on_press(Message::GotoSubmit),
            button(text("閉じる").size(12))
                .padding([4, 10])
                .on_press(Message::CloseGoto),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center)
        .into()
    }

    /// 自前のファイル選択（§14.1 の退避路）。
    ///
    /// **OS のダイアログを真似ない。** 真似ると「できるはずのこと」が
    /// 増えて期待を外す。ここは「場所を辿る」「名前を打つ」の 2 つだけ
    fn browser_view<'a>(&'a self, browser: &'a browser::Browser) -> Element<'a, Message> {
        let title = if browser.save { "保存先" } else { "開く" };

        let mut list = column![].spacing(1);
        if browser.entries.is_empty() {
            let message = match &browser.error {
                Some(reason) => reason.clone(),
                None => "（この場所に表示できるものはありません）".to_owned(),
            };
            list = list.push(text(message).size(12));
        }
        for (index, entry) in browser.entries.iter().enumerate() {
            let label = if entry.directory {
                format!("📁 {}", entry.name)
            } else {
                format!("　 {}", entry.name)
            };
            let chosen = index == browser.selected;
            list = list.push(
                button(text(label).size(13))
                    .width(Length::Fill)
                    .padding([3, 8])
                    .style(if chosen {
                        button::primary
                    } else {
                        button::text
                    })
                    // **1 回目で選び、2 回目で決める。** 一覧は押し間違えやすい
                    .on_press(if chosen {
                        Message::BrowserActivate
                    } else {
                        Message::BrowserPick(index)
                    }),
            );
        }

        let decide = if browser.folder {
            "このフォルダーを選択"
        } else if browser.save {
            "保存"
        } else {
            "開く"
        };

        let body = column![
            row![
                text(title).size(13),
                text(browser.directory.display().to_string()).size(12),
            ]
            .spacing(10)
            .align_y(iced::Alignment::Center),
            row![
                button(text("上へ").size(12))
                    .padding([4, 10])
                    .on_press(Message::BrowserUp),
                fluent::text_input(
                    if browser.save {
                        "名前（または絶対パス）"
                    } else {
                        "パスを打つこともできます"
                    },
                    &browser.typed,
                )
                .id(browser_input_id())
                .on_input(Message::BrowserTyped)
                .on_submit(Message::BrowserSubmit)
                .size(13),
                button(text(decide).size(12))
                    .padding([4, 10])
                    .style(fluent::accent)
                    .on_press(if browser.folder {
                        Message::BrowserChooseFolder
                    } else {
                        Message::BrowserSubmit
                    }),
                button(text("元に戻す").size(12))
                    .padding([4, 10])
                    .style(fluent::standard)
                    .on_press(Message::BrowserCancel),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
            container(fluent::scrollable(list))
                .height(Length::Fill)
                .width(Length::Fill),
            self.browser_format_row(browser),
            text(if browser.error.is_some() {
                browser.error.clone().unwrap_or_default()
            } else {
                "↑↓ で選択・Enter で決定・Esc でキャンセル".to_owned()
            })
            .size(11),
        ]
        .spacing(8);
        // **ほかのダイアログと同じ浮き上がる面**（v2.3.0 R-12）
        fluent::sheet(body)
    }

    /// 自前のファイル選択の、文字コードの欄（R-04）。
    ///
    /// **OS のダイアログには足せないので、こちらにだけ置く**（要件定義書 §0.2）
    fn browser_format_row<'a>(&self, browser: &'a browser::Browser) -> Element<'a, Message> {
        if !browser.is_markdown() {
            return iced::widget::Space::new().height(Length::Fixed(0.0)).into();
        }
        if !browser.save {
            // 「自動判定」を先頭に置く
            let mut choices = vec!["自動判定".to_owned()];
            choices.extend(
                crate::io::Encoding::ALL
                    .iter()
                    .map(|e| e.label().to_owned()),
            );
            let selected = browser
                .open_encoding
                .map_or("自動判定".to_owned(), |e| e.label().to_owned());
            return row![
                text("文字コード").size(12),
                fluent::pick_list(choices, Some(selected), |label: String| {
                    let found = crate::io::Encoding::ALL
                        .into_iter()
                        .find(|e| e.label() == label);
                    Message::EncodingChoice(match found {
                        Some(encoding) => EncodingChoice::Encoding(encoding),
                        None => EncodingChoice::Auto,
                    })
                })
                .text_size(12),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center)
            .into();
        }
        let (encoding, bom, ending) = browser.save_format;
        let mut bom_box = fluent::checkbox(bom).label("BOM").text_size(12);
        if encoding.supports_bom() {
            bom_box = bom_box.on_toggle(|on| Message::EncodingChoice(EncodingChoice::Bom(on)));
        }
        row![
            text("文字コード").size(12),
            fluent::pick_list(crate::io::Encoding::ALL.to_vec(), Some(encoding), |e| {
                Message::EncodingChoice(EncodingChoice::Encoding(e))
            })
            .text_size(12),
            bom_box,
            text("改行").size(12),
            fluent::pick_list(crate::io::LineEnding::ALL.to_vec(), Some(ending), |e| {
                Message::EncodingChoice(EncodingChoice::LineEnding(e))
            })
            .text_size(12),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center)
        .into()
    }

    /// 検索バー（§8.2）。
    ///
    /// **表示モードは切り替えない。** 出している間は Enter が次の一致へ、
    /// 置換欄の Enter が 1 件置換、Esc が閉じるに割り当たる（§10.40）
    fn search_view(&self) -> Element<'_, Message> {
        let step = |label: &'static str, forward: bool| {
            let mut b = button(text(label).size(12)).padding([4, 10]);
            if !self.search.matches.is_empty() {
                b = b.on_press(Message::SearchStep(forward));
            }
            // **乗ったら打鍵を出す**（v3.5.1。割り当てを変えていればその打鍵。無ければ出さない）
            self.key_tip(
                b,
                if forward {
                    keymap::Command::FindNext
                } else {
                    keymap::Command::FindPrevious
                },
            )
        };

        let toggle = |label: &'static str, on: bool, message: Message| {
            button(text(label).size(12))
                .padding([4, 8])
                .style(if on { button::secondary } else { button::text })
                .on_press(message)
        };

        // 本文の右上に重ねるので 2 段に組む（v3.5.1）。上段は入力と前後、下段は切り替え
        // **複数行を打てる**（v3.5.1）。Enter・貼り付けで改行が入り、その行数だけ欄が高くなる（8 行まで）。
        // 次・前の一致へは F3 / Shift + F3 と「次へ」「前へ」。Esc は欄に渡さない（検索を閉じる）。
        // 1 行のときの ↑ / ↓ は履歴をたどる（欄の中では動かさない）
        let single = !self.search.query.contains('\n');
        let grip = self.overlay_grip(
            iced::widget::tooltip(
                container(text("⠿").size(14)).padding([4, 2]),
                container(text("ドラッグで移動・ダブルクリックで元の位置").size(11))
                    .padding([3, 6])
                    .style(container::bordered_box),
                iced::widget::tooltip::Position::Bottom,
            ),
            OverlayKind::Search,
        );
        let find = row![
            grip,
            iced::widget::text_editor(&self.search_box)
                .id(search_input_id())
                .placeholder("検索（原文）。Enter で改行・F3 で次へ")
                .on_action(Message::SearchEdit)
                .key_binding(move |press| search_box_binding(press, single))
                .size(13)
                .padding([4, 6])
                .max_height(SEARCH_BOX_MAX_HEIGHT)
                .style(fluent::editor_box),
            text(self.search_label()).size(12),
            step("前へ", false),
            step("次へ", true),
            button(text("閉じる").size(12))
                .padding([4, 10])
                .on_press(Message::CloseSearch),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        let toggles = row![
            // **切り替えは近くに置く。** 当たらないときに真っ先に疑うのがここ
            toggle("Aa", self.search.case_sensitive, Message::ToggleCase),
            toggle(".*", self.search.use_regex, Message::ToggleRegex),
            // 単語単位（v3 R-09。`Alt + W`）
            toggle("単語", self.search.whole_word, Message::ToggleWholeWord),
            // 選んだ範囲の中で探す（v3.4.0 R-03）
            toggle(
                "範囲",
                self.search.scope.is_some(),
                aids::AidCommand::SearchInSelection.message()
            ),
            // 一致の一覧（v3.4.0 R-16）
            toggle(
                "一覧",
                self.aids.match_list,
                aids::AidCommand::MatchList.message()
            ),
            toggle("置換", self.search.replacing, Message::ToggleReplace),
        ]
        .spacing(4)
        .align_y(iced::Alignment::Center);
        let find = column![find, toggles].spacing(4);

        // 一致の一覧（v3.4.0 R-16）は検索の欄の下に出す
        let list = self.match_list_view();
        if !self.search.replacing {
            return find.push(list).into();
        }

        let can_replace = !self.search.matches.is_empty() && self.search.error.is_none();
        let mut one = button(text("置換").size(12)).padding([4, 10]);
        let mut all = button(text("すべて置換").size(12)).padding([4, 10]);
        if can_replace {
            one = one.on_press(Message::ReplaceOne);
            all = all.on_press(Message::ReplaceAll);
        }

        // 置換の欄も複数行を打てる（v3.5.1。検索の欄と同じ。Enter は改行で、1 件の置換は「置換」で）
        let replace_single = !self.search.replacement.contains('\n');
        column![
            find,
            row![
                iced::widget::text_editor(&self.replace_box)
                    // ↑ / ↓ で履歴をたどる欄を見分ける（v3.4.0 R-04）
                    .id(aids::replace_input_id())
                    .placeholder("置換後。Enter で改行")
                    .on_action(Message::ReplaceEdit)
                    .key_binding(move |press| search_box_binding(press, replace_single))
                    .size(13)
                    .padding([4, 6])
                    .max_height(SEARCH_BOX_MAX_HEIGHT)
                    .style(fluent::editor_box),
                self.key_tip(one, keymap::Command::ReplaceOne),
                self.key_tip(all, keymap::Command::ReplaceAll),
            ]
            .spacing(6)
            .align_y(iced::Alignment::Center),
            // 正規表現のときだけ後方参照が効く。**効かないときに黙らない**
            text(if self.search.use_regex {
                "$1 で後方参照"
            } else {
                "そのままの文字として入ります"
            })
            .size(11),
        ]
        .push(list)
        .spacing(6)
        .into()
    }

    /// メニューバーとツールバー（§7.2 / §7.3）。
    ///
    /// **`view` から出す。** 1 つの関数に詰めると、何がどこにあるのか
    /// 追いにくい。画面の要素ごとに読めるようにする
    fn chrome(&self) -> Element<'_, Message> {
        // macOS では画面の上端のメニューバーに出す（v3 R-06）。窓の中には出さない
        if self.native_menu_bar() {
            return iced::widget::Space::new().into();
        }
        let context = self.menu_context();
        let menu_bar = row(menu::Menu::ALL.map(|heading| {
            let opened = self.open_menu == Some(heading);
            button(access_label(
                heading.label(),
                Some(heading.access()),
                menu_width::HEADING_SIZE,
            ))
            .padding([4, 8])
            // 字の幅に合わせる（v3 R-04）
            .width(Length::Fixed(menu_width::heading(heading)))
            .style(if opened {
                button::secondary
            } else {
                button::text
            })
            .on_press(Message::OpenMenu(heading))
            .into()
        }))
        .spacing(0);

        // **ツールバーは置かない。** メニューに同じものが並んでおり、
        // 二重に持つと片方だけ直して食い違う（利用者の要望）
        let _ = context;
        menu_bar.into()
    }

    /// メニューを組み立てるのに要る、いまの状態。
    /// 表示倍率を変える（§4.13）。
    ///
    /// **推定の寸法も一緒に直す。** 直さないと、まだ測っていないブロックの
    /// 高さが前の倍率のままになり、スクロールの目盛りが合わない
    fn set_zoom(&mut self, zoom: f32) {
        let zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        if (zoom - self.settings.zoom).abs() < f32::EPSILON {
            return;
        }
        self.settings.zoom = zoom;
        self.refresh_metrics();
        self.touch_settings();
    }

    /// 推定の寸法を、いまの倍率とプレビューの文字の大きさに合わせる（R-11）。
    fn refresh_metrics(&mut self) {
        self.metrics = Metrics::scaled(preview_factor(&self.settings));
    }

    /// エディタの文字の大きさと行の高さ（px。R-11）。**設定 × 表示倍率**
    fn editor_sizes(&self) -> (f32, f32) {
        let size = self.settings.editor_font_size * self.settings.zoom;
        (size, size * self.settings.editor_line_spacing)
    }

    /// エディタのフォント（R-11）。**空なら同梱のもの**
    fn editor_font(&self) -> iced::Font {
        let name = self.settings.editor_font.trim();
        if name.is_empty() {
            crate::render::fonts::mono()
        } else {
            font_named(name)
        }
    }

    fn menu_context(&self) -> menu::Context<'_> {
        menu::Context {
            aids: self.aid_menu(),
            mode: self.mode,
            toc_visible: self.settings.toc_visible,
            ai_panel: self.settings.ai_panel_visible,
            scroll_sync: self.settings.scroll_sync,
            open_submenu: self.open_submenu,
            recent: &self.settings.recent,
            show_invisibles: self.settings.show_invisibles,
            show_gremlins: self.settings.show_gremlins,
            autosave_draft: self.settings.autosave_draft,
            tab_width: self.tab_width(),
            zoom: self.settings.zoom,
            // 出力中とダイアログ中はファイル操作を止める
            busy: self.export.is_some() || self.picking || self.export_dialog.is_some(),
            has_selection: self.selected().is_some() || self.is_multi(),
            // 行ごとに切り取り・コピーできる（v3 R-17。編集画面を出しているとき）
            line_copy: self.settings.line_copy && self.mode != ViewMode::Preview,
            preview_selection: self.preview_selection.is_some(),
            has_bom: self.meta.format.has_bom,
            encoding: self.meta.format.encoding,
            line_ending: self.meta.format.line_ending,
            has_path: self.meta.path.is_some(),
            can_undo: self.history.can_undo(),
            can_redo: self.history.can_redo(),
            keymap: &self.keymap,
            table_format: self.settings.table_format && self.markdown_assist(),
            on_top: self.on_top,
            focus_mode: self.focus_mode,
            slides: self.deck.is_some(),
            wysiwyg: self.settings.wysiwyg,
            tidy_menu: (self.settings.lint_fix_menu, self.settings.format_menu),
            read_only: self.read_only,
            has_folds: !self.folded.is_empty(),
            plugins: &self.plugins,
            macros: &self.settings.macros,
        }
    }

    /// このアプリについて（§7.2 の Help / About）。
    ///
    /// **使っているソフトウェア（依存と同梱フォント）のライセンス全文を出す**（v2.6.0 R-01）。
    /// 配布の義務があり、実行ファイルに埋めてある
    fn about_view(&self) -> Element<'_, Message> {
        container(
            container({
                // 名前と版数は押せる（見た目は字のまま。v2.5.0 R-04）
                let poke = |content: Element<'static, Message>, spot| {
                    button(content)
                        .padding(0)
                        .style(button::text)
                        .on_press(Message::EggPoke(spot))
                };
                let mut page = column![
                    poke(
                        text(APP_NAME).size(18).into(),
                        crate::render::EggSpot::Title
                    ),
                    poke(
                        text(format!("版数 {}", mdview_core::DISPLAY_VERSION))
                            .size(12)
                            .into(),
                        crate::render::EggSpot::Version
                    ),
                ]
                .spacing(10);
                if let Some(word) = self.egg_word() {
                    page = page.push(text(word).size(13).style(text::primary));
                }
                // **名前・版数・ライセンスだけにする**（v3.5.1）。移動メニューの注意（R-07）は、
                // 見つからなかったときの知らせで「目安」であることを伝えている
                page = page
                    .push(text("このアプリ本体は Apache License 2.0 で配布しています。").size(12));
                page = match self.egg_view() {
                    Some(view) => page.push(view),
                    None => page.push(self.licenses_view()),
                };
                page.push(
                    row![
                        button(text("閉じる").size(13))
                            .padding(look::current().button_padding())
                            .style(fluent::accent)
                            .on_press(Message::CloseAbout),
                        container(text("")).width(Length::Fill),
                        iced::widget::mouse_area(
                            container(text(""))
                                .width(Length::Fixed(24.0))
                                .height(Length::Fixed(24.0))
                        )
                        .on_double_click(Message::EggPoke(crate::render::EggSpot::Corner)),
                    ]
                    .align_y(iced::Alignment::End),
                )
            })
            .padding(24)
            .width(Length::Fixed(620.0))
            .style(fluent::card),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    }

    /// ステータスバーに出す一式（§7.4）。
    fn status(&self) -> status::Status {
        status::Status {
            path: self.meta.path.clone(),
            url: self.meta.url.clone(),
            saved: !self.meta.dirty,
            line: self.editor.cursor_line + 1,
            column: self.editor.cursor_column + 1,
            lines: self.document.text().len_lines(),
            encoding: status::encoding_of(&self.meta.format),
            mode: match self.mode {
                ViewMode::Edit => "Edit",
                ViewMode::Preview => "Preview",
                ViewMode::Split => "Split",
                ViewMode::Wysiwyg => "WYSIWYG",
            },
            bytes: self.document.text().len_bytes(),
            saved_bytes: self.saved_bytes,
            read_only: self.read_only,
            selection: self.selection_size(),
            flags: self.status_flags(),
            count: self.status_count(),
        }
    }

    /// 出力範囲のダイアログ（SCR-005）。
    ///
    /// **自分で描く。** OS のダイアログは親窓を持てず背面へ回る（§12 / §10.18）
    fn export_dialog_view<'a>(
        &'a self,
        dialog: &'a export_dialog::ExportDialog,
    ) -> Element<'a, Message> {
        let choice = |label: String, kind: RangeKind| {
            let mut b = button(text(label).size(13)).padding([4, 10]);
            if dialog.kind != kind {
                b = b.on_press(Message::SetExportRange(kind));
            }
            b
        };

        let printing = dialog.format == Format::Print;
        let heading = if printing {
            dialog.format.label().to_owned()
        } else {
            format!("{} に出力", dialog.format.label())
        };
        let mut panel = column![text(heading).size(15)].spacing(10);

        // **HTML は範囲を選ばない**（§17A.2）。ページという単位が無い
        if !dialog.format.takes_range() {
            panel = panel.push(text("文書全体を 1 ファイルに出力します").size(12));
            return self.export_buttons(dialog, panel);
        }

        let range = if printing {
            "印刷範囲"
        } else {
            "出力範囲"
        };
        panel = panel.push(text(range).size(13)).push(
            row![
                choice("文書全体".to_owned(), RangeKind::All),
                text(dialog.estimate_label()).size(12),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
        );

        // 見出しを選ぶ（目次から）
        if self.toc.is_empty() {
            panel = panel.push(text("見出しが無いため、見出し単位の指定はできません").size(12));
        } else {
            let items = column(self.toc.iter().enumerate().map(|(index, entry)| {
                let selected = dialog.kind == RangeKind::Heading && dialog.heading == index;
                let indent = f32::from(entry.level.saturating_sub(1)) * 12.0;
                container(
                    button(
                        text(format!(
                            "{} {}",
                            if selected { "●" } else { "○" },
                            entry.title
                        ))
                        .size(12),
                    )
                    .padding([2, 6])
                    .width(Length::Fill)
                    .style(button::text)
                    .on_press(Message::SelectExportHeading(index)),
                )
                .padding(iced::Padding {
                    left: indent,
                    ..iced::Padding::ZERO
                })
                .into()
            }));

            panel = panel.push(choice("見出しを選択".to_owned(), RangeKind::Heading));
            panel = panel.push(
                container(fluent::scrollable(items).height(Length::Fixed(140.0)))
                    .width(Length::Fixed(420.0)),
            );
        }

        // ページ指定
        panel = panel.push(
            row![
                choice("ページを指定".to_owned(), RangeKind::Pages),
                fluent::text_input("1", &dialog.from)
                    .on_input(Message::SetExportFrom)
                    .size(13)
                    .width(Length::Fixed(70.0)),
                text("ページから").size(12),
                fluent::text_input("50", &dialog.count)
                    .on_input(Message::SetExportCount)
                    .size(13)
                    .width(Length::Fixed(70.0)),
                text("ページ").size(12),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
        );

        self.export_buttons(dialog, panel)
    }

    /// 保存先と、出力・キャンセルのボタン。**形式によらず同じ**。
    fn export_buttons<'a>(
        &'a self,
        dialog: &'a export_dialog::ExportDialog,
        panel: iced::widget::Column<'a, Message>,
    ) -> Element<'a, Message> {
        let mut panel = panel;
        // 機密値のマスク（v5.1.0 R-06）
        panel = panel.push(
            fluent::checkbox(dialog.mask)
                .label(if dialog.format == Format::Print {
                    "機密値をマスクして印刷する"
                } else {
                    "機密値をマスクして出力する"
                })
                .text_size(12)
                .on_toggle(|on| Message::Reading(reading::Reading::ExportMask(on))),
        );
        // 印刷に保存先は無い（v5.2.0 R-13）
        let destination = (dialog.format != Format::Print).then(|| {
            row![
                text("保存先").size(12),
                text(notice::elide_middle(
                    &dialog.destination.display().to_string(),
                    NOTICE_PATH_CHARS
                ))
                .size(12),
                button(text("参照").size(12))
                    .padding([4, 10])
                    .on_press(Message::BrowseExportDestination),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center)
        });
        panel = panel.push(destination);

        panel = panel.push(fluent::dialog_buttons(vec![
            button(text(dialog.start_label()).size(13))
                .padding(look::current().button_padding())
                .style(fluent::accent)
                .on_press(Message::StartExport)
                .into(),
            button(text("キャンセル").size(13))
                .padding(look::current().button_padding())
                .style(fluent::standard)
                .on_press(Message::DismissExportDialog)
                .into(),
        ]));

        container(container(panel).padding(24).style(fluent::card))
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
    }

    /// 目次サイドバー（受入条件 §23.1）。
    ///
    /// **見出しを押すと飛ぶ。** 深さは字下げで示す
    fn toc_view(&self) -> Element<'_, Message> {
        if self.toc.is_empty() {
            return container(text("見出しがありません").size(12))
                .padding(10)
                .into();
        }

        // **絞り込みの欄を上に置く**（R-18）。見出しの多い文書で探しやすくする
        let filter = fluent::text_input("目次を絞り込む", &self.toc_filter)
            .id(toc_filter_id())
            .on_input(Message::TocFilter)
            .size(12);

        let items = column(
            self.toc
                .iter()
                .enumerate()
                .filter(|(_, entry)| navigation::matches_filter(&entry.title, &self.toc_filter))
                .map(|(index, entry)| {
                    // 段の深さぶん右へ寄せる。`#` の数がそのまま見た目になる
                    let indent = f32::from(entry.level.saturating_sub(1)) * 12.0;
                    container(
                        button(text(&entry.title).size(12))
                            .padding([2, 6])
                            .width(Length::Fill)
                            .style(button::text)
                            .on_press(Message::JumpTo(index)),
                    )
                    .padding(iced::Padding {
                        left: indent,
                        ..iced::Padding::ZERO
                    })
                    .into()
                }),
        );

        column![
            container(filter).padding([4, 6]),
            fluent::scrollable(items).height(Length::Fill)
        ]
        .into()
    }

    /// 窓の題名。**書式は設定で変えられる**（v2.2.0。`template`）。
    ///
    /// 既定の書式は、読み取り専用（タスクバーでも見える）と未保存の印を出す
    pub fn title(&self) -> String {
        self.status().text(&self.settings.title_format)
    }

    /// ステータスバーの 1 行（設定の書式で）
    pub(crate) fn status_text(&self) -> String {
        self.status().text(&self.settings.status_format)
    }

    /// 開いた・保存したファイルを、タスクバー（Windows）・Dock（macOS）の「最近使ったもの」へ（v3 R-18）。
    /// **試験と試験の口では知らせない**（利用者の一覧を試験のファイルで埋めない）
    fn note_recent(&self, path: &Path) {
        if !cfg!(test) && !self.automation {
            crate::recent_docs::note(path);
        }
    }

    /// 読み取り専用なら知らせて `true`（v2.1.3）。**書き換える操作の入口で呼ぶ**
    pub(super) fn refuse_edit(&mut self) -> bool {
        if self.read_only {
            self.notice = Some(notice::Notice::plain(READ_ONLY_NOTICE.to_owned()));
        }
        self.read_only
    }

    /// 読み取り専用を切り替える（v2.1.3）。
    fn toggle_read_only(&mut self) {
        // **先頭だけを開いているなら外さない**（v3 R-12。書き換えて保存すると後ろが消える）
        if self.read_only && self.meta.truncated.is_some() {
            self.notice = Some(notice::Notice::plain(large::LOCKED_NOTICE.to_owned()));
            return;
        }
        self.read_only = !self.read_only;
        // 前に出した「読み取り専用です」を残さない
        self.notice = None;
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        // キーボードマクロ（v3.4.0 R-19）。**利用者の操作 1 つにつき、最初に出会った覚えるものを 1 つ覚える**
        self.macro_enter(&message);
        let task = self.update_inner(message);
        self.macro_leave();
        // 目 grep の一覧が変わっていたら、探すものを作り直す（v2.3.0 R-05）
        self.refresh_eye();
        // 書き換えていたら検査し直す（v2.3.0 R-11）
        self.refresh_lint();
        // 要る背景画像が変わっていたら読む（v2.4.0 R-01。設定・配色の明暗が変わったとき）
        let backdrop = self.refresh_backdrop();
        // Mica 風の地（v2.4.0 R-05）。窓の位置を聞き直し、壁紙が変わっていれば読む
        let mica = self.refresh_mica();
        self.refresh_acrylic();
        // 図のファイルなら、いまの本文を描くよう頼む（v3 R-13）
        let figure = self.refresh_file_figure();
        // OS のメニュー（v3 R-06。macOS だけ）。中身が変わっていれば作り直す
        self.sync_native_menu();
        Task::batch([task, backdrop, mica, figure])
    }

    fn update_inner(&mut self, message: Message) -> Task<Message> {
        // **競合の答えを待っている間は、本文と保存の操作を受け付けない**（v5.0.0 R-01）
        if self.save_conflict.is_some() && diff::route(&message) != diff::Route::Pass {
            return Task::none();
        }
        // **diff の画面を出している間は、編集の操作を面へ回す**（v2.3.0 R-02）。
        // 編集中の文書を差し替える操作は受け付けない
        if self.diff_screen.is_some() && self.settings_screen.is_none() && self.browser.is_none() {
            match diff::route(&message) {
                diff::Route::Pane => {
                    let task = self.route_to_pane(message);
                    return self.sync_search(task);
                }
                diff::Route::Save => {
                    let focus = self
                        .diff_screen
                        .as_ref()
                        .map_or(crate::diff::Side::Right, |screen| screen.focus);
                    return self.save_pane(focus);
                }
                diff::Route::Blocked => return Task::none(),
                diff::Route::Pass => {}
            }
        }
        // **マージの画面では、編集の操作を結果の面へ回す**（v2.6.0 R-04 c）。次・前の違いと写すは、衝突を移る・取るに読み替える
        if self.merge_screen.is_some()
            && self.diff_screen.is_none()
            && self.settings_screen.is_none()
            && self.browser.is_none()
        {
            use crate::diff::merge::Take;
            match &message {
                Message::Diff(diff::DiffMessage::Next) => {
                    return self.merge_message(MergeMessage::Next)
                }
                Message::Diff(diff::DiffMessage::Previous) => {
                    return self.merge_message(MergeMessage::Previous)
                }
                Message::Diff(diff::DiffMessage::CopyTo(crate::diff::Side::Right)) => {
                    return self.merge_message(MergeMessage::Take(Take::Left))
                }
                Message::Diff(diff::DiffMessage::CopyTo(crate::diff::Side::Left)) => {
                    return self.merge_message(MergeMessage::Take(Take::Right))
                }
                _ => {}
            }
            match diff::route(&message) {
                diff::Route::Pane => {
                    let task = self.route_to_merge(message);
                    return self.sync_search(task);
                }
                diff::Route::Save => return self.merge_message(MergeMessage::Save),
                diff::Route::Blocked => return Task::none(),
                diff::Route::Pass => {}
            }
        }
        // フォルダーの比較の画面では、本文を書き換える操作を受け付けない（v2.6.0 R-04 a）
        if (self.folder_screen.is_some() || self.folder_search.is_some())
            && self.diff_screen.is_none()
            && self.settings_screen.is_none()
            && self.browser.is_none()
            && diff::route(&message) != diff::Route::Pass
        {
            return Task::none();
        }
        // 遠くへ飛んだら元の位置を移動の履歴に積む（v3.4.0 R-13）
        let origin = self.jump_origin(&message);
        let task = self.handle(message);
        self.note_jump(origin);
        // 外から比べ方が変わっていたら、出している diff の画面へ移す（v2.3.0 R-02）
        let task = if std::mem::take(&mut self.diff_resync) {
            Task::batch([task, self.sync_diff_options()])
        } else {
            task
        };

        // 折り返しの表を合わせる（v2.2.0）
        self.sync_wrap();

        // Marp の文書ならスライドに分ける（v2.4.0 R-07 7a）。出口の 1 か所で見る
        self.sync_deck();
        // Marp の指示の候補（v2.4.0 R-07 7b）
        self.sync_completion();
        // 括弧の強調・自動で閉じた印（v3.4.0 R-02・R-06）
        self.sync_aids();
        // 検索の欄を語に揃える（v3.5.1。履歴・選んだ文字・試験の口で語が変わったとき）
        self.sync_search_box();
        // WYSIWYG に入れない文書になったら（大きいファイルを開いた・テキストとして読んだ）、分割に戻す（v2.5.0 R-01）
        self.guard_wysiwyg();
        // 触った表の桁をそろえる・図の小窓を開く（v2.5.1 R-01）。キャレットの行き先は出口で見る
        self.settle_table();
        self.track_figure();

        // **畳んだ中へキャレットが入ったら開く**（R-20）。入口は検索・行へ
        // ジャンプ・取り消しなどいくつもあるので、出口の 1 か所で見る
        self.ensure_caret_unfolded();

        // **編集で一致の位置はずれる。** 走査し直すまで印は出さない（§10.38）。
        // ここ 1 か所で見るのは、編集の入口が入力・後退・取り消し・置換と
        // 複数あり、それぞれで思い出すと必ずどれかを落とすためである
        self.sync_search(task)
    }

    /// いまの検索の相手（v2.8.0 R-02）。比べる画面ではいま入力のある面
    fn search_target_now(&self) -> SearchTarget {
        if let Some(screen) = &self.diff_screen {
            if screen.is_unified() {
                SearchTarget::Unified
            } else {
                SearchTarget::Diff(screen.focus)
            }
        } else if let Some(screen) = &self.merge_screen {
            SearchTarget::Merge(screen.focus)
        } else {
            SearchTarget::Main
        }
    }

    /// 検索を相手に合わせる（v2.8.0 R-02）。比べる画面を開いた・閉じたら検索の欄を閉じ、面が変わったら
    /// 一致を捨てて探し直す。**編集で一致の位置はずれる**ので、走査し直すまで印は出さない（§10.38）
    fn sync_search(&mut self, task: Task<Message>) -> Task<Message> {
        let now = self.search_target_now();
        if now != self.search_target {
            let old = std::mem::replace(&mut self.search_target, now);
            if old == SearchTarget::Main || now == SearchTarget::Main {
                self.search.open = false;
                self.search_focused = false;
                self.search.matches.clear();
                self.search.searching = false;
                self.search.generation += 1;
                self.search.stale = false;
            } else {
                self.search.invalidate();
            }
        }
        // ここ 1 か所で見るのは、編集の入口が入力・後退・取り消し・置換と
        // 複数あり、それぞれで思い出すと必ずどれかを落とすためである
        if std::mem::take(&mut self.search.stale) && self.search.open {
            // **既定では飛ばない。** 打った場所に留まる。
            // 「置換」だけは明示の操作なので、次の一致へ移る
            let jump = self.search.take_jump();
            let rescan = self.in_search_target(|app| app.run_search_with(jump));
            return Task::batch([task, rescan]);
        }
        task
    }

    /// 検索の相手の文書で `f` を行う（比べる画面の面なら、その面を本文と入れ替えて）
    fn in_search_target<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        match self.search_target {
            SearchTarget::Main => f(self),
            SearchTarget::Diff(side) => self.in_pane(side, f),
            SearchTarget::Unified => self.in_unified_pane(f),
            SearchTarget::Merge(pane) => self.in_merge_pane(pane, f),
        }
    }

    /// 面に塗る検索の一致（その面が検索の相手のときだけ。v2.8.0 R-02）
    pub(super) fn search_highlight(
        &self,
        target: SearchTarget,
    ) -> (&[crate::search::Match], Option<crate::search::Match>) {
        if self.search.open && self.search_target == target {
            (&self.search.matches, self.search.current_match())
        } else {
            (&[], None)
        }
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        // **開いたメニューは、次の操作で閉じる。**
        // 枠の外を押しても閉じるようにしたいが、iced には「どこを押したか」を
        // 外から見る口が無い。代わりに「何かをしたら閉じる」で近づける
        if self.open_menu.is_some() && closes_menu(&message) {
            self.open_menu = None;
        }

        match message {
            Message::OpenMenu(menu) => {
                // 同じ見出しをもう一度押したら閉じる
                self.open_menu = (self.open_menu != Some(menu)).then_some(menu);
                self.reset_menu_cursor();
            }
            // メニューの階層（v3 R-05）
            Message::MenuHover { sub, index } => self.menu_hover(sub, index),
            Message::MenuScrolled { sub, y } => self.menu_scrolled(sub, y),
            Message::MenuTick => return self.menu_tick(),
            Message::NoticeHover(over) => self.notice_hover = over,
            Message::OverlayGrab(kind) => self.overlay_drag = Some((kind, None)),
            Message::OverlayDrag(at) => self.drag_overlay(at),
            Message::OverlayRelease => {
                if self.overlay_drag.take().is_some() {
                    self.touch_settings();
                }
            }
            Message::OverlayReset(kind) => {
                self.overlay_drag = None;
                match kind {
                    OverlayKind::Search => self.settings.search_offset = (0.0, 0.0),
                    OverlayKind::Notice => self.settings.notice_offset = (0.0, 0.0),
                }
                self.touch_settings();
            }
            Message::SearchEdit(action) => {
                self.search_focused = true;
                let edit = action.is_edit();
                self.search_box.perform(action);
                let query = search_box_text(&self.search_box);
                if edit && query != self.search.query {
                    return self.update(Message::SearchInput(query));
                }
            }
            Message::ReplaceEdit(action) => {
                self.search_focused = true;
                let edit = action.is_edit();
                self.replace_box.perform(action);
                let text = search_box_text(&self.replace_box);
                if edit && text != self.search.replacement {
                    return self.update(Message::ReplaceInput(text));
                }
            }
            Message::NoticeTick => self.notice_tick(std::time::Instant::now()),
            Message::MenuArrowHover(arrow) => self.menu_arrow_hover(arrow),
            Message::MenuArrowPress { sub, up } => return self.menu_arrow_press(sub, up),
            Message::MenuKey(key) => return self.menu_key(key),
            // OS のメニュー（v3 R-06）
            Message::NativeMenuPoll => return self.poll_native_menu(),
            // **イースターエッグを出していれば、Esc は About に戻るだけ**（v2.5.0 R-04）
            Message::CloseMenu if self.egg.egg.is_some() => self.egg.egg = None,
            Message::CloseMenu => {
                // `Esc` は開いているものを閉じる。**両方まとめて閉じる**
                self.open_menu = None;
                self.reset_menu_cursor();
                self.about_open = false;
            }
            // 右クリックのメニュー。**開いていても、押した所で開き直す**（同じ所を押しても閉じない）
            Message::OpenContextMenu { menu, at } => {
                self.reading.value = None;
                self.open_menu = Some(menu);
                self.context_at = at;
                self.reset_menu_cursor();
            }
            Message::DismissMenu => {
                self.open_menu = None;
                self.reset_menu_cursor();
            }
            Message::DismissContextMenu => {
                if self.open_menu.is_some_and(menu::Menu::is_context) {
                    self.open_menu = None;
                    self.reset_menu_cursor();
                }
            }
            Message::Cut => return self.cut(),
            Message::Copy => return self.copy(),
            Message::Paste => {
                if self.editing_blocked() {
                    return Task::none();
                }
                return self.paste();
            }
            Message::Pasted(text) => {
                if let Some(text) = text {
                    self.paste_text(&normalize_newlines(&text));
                }
            }
            Message::ClipboardImage(found) => return self.pasted_image(found),
            Message::ReopenAs(encoding) => return self.reopen_as(encoding),
            Message::SaveWithEncoding(encoding, has_bom) => {
                return self.save_now(needs_save_as(&self.meta), SaveAs::With(encoding, has_bom))
            }
            Message::SaveWithLineEnding(ending) => {
                return self.save_now(needs_save_as(&self.meta), SaveAs::Newline(ending))
            }
            // **ほかの窓で開いていれば、その窓を前に出す**（v3 R-15）。開く前に問い合わせる
            Message::FileDropped(path) => {
                // 画像はこの文書へ入れる（開くのではない。問い合わせない）
                if self.drop_image(&path) {
                    return Task::none();
                }
                return self.open_unless_elsewhere(path, OpenNext::Drop);
            }
            Message::OpenRecent(path) => return self.open_unless_elsewhere(path, OpenNext::Recent),
            Message::OpenElsewhere(path, next, elsewhere) => {
                return self.opened_elsewhere(path, next, elsewhere)
            }
            Message::ToggleInvisibles => {
                self.settings.show_invisibles = !self.settings.show_invisibles;
                self.touch_settings();
            }
            Message::ToggleGremlins => {
                self.settings.show_gremlins = !self.settings.show_gremlins;
                self.touch_settings();
            }
            Message::SetTabWidth(width) => {
                self.settings.tab_width = width.max(1);
                self.touch_settings();
            }
            Message::OpenBrowser => {
                if self.browser.is_none() && !self.picking {
                    let picker = picker::Picker::open();
                    let browser = browser_from(&picker, &self.meta);
                    self.picking = true;
                    return self.ask_in_app(browser).map(Message::PickedOpen);
                }
            }
            Message::BrowserMove(delta) => {
                if let Some(browser) = self.browser.as_mut() {
                    browser.select(delta);
                }
            }
            Message::BrowserPick(index) => {
                if let Some(browser) = self.browser.as_mut() {
                    browser.selected = index.min(browser.entries.len().saturating_sub(1));
                }
            }
            Message::BrowserActivate => {
                if let Some(browser) = self.browser.as_mut() {
                    if let Some(path) = browser.activate() {
                        self.answer_browser(Some(path));
                    }
                }
            }
            Message::BrowserUp => {
                if let Some(browser) = self.browser.as_mut() {
                    browser.up();
                }
            }
            Message::BrowserTyped(typed) => {
                if let Some(browser) = self.browser.as_mut() {
                    browser.typed = typed;
                    browser.error = None;
                }
            }
            Message::BrowserSubmit => {
                if let Some(browser) = self.browser.as_mut() {
                    // **打った欄が空なら、選んでいるものを決める。**
                    // 打っていないのに「見つかりません」と出すのは不親切
                    let chosen = if browser.typed.trim().is_empty() {
                        browser.activate()
                    } else {
                        browser.submit_typed()
                    };
                    if let Some(path) = chosen {
                        self.answer_browser(Some(path));
                    }
                }
            }
            Message::BrowserChooseFolder => {
                let chosen = self
                    .browser
                    .as_ref()
                    .map(|browser| browser.directory.clone());
                self.answer_browser(chosen);
            }
            Message::BrowserCancel => self.answer_browser(None),
            Message::ZoomIn => self.set_zoom(next_zoom(self.settings.zoom, true)),
            Message::ZoomOut => self.set_zoom(next_zoom(self.settings.zoom, false)),
            Message::ZoomReset => self.set_zoom(1.0),
            Message::SelectAll => self.select_all(),
            // マルチカーソル（v3 R-11）
            Message::AddCaret(down) => self.add_caret(down),
            Message::SelectOccurrence(all) => self.select_occurrence(all),
            Message::Transform(which) => self.transform(which),
            Message::Indent(deeper) => self.reindent(deeper),
            Message::DuplicateLine => self.duplicate_line(),
            Message::DeleteLine => self.delete_line(),
            Message::JoinLines => self.join_lines(),
            Message::InsertStamp(stamp) => self.insert(&stamp.now()),
            Message::Plugin(message) => return self.plugin_message(message),
            Message::Ai(message) => return self.ai_message(message),
            Message::AiWidth(delta) => self.ai_width(delta),
            Message::MatchBracket => self.match_bracket(),
            // 一般的なエディタに揃える手助け（v3.4.0）
            Message::Aid(aid) => return self.aid(aid),
            Message::OpenGoto => {
                self.goto = Some(String::new());
                return iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::focus(goto_input_id()),
                );
            }
            Message::GotoInput(text) => {
                // **数字だけ受ける。** 打てるのに効かない文字を残さない
                if let Some(goto) = &mut self.goto {
                    *goto = text.chars().filter(char::is_ascii_digit).collect();
                }
            }
            Message::GotoSubmit => return self.goto_line(),
            Message::CloseGoto => {
                self.goto = None;
                return self.focus_editor_now();
            }
            Message::Undo => self.undo(),
            Message::Redo => self.redo(),
            Message::OpenAbout => {
                self.about_open = true;
                self.egg_reset();
            }
            Message::CloseAbout => {
                self.about_open = false;
                self.egg_reset();
            }
            Message::AboutLicense(message) => self.about_license(message),
            Message::FrontMatter(action) => self.front_action(action),
            Message::Folder(message) => return self.folder_message(message),
            Message::FolderSearch(message) => return self.folder_search_message(message),
            Message::Merge(message) => return self.merge_message(message),
            // イースターエッグ（v2.5.0 R-04）
            Message::EggPoke(spot) => self.egg_poke(spot),
            Message::EggKey(key) => self.egg_key(key),
            Message::EggTick => self.egg_tick(),
            Message::BlinkCaret => {
                self.flush_settings();
                self.flush_draft();
                // **他の窓が変えた設定を取り込む**（v2.1.0）
                self.poll_settings();
                // 設定画面「MCP」を出していれば、手元の HTTP の受け手を見直す（6d。受け始めは少し遅れる）
                if let Some(screen) = self
                    .settings_screen
                    .as_mut()
                    .filter(|screen| screen.page == settings_view::SettingsPage::Mcp)
                {
                    screen.mcp_host = crate::mcp::http::current();
                }
                // 外の変更（R-21）と自動保存（R-22）も同じ刻みで見る
                let watch = self.poll_external();
                let save = self.flush_autosave();
                // 変えた行の印を比べ直す（v3.4.0 R-14。打鍵が止まってから裏で）
                let marks = self.poll_change_marks();
                // 文書全体の字数（v3.5.0 R-05。打鍵が止まってから裏で）
                let counts = self.poll_counts();
                // **届いた図を取り込む。** 取り込むと高さが変わりうるので、
                // 次の描画でレイアウトし直される（§16.5 の置き換え）
                if !self.embeds.poll().is_empty() {
                    self.preview.embeds_pending = self.embeds.pending();
                }
                // 計測中は点滅させない（描画の増減が結果に混ざるため）
                if self.bench.is_none() {
                    self.editor.caret_visible = !self.editor.caret_visible;
                }
                // 保存してあるファイルの大きさ（v2.5.0 R-02。保存・外での書き換えに追いつく）
                self.refresh_saved_bytes();
                // diff の面は、打鍵を受けている面だけ点滅させる（v2.3.0 R-02）
                self.diff_blink();
                return Task::batch([watch, save, marks, counts]);
            }
            Message::BenchTick => return self.bench_tick(),
            Message::Diff(message) => return self.diff_message(message),
            Message::EyeMarkSelection => self.add_selection_to_eye(),
            Message::Toc(command) => self.toc_command(command),
            Message::Lint(message) => self.lint_message(message),
            Message::OpenCommandPalette => return self.open_command_palette(),
            Message::CommandPaletteInput(query) => {
                if let Some(palette) = self.command_palette.as_mut() {
                    *palette = query;
                }
            }
            Message::CommandPaletteSubmit => return self.run_palette(None),
            Message::CommandPalettePick(index) => return self.run_palette(Some(index)),
            Message::CloseCommandPalette => return self.close_command_palette(),
            Message::ToggleKeyList => return self.toggle_key_list(),
            Message::OpenSnippetPicker => {
                if self.editing_blocked() {
                    return Task::none();
                }
                return self.open_snippet_picker();
            }
            Message::SnippetPickerInput(query) => {
                if let Some(picker) = self.snippet_picker.as_mut() {
                    *picker = query;
                }
            }
            Message::SnippetPickerSubmit => return self.pick_snippet(None),
            Message::SnippetPickerPick(index) => return self.pick_snippet(Some(index)),
            Message::CloseSnippetPicker => {
                self.snippet_picker = None;
                return self.focus_editor_now();
            }
            Message::CloseCompletion => self.close_completion(),
            // 検査の直し・フォーマッター（v2.5.0 R-03）
            Message::Tidy(tool, trigger) => self.tidy(tool, trigger),
            Message::Restructure(kind) => self.restructure(kind),
            Message::TableEdit(edit) => self.table_command(edit),
            // URL を開く（v2.4.0 R-09）
            Message::OpenUrlDialog => return self.open_url_dialog(),
            Message::UrlInput(text) => {
                if let Some(dialog) = self.url_dialog.as_mut() {
                    dialog.input = text;
                    dialog.error = None;
                }
            }
            Message::UrlSubmit(chosen) => return self.submit_url(chosen),
            Message::CloseUrlDialog => {
                self.url_dialog = None;
                return self.focus_editor_now();
            }
            Message::UrlFetched(fetched) => self.open_fetched(&fetched),
            Message::TogglePresentation => return self.toggle_presentation(),
            Message::PresentStep(step) => self.step_presentation(step),
            Message::PresentTo(slide) => self.present_to(slide),
            Message::Editor(action) => {
                // **本文を触ったら焦点を戻す**（§10.40）。
                // 巻き上げだけでは戻さない——読みながら検索語を直すことがある
                let touched = !matches!(
                    action,
                    Action::Scrolled { .. }
                        | Action::ScrolledX { .. }
                        | Action::ScrollXTo { .. }
                        | Action::FollowEnd { .. }
                        | Action::EndShown
                        | Action::WrapColumns(_)
                        | Action::HoverLink(_)
                );
                // **本文を触ったら、写す先はエディタへ戻す**（v2.2.0）
                if touched {
                    self.preview_selection = None;
                }
                let task = self.apply(action);
                if touched {
                    return Task::batch([task, self.focus_editor()]);
                }
                return task;
            }
            Message::Preview(PreviewAction::LinkHover(link)) => {
                self.left_link();
                self.hover_preview_link(link);
            }
            // リンク先のプレビュー（v5.1.0 R-07）
            Message::Preview(PreviewAction::LinkRest { block, text, area }) => {
                return self.rest_on_link(block, &text, area)
            }
            Message::Reading(message) => return self.reading(message),
            // プレビューのリンク（R-19）
            Message::Preview(PreviewAction::LinkClicked { block, text }) => {
                return self.preview_link(block, &text)
            }
            Message::Preview(PreviewAction::JumpToSource { block, line }) => {
                return self.jump_from_preview(block, line)
            }
            Message::Preview(PreviewAction::CopyCode { block }) => return self.copy_code(block),
            // 右クリック。**WYSIWYG では編集画面のメニュー**（その場で直すので、切り取り・貼り付けが要る）
            Message::Preview(PreviewAction::ContextMenu { at, value }) => {
                self.close_peek();
                let menu = if self.mode == ViewMode::Wysiwyg {
                    menu::Menu::EditorContext
                } else {
                    menu::Menu::PreviewContext
                };
                let task = self.update(Message::OpenContextMenu { menu, at });
                // 押した所の伏せ字（v5.1.0 R-06。「値をコピー」に使う）
                self.reading.value = value.map(|value| (self.document.version(), value));
                return task;
            }
            // `<details>` の見出し（v2.9.0 R-03）
            Message::Preview(PreviewAction::ToggleDetails { block }) => self.toggle_details(block),
            Message::Preview(PreviewAction::OpenFigure { block }) => {
                return self.open_figure(block)
            }
            Message::Figure(message) => return self.figure_message(message),
            Message::FileFigure(message) => self.file_figure_message(message),
            // WYSIWYG（v2.5.0 R-01 a）。IME は編集画面と同じ道
            Message::Preview(PreviewAction::Wysiwyg(action)) => {
                self.preview_selection = None;
                if let crate::render::WysiwygAction::Tab { shift } = action {
                    // **表の中ならセルを動く**（v2.5.1 R-01）
                    if self.table_tab(shift) {
                        self.editor.caret_visible = true;
                        return Task::none();
                    }
                    // **リストの項目なら字下げ・戻す**（v2.5.0 R-01 b）。ほかは編集画面と同じ道
                    if self.caret_on_item() {
                        self.restructure(crate::render::Restructure::Indent { outdent: shift });
                        self.editor.caret_visible = true;
                        return Task::none();
                    }
                    return self.apply(Action::Tab { shift });
                }
                self.wysiwyg(action);
                self.editor.caret_visible = true;
            }
            Message::Preview(PreviewAction::Ime(ime)) => return self.apply(Action::Ime(ime)),
            Message::Preview(action) => self.apply_preview(action),
            Message::SetMode(ViewMode::Wysiwyg) if !self.settings.wysiwyg => {}
            Message::SetMode(ViewMode::Wysiwyg)
                if !self.wysiwyg_fits() || self.document.is_plain() =>
            {
                self.notice = Some(notice::Notice::plain(if self.document.is_plain() {
                    "テキストとして開いている文書は WYSIWYG で編集できません".to_owned()
                } else {
                    format!(
                        "WYSIWYG で開けるのは {} KB までの文書です（[設定] → [エディタ] で変更できます）",
                        self.settings.wysiwyg_limit_kb
                    )
                }));
            }
            Message::SetMode(mode) => {
                self.mode = mode;
                self.link_hover = None;
                // **WYSIWYG は起動時の表示にしない**（大きい文書を開いて動かなくなるのを避ける）
                self.settings.view_mode = match mode {
                    ViewMode::Edit => crate::io::settings::ViewMode::Edit,
                    ViewMode::Preview => crate::io::settings::ViewMode::Preview,
                    ViewMode::Split | ViewMode::Wysiwyg => crate::io::settings::ViewMode::Split,
                };
                self.touch_settings();
                self.sync_from_editor();
            }
            Message::CloseRequested => {
                // 閉じるときに当てる設定なら当てる（v2.5.0 R-03。当てて変わったら保存する）
                self.tidy_before_exit();
                // **閉じる前に確認する**（§18.2）。確認が要るなら進めない
                if !self.begin(Pending::Exit) {
                    return Task::none();
                }
                return self.run_pending();
            }
            // 前回の異常終了で残ったもの（§18.3）
            Message::RestoreDraft => return self.restore_draft(),
            Message::DiscardDraft => {
                self.draft = None;
                crate::io::recover::discard();
            }
            Message::ToggleAutosaveDraft => {
                self.settings.autosave_draft = !self.settings.autosave_draft;
                self.touch_settings();
                if self.settings.autosave_draft {
                    // 入れた時点で 1 度書く（次の編集まで無防備にしない）
                    self.draft_touched = Some(std::time::Instant::now());
                } else {
                    // **切ったら消す。** 残すと、古い内容での復元を聞かれる
                    self.draft_touched = None;
                    crate::io::recover::discard();
                }
            }
            Message::ModifiersChanged(modifiers) => self.modifiers = modifiers,
            // **割り当て文字**（§7.2）。`Alt` なら見出しを開き、
            // そうでなければ開いている中身から選ぶ
            Message::AccessKey { key, alt } => {
                if alt {
                    let upper = key.to_ascii_uppercase();
                    if let Some(found) = menu::Menu::ALL.into_iter().find(|m| m.access() == upper) {
                        self.open_menu = (self.open_menu != Some(found)).then_some(found);
                    }
                    return Task::none();
                }
                let Some(open) = self.open_menu else {
                    return Task::none();
                };
                let Some(message) = menu::find_access(open, self.menu_context(), key) else {
                    return Task::none();
                };
                // 下の階層は開いて、その中へ入る（v3 R-05。`→` と同じ）
                if let Message::ToggleSubmenu(which) = message {
                    return self.enter_submenu(which);
                }
                // **選んだら閉じる**
                self.open_menu = None;
                self.reset_menu_cursor();
                return self.update(message);
            }
            // **`Shift` なら前の一致へ**（§10.40）
            Message::SearchSubmit => {
                self.search_focused = true;
                self.remember_search();
                self.step_search(!self.modifiers.shift());
            }
            Message::FocusSearch => return self.focus_search(),
            Message::ToggleSubmenu(which) => {
                // 同じものをもう一度押したら閉じる
                self.open_submenu = (self.open_submenu != Some(which)).then_some(which);
                // いまいる行をその見出しへ（v3 R-05）
                self.point_at_fold(which);
            }
            Message::OpenSearch => {
                self.search.open = true;
                // 起点はいまのキャレット・選択（v3.5.1）
                self.search.origin = None;
                self.search.landed = None;
                let focus = self.focus_search();
                // **閉じたときに捨てた一致を取り戻す**（§10.40）。
                // 語は残しているので、走査し直さないと「見つかりません」になる
                if self.search.needs_rescan() {
                    return Task::batch([focus, self.run_search()]);
                }
                return focus;
            }
            Message::CloseSearch => {
                self.search.open = false;
                self.search_focused = false;
                // **強調は消すが、語は残す**（次に開いたとき打ち直さずに済む）。
                // 捨てた一致は開き直したときに取り戻す（`needs_rescan`）
                self.search.matches.clear();
                self.search.searching = false;
            }
            Message::SearchInput(query) => {
                // **触ったら焦点はこちら。** 本文を inert にして二重入力を防ぐ
                self.search_focused = true;
                self.search.query = query;
                self.reset_history_cursor();
                return self.run_search();
            }
            Message::ReplaceInput(text) => {
                self.search_focused = true;
                self.search.replacement = text;
                self.reset_history_cursor();
            }
            Message::ToggleReplace => {
                self.search.replacing = !self.search.replacing;
            }
            Message::ToggleRegex => {
                self.search.use_regex = !self.search.use_regex;
                return self.run_search();
            }
            Message::ToggleCase => {
                self.search.case_sensitive = !self.search.case_sensitive;
                return self.run_search();
            }
            // 単語単位（v3 R-09）。検索バーが閉じていても切り替え、開いていれば探し直す
            Message::ToggleWholeWord => {
                self.search.whole_word = !self.search.whole_word;
                if self.search.open {
                    return self.run_search();
                }
            }
            // 置換の打鍵・メニュー（v3.5.1）。置換の欄が閉じていれば、置換せずに開く
            Message::ReplaceKey(all) => {
                if !self.search.open || !self.search.replacing {
                    self.search.replacing = true;
                    if !self.search.open {
                        return self.update(Message::OpenSearch);
                    }
                    return Task::none();
                }
                return self.update(if all {
                    Message::ReplaceAll
                } else {
                    Message::ReplaceOne
                });
            }
            Message::ReplaceOne => {
                self.remember_replacement();
                return self.replace_one();
            }
            Message::ReplaceAll => {
                self.remember_replacement();
                return self.replace_all();
            }
            Message::SearchStep(forward) => {
                // F3 で閉じた検索を開く（v3.5.1。開けば一致を探し直す）
                if !self.search.open {
                    return self.update(Message::OpenSearch);
                }
                // 探した語を履歴に残す（v3.4.0 R-04）
                self.remember_search();
                self.step_search(forward);
            }
            Message::SearchFound {
                generation,
                found,
                jump,
            } => {
                // **古い結果は捨てる。** 打鍵ごとに投げるため追い越しが起きる
                if generation != self.search.generation {
                    return Task::none();
                }
                match found {
                    Ok(found) => {
                        // **起点（キャレット）から数える**（v3.5.1）。先頭の 1 件目へは戻さない
                        let origin = self.search_origin();
                        self.search.accept_near(found, origin);
                        if jump {
                            self.jump_to_match();
                        }
                    }
                    // **落ちた理由を画面に出す**（§10.32）
                    Err(reason) => {
                        self.search.accept(crate::search::Found::default());
                        self.notice = Some(notice::Notice::plain(reason));
                    }
                }
            }
            Message::ToggleToc => {
                self.settings.toc_visible = !self.settings.toc_visible;
                self.rebuild_toc();
                self.touch_settings();
            }
            Message::TocWidth(delta) => {
                self.settings.toc_width =
                    (self.settings.toc_width + delta).clamp(TOC_MIN_WIDTH, TOC_MAX_WIDTH);
                self.touch_settings();
            }
            Message::SplitRatio(delta) => {
                // **px を比率へ直す。** つまみは px でしか動きを知らない
                let area = self.split_area_width();
                self.settings.split_ratio =
                    (self.settings.split_ratio + delta / area).clamp(SPLIT_MIN, SPLIT_MAX);
                self.touch_settings();
            }
            Message::ToggleSync => {
                self.settings.scroll_sync = !self.settings.scroll_sync;
                self.touch_settings();
                // 入れた瞬間に合わせる。**次にスクロールするまで揃わないのは分かりにくい**
                self.sync_from_editor();
            }
            Message::JumpTo(index) => self.jump_to(index),
            Message::WindowResized(width) => self.window_width = width,
            Message::WindowSized(size) => {
                self.clear_acrylic_ground();
                self.window_width = size.width;
                self.window_height = size.height;
                // **全画面の大きさは覚えない**（v2.3.0 R-13）。次に開くと画面いっぱいの窓になる
                if !self.focus_mode {
                    self.window_size = Some(size);
                }
            }
            Message::WindowMoved(position) => {
                if !self.focus_mode {
                    self.window_position = Some(position);
                }
            }
            Message::PickedOpen(path) => {
                self.picking = false;
                let choice = self.browser_choice.take();
                let Some(path) = path else {
                    return Task::none();
                };
                // **自前の選択で文字コードを選んでいたら、それで読む**（R-04）
                let forced = choice.and_then(|choice| choice.open);
                // ほかの窓で開いていれば、その窓を前に出す（v3 R-15）
                return self.open_unless_elsewhere(path, OpenNext::Load(forced));
            }
            Message::PickedSave(path, how) => {
                self.picking = false;
                let how = match self.browser_choice.take().and_then(|choice| choice.save) {
                    Some((encoding, bom, ending)) if how == SaveAs::Keep => {
                        SaveAs::Full(encoding, bom, ending)
                    }
                    _ => how,
                };
                return self.finish_pick_save(path, how);
            }
            Message::PickedExport(path, format) => {
                self.picking = false;
                if let Some(path) = path {
                    self.show_export_dialog(path, format);
                }
            }
            Message::PickedExportAgain(path) => {
                self.picking = false;
                if let (Some(path), Some(dialog)) = (path, self.export_dialog.as_mut()) {
                    dialog.destination = path;
                }
            }
            Message::SetTheme(theme) => {
                self.settings.theme = theme;
                self.touch_settings();
            }
            Message::File(command) => return self.start_file_command(command),
            Message::Answer(answer) => return self.answer_confirm(answer),
            Message::Loaded(result) => self.finish_load(result),
            Message::Preloaded(preloaded) => {
                if let Some(outcome) = preloaded.take() {
                    self.finish_preload(outcome);
                }
            }
            Message::Saved(result) => self.finish_save(result),
            Message::Exported(result) => self.finish_export(result),
            Message::StartExport => return self.export_pdf(),
            Message::DismissExportDialog => self.export_dialog = None,
            Message::SetExportRange(kind) => {
                if let Some(dialog) = &mut self.export_dialog {
                    dialog.kind = kind;
                }
            }
            Message::SelectExportHeading(index) => {
                if let Some(dialog) = &mut self.export_dialog {
                    dialog.heading = index;
                    // 選んだら、その指定に切り替える（押しただけで効くように）
                    dialog.kind = RangeKind::Heading;
                }
            }
            Message::SetExportFrom(text) => {
                if let Some(dialog) = &mut self.export_dialog {
                    dialog.from = text;
                    dialog.kind = RangeKind::Pages;
                }
            }
            Message::SetExportCount(text) => {
                if let Some(dialog) = &mut self.export_dialog {
                    dialog.count = text;
                    dialog.kind = RangeKind::Pages;
                }
            }
            Message::BrowseExportDestination => {
                let format = self
                    .export_dialog
                    .as_ref()
                    .map_or(Format::Pdf, |d| d.format);
                return self
                    .ask(export_picker(&self.meta, format))
                    .map(Message::PickedExportAgain);
            }
            Message::CancelExport => {
                // **止めるのはワーカー。** ここでは印を立てるだけで、
                // 後始末は出力側が各ページで見て行う
                if let Some(job) = &self.export {
                    job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            Message::DismissNotice => self.notice = None,
            Message::OpenNoticeLink => self.open_notice_link(),
            Message::Noop => {}
            Message::Automation(line) => return self.automation(&line),
            Message::AutomationShot { id, path, shot } => self.automation_shot(&id, &path, shot),
            Message::AutomationReply { id, result } => self.automation_reply(&id, &result),

            // --- v2.1.0 ---
            Message::KeyChord { chord, free } => return self.key_chord(chord, free),
            Message::NewWindow => self.spawn_window(None),
            Message::OpenInNewWindow => {
                if !self.picking {
                    return self
                        .ask(picker::Picker::open())
                        .map(Message::PickedOpenInNewWindow);
                }
            }
            Message::PickedOpenInNewWindow(path) => {
                self.picking = false;
                self.browser_choice = None;
                if let Some(path) = path {
                    self.spawn_window(Some(&path));
                }
            }
            Message::OpenSettings => {
                self.open_settings();
                // 「いまの窓を使う」のために、位置と大きさを聞いておく。常駐の状態も（v5.2.0 R-12）
                return Task::batch([self.query_geometry(), self.sync_resident()]);
            }
            Message::CloseSettings => self.settings_screen = None,
            Message::SettingsQuery(query) => {
                if let Some(screen) = self.settings_screen.as_mut() {
                    screen.query = query;
                }
            }
            Message::SettingsJump(page) => {
                if let Some(screen) = self.settings_screen.as_mut() {
                    screen.query.clear();
                }
                return self.update(Message::SettingsPage(page));
            }
            Message::SettingsPage(page) => {
                if let Some(screen) = self.settings_screen.as_mut() {
                    screen.page = page;
                    screen.capturing = None;
                    // **MCP の呼ばれた記録は、分類を開いたときに読む**（描くたびには読まない）
                    if page == settings_view::SettingsPage::Mcp {
                        screen.mcp_log = crate::io::mcp_access::recent(100);
                        screen.mcp_host = crate::mcp::http::current();
                    }
                }
            }
            Message::Setting(change) => {
                // 常駐とクイックメモ（v5.2.0 R-12）。**書いてから読み直させる**
                let resident = matches!(
                    &change,
                    settings_view::SettingChange::Aid(key, _)
                        if aid_settings_view::RESIDENT_KEYS.contains(key)
                );
                let task = self.apply_setting(change);
                if resident {
                    self.touch_settings_now();
                    return Task::batch([task, self.sync_resident()]);
                }
                return task;
            }
            Message::OpenEncodingDialog => self.open_encoding_dialog(),
            Message::CloseEncodingDialog => self.encoding_dialog = None,
            Message::EncodingChoice(choice) => {
                if let Some(dialog) = self.encoding_dialog.as_mut() {
                    dialog.apply(choice);
                } else if let Some(browser) = self.browser.as_mut() {
                    browser.choose(choice);
                }
            }
            Message::EncodingApply(action) => return self.apply_encoding_action(action),
            Message::ToggleComment { block } => {
                if !self.editing_blocked() {
                    self.toggle_comment(block);
                }
            }
            Message::Format(kind) => {
                if !self.editing_blocked() {
                    self.format(kind);
                }
            }
            Message::FormatTable => self.table_edit(features::TableOp::Format),
            Message::TableAddRow => self.table_edit(features::TableOp::AddRow),
            Message::TableAddColumn => self.table_edit(features::TableOp::AddColumn),
            Message::Seek(seek) => return self.seek(seek),
            Message::ClosingBracket => self.closing_bracket(),
            Message::HeadingStep(forward) => self.heading_step(forward),
            Message::OpenHeadingPicker => {
                self.heading_picker = Some(navigation::HeadingPicker::default());
                self.search_focused = true;
                return iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::focus(heading_picker_id()),
                );
            }
            Message::HeadingPickerInput(query) => {
                if let Some(picker) = self.heading_picker.as_mut() {
                    picker.query = query;
                }
            }
            Message::HeadingPickerSubmit => {
                self.submit_heading_picker();
                if self.heading_picker.is_none() {
                    self.search_focused = false;
                    return self.focus_editor_now();
                }
            }
            Message::HeadingPickerPick(index) => {
                self.pick_heading(index);
                self.search_focused = false;
                return self.focus_editor_now();
            }
            Message::CloseHeadingPicker => {
                self.heading_picker = None;
                self.search_focused = false;
                return self.focus_editor_now();
            }
            Message::TocFilter(filter) => self.toc_filter = filter,
            Message::OpenLinkAtCaret => {
                return self.open_link_at(self.editor.cursor_line, self.editor.cursor_column)
            }
            Message::PreviewLink { block, text } => return self.preview_link(block, &text),
            Message::CheckLinks => self.check_links(),
            Message::ResultPick(index) => self.pick_result(index),
            Message::CloseResults => self.results = None,
            Message::Fold => self.fold_here(),
            Message::Unfold => self.unfold_here(),
            Message::FoldAll => self.fold_all(),
            Message::UnfoldAll => self.unfold_all(),
            Message::ToggleReadOnly => self.toggle_read_only(),
            Message::ToggleAlwaysOnTop => return self.toggle_on_top(),
            Message::ToggleFocusMode => return self.toggle_focus_mode(),
            Message::FocusWasMaximized(maximized) => self.focus_was_maximized = maximized,
            Message::ExitGeometry {
                maximized,
                position,
                size,
            } => {
                if self.focus_mode {
                    // **全画面のまま終わるときは、入る前の窓の様子を覚える**（v2.3.0 R-13）
                    self.maximized = self.focus_was_maximized;
                } else {
                    self.maximized = maximized;
                    if position.is_some() {
                        self.window_position = position;
                    }
                    self.window_size = Some(size);
                }
                return self.exit_now();
            }
            Message::PlaceWindow { id, monitor, scale } => {
                return self.place_window(id, monitor, scale)
            }
            Message::ClearRecent => {
                self.settings.recent.clear();
                // タスクバー・Dock の一覧も消す（v3 R-18。試験と試験の口では触らない）
                if !cfg!(test) && !self.automation {
                    crate::recent_docs::clear();
                }
                self.open_submenu = None;
                self.touch_settings_now();
            }
            Message::ExternalStamp(generation, stamp, slow) => {
                self.watch.slow = slow;
                return self.external_checked(generation, stamp);
            }
            Message::BackdropLoaded(wanted, loaded) => self.backdrop_loaded(wanted, loaded),
            Message::MicaWindow(hwnd) => self.mica_window(hwnd),
            Message::AcrylicUnfocused => self.keep_acrylic(),
            Message::Ipc(incoming) => return self.ipc_request(incoming),
            Message::McpAnswer(allowed) => return self.answer_mcp_confirm(allowed),
            Message::MicaLoaded(path, stamp, monitor, loaded) => {
                self.mica_loaded(path, stamp, monitor, loaded)
            }
            Message::ReloadExternal => {
                // **編集中の内容を置き換える。** 帯の文言で断っている（元に戻せる）
                return self.reload_external(false);
            }
            Message::MergeExternal => return self.reload_from(external::Reload::Merge, false),
            Message::ReloadExternalAlways => return self.reload_always(),
            Message::Reloaded(reloaded) => self.finish_reload(*reloaded),
            Message::SaveConflict(answer) => return self.answer_conflict(answer),
            Message::IgnoreExternal => self.ignore_external(),
            // 大きすぎるファイルを全部開く（v3 R-12）。1 回目は確認を出す
            Message::OpenWhole(confirmed) => return self.open_whole(confirmed),
            Message::DismissWholeConfirm => self.whole_confirm = false,
            // 権限を上げて書き終えた（v3 R-14）
            Message::ElevatedSaved(saved) => return self.finish_elevated(*saved),
        }
        Task::none()
    }

    /// 本文を書き換える操作を止めるか。
    ///
    /// **入力欄に焦点があるとき・ダイアログを出しているときは止める。**
    /// 検索欄で `Ctrl + B` を押して本文が太字になってはいけない
    fn editing_blocked(&self) -> bool {
        self.search_focused
            || self.goto.is_some()
            || self.heading_picker.is_some()
            || self.snippet_picker.is_some()
            || self.command_palette.is_some()
            || self.aids.list.is_some()
            || self.aids.macros.naming.is_some()
            || self.reading.vars.is_some()
            || self.figure.is_some()
            || self.save_conflict.is_some()
            || self.mcp_confirm.is_some()
            || self.plugin_confirm.is_some()
            || self.plugin_form.is_some()
            || self.presenting.is_some()
            || self.url_dialog.is_some()
            || self.settings_screen.is_some()
            || self.encoding_dialog.is_some()
            || self.browser.is_some()
            || self.confirming
            || self.draft.is_some()
            || self.export_dialog.is_some()
            || self.about_open
    }

    /// 修飾キー付きの打鍵（R-10）。
    ///
    /// **割り当ての表で引く。** 何も割り当たっていない `Alt` + 文字は、
    /// メニューの割り当て文字として扱う（§7.2）
    fn key_chord(&mut self, chord: keymap::Chord, free: bool) -> Task<Message> {
        // 設定画面で打鍵を待っているなら、それを割り当てる
        if self
            .settings_screen
            .as_ref()
            .is_some_and(|screen| screen.capturing.is_some())
        {
            self.capture_key(chord);
            return Task::none();
        }
        if let Some(command) = self.keymap.lookup(&chord) {
            // **OS のメニューが受け持つ打鍵は扱わない**（v3 R-06。macOS。メニューが先に取るので、二重に動く）
            if self.native_takes(command) {
                return Task::none();
            }
            // **入力欄が受け取ったものは横取りしない**（§10.40）。
            // ファイルと表示の操作だけは、どこに焦点があっても効く
            if !free && !command.works_in_inputs() {
                return Task::none();
            }
            if !command.works_in_inputs() && self.editing_blocked() {
                return Task::none();
            }
            // 表の整形を切っていたら、打鍵も効かせない（R-16）
            if command == keymap::Command::FormatTable
                && (!self.settings.table_format || !self.markdown_assist())
            {
                return Task::none();
            }
            self.open_menu = None;
            return self.update(command.message());
        }
        // プラグインの打鍵（組み込みに割り当たっていないものだけ）
        if let Some(task) = self.plugin_chord(&chord, free) {
            return task;
        }
        // 割り当て文字（macOS の OS のメニューでは出さない。v3 R-06）
        if chord.alt && !chord.ctrl && !self.native_menu_bar() {
            if let keymap::ChordKey::Char(key) = chord.key {
                return self.update(Message::AccessKey { key, alt: true });
            }
        }
        Task::none()
    }

    /// 保存してあるファイルの大きさを読み直す（v2.5.0 R-02）
    fn refresh_saved_bytes(&mut self) {
        self.saved_bytes = self
            .meta
            .path
            .as_ref()
            .and_then(|path| std::fs::metadata(path).ok())
            .map(|metadata| metadata.len());
    }

    /// 終わる（設定を書いてから）。
    fn exit_now(&mut self) -> Task<Message> {
        self.remember_window();
        // ファイルごとの位置（v3 R-10）
        self.remember_position();
        // AI パネルの子プロセスを止める（v4.0.0 R-10。孫プロセスも）
        self.ai.shutdown();
        // **MCP サーバーへの居場所を消す**（v2.4.0 R-06 6b）
        crate::ipc::unregister(std::process::id());
        // 手元の HTTP を受けていたら、口と合言葉のファイルを消す（6d）
        crate::mcp::http::release();
        // **終了前に設定を書く。** デバウンスの途中で終わると消える
        self.settings_touched = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        self.flush_settings();
        iced::exit()
    }

    /// エディタからの通知を当てる。
    ///
    /// **仕事を返すものがある**（クリップボードは別の糸へ行く）ので、
    /// `Task` を返す。触らないものは `Task::none()` になる
    fn apply(&mut self, action: Action) -> Task<Message> {
        // **候補を出している間の ↑↓・Enter・Tab は候補へ**（v2.4.0 R-07 7b）
        if self.completion_key_action(&action) {
            return Task::none();
        }
        match action {
            // 右クリック。**選んだ範囲の外を押したら、そこへキャレットを動かしてから**メニューを出す。
            // 範囲の中（と、選択が複数のとき）は動かさない。選んだものをそのまま切り取り・コピーできる
            Action::ContextMenu { line, column, at } => {
                let byte = self.document.byte_at(line, column);
                let inside = self.is_multi()
                    || self
                        .selected()
                        .is_some_and(|range| range.start <= byte && byte <= range.end);
                let moved = if inside {
                    Task::none()
                } else {
                    self.apply(Action::Move {
                        movement: crate::render::CursorMove::To { line, column },
                        select: false,
                    })
                };
                let open = self.update(Message::OpenContextMenu {
                    menu: menu::Menu::EditorContext,
                    at,
                });
                return Task::batch([moved, open]);
            }
            Action::Move { movement, select } => {
                // **追加のキャレットがあれば全部を動かす**（v3 R-11）。クリック（行・桁へ飛ぶ）は 1 つに戻す
                self.editor.rect = None;
                if !self.editor.extra.is_empty()
                    && !matches!(movement, crate::render::CursorMove::To { .. })
                {
                    self.move_all(movement, select);
                } else {
                    // **普通の移動で矩形は解ける**（§4.13）
                    self.editor.extra.clear();
                    self.move_caret(movement, select);
                }
            }
            // **選んでいれば行ごと字下げ、選んでいなければ 1 つ入れる**
            // （TeraPad と同じ。§4.9）
            Action::Tab { shift } => {
                // **スニペット**（v2.3.0 R-08）。略語が一致したとき・入力位置を移っている最中だけ
                if self.is_multi() {
                    // 選択が複数なら各所へ 1 段の字を入れる（字下げはしない。v3 R-11・v3.5.0 R-20）
                    if !shift {
                        let unit = self.indent_text();
                        self.insert(&unit);
                    }
                    return Task::none();
                }
                if !shift && self.snippet_tab() {
                    return Task::none();
                }
                if self.selected().is_some() {
                    self.reindent(!shift);
                } else if !shift {
                    // 1 段の字（タブか空白。v3.5.0 R-20）
                    let unit = self.indent_text();
                    self.insert(&unit);
                }
            }
            Action::RectStart { line, column } => {
                // **普通の選択とは同時に持たない**（§4.13）
                self.editor.anchor = None;
                self.editor.extra.clear();
                self.editor.rect = Some(crate::render::RectSelection::at(line, column));
                // 矩形は保つので `place_caret` は使わない
                self.editor.extend_caret(line, column);
            }
            Action::RectExtend { line, column } => {
                if let Some(rect) = &mut self.editor.rect {
                    rect.cursor_line = line;
                    rect.cursor_column = column;
                }
                self.editor.extend_caret(line, column);
            }
            Action::Delete => self.delete_forward(),
            Action::DeleteWord { forward } => self.delete_word(forward),
            // 鍵盤からの切り取り・写し・貼り付け（`Shift + Delete` など）。
            // **メニューと同じ道を通す**（§7.2）
            Action::Cut => return self.cut(),
            Action::Copy => return self.copy(),
            Action::Paste => return iced::clipboard::read().map(Message::Pasted),
            // 普通のダブルクリック・3 回クリックは 1 つに戻す（v3 R-11）
            Action::SelectWord { line, column } => {
                self.clear_carets();
                self.select_word(line, column);
            }
            Action::SelectLine { line } => {
                self.clear_carets();
                self.select_line(line);
            }
            // マルチカーソル（v3 R-11）
            Action::AddWord { line, column } => self.add_word(line, column),
            Action::ClearCarets => self.clear_carets(),
            Action::Scrolled {
                lines,
                max_top_line,
            } => {
                // **端数を繰り越す。** 1 回ぶんを丸めると、高解像度ホイールで
                // ゆっくり回したときに 1 行も動かない（§10.10）
                let step = crate::render::take_whole_lines(&mut self.editor.scroll_carry, lines);
                if step != 0 {
                    let top = self.editor.top_line > 0 || self.editor.top_segment.1 > 0;
                    self.follow_scrolled(follow::Pane::Editor, step < 0 && top);
                }
                if let (true, Some(wrap)) = (step != 0, self.wrap.as_ref()) {
                    // **折り返していれば見た目の段で動かす**（v2.2.0）。上限は最後の段
                    let segment = if self.editor.top_segment.0 == self.editor.top_line {
                        self.editor.top_segment.1
                    } else {
                        0
                    };
                    let top = wrap.row_of(self.editor.top_line, segment) as i64;
                    let ceiling = wrap.total().saturating_sub(1) as i64;
                    let (line, segment) =
                        wrap.position((top + step).clamp(0, ceiling.max(0)) as usize);
                    self.set_top(line, segment);
                } else if step != 0 {
                    // **上限は描画層から来る**（§10.58）。行数ではなく
                    // 「つまみが下端に着く位置」で止めないと、つまみが
                    // 下端に着いたあともホイールで送れて文書が出ていく。
                    // 念のため行数でも抑える
                    let total = self.document.text().len_lines();
                    let ceiling = max_top_line.min(total.saturating_sub(1));
                    // **段で動かす**（R-20）。畳んだ行はホイールの量に数えない
                    let top = self.folds.row_of(self.editor.top_line) as i64;
                    let ceiling = self.folds.row_of(ceiling) as i64;
                    let row = (top + step).clamp(0, ceiling.max(0)) as usize;
                    self.set_top_line(self.folds.line_of(row));
                }
            }
            // **上限は描画層が測って添えてくる**（字幅を知るのはあちらだけ）
            Action::ScrolledX { delta, max } => {
                self.editor.scroll_x =
                    crate::render::advance_scroll_x(self.editor.scroll_x, delta, max);
            }
            // **ここを通るのは、キャレット追従とスクロールバーである。**
            // どちらも同期の対象（§10.59）
            Action::ScrollTo { top_line } => {
                self.follow_scrolled(follow::Pane::Editor, top_line < self.editor.top_line);
                self.set_top_line(top_line);
            }
            Action::ScrollToRow { top_line, segment } => {
                self.follow_scrolled(
                    follow::Pane::Editor,
                    (top_line, segment) < (self.editor.top_line, self.editor.top_segment.1),
                );
                self.set_top(top_line, segment);
            }
            // 末尾への追従（v5.2.0 R-08）。**同期はしない**（プレビューは自分で末尾へ送る）
            Action::FollowEnd {
                top: (line, segment),
            } => {
                if self.follow == follow::Follow::On {
                    self.editor.top_line = line;
                    self.editor.top_segment = (line, segment);
                }
            }
            Action::EndShown => self.follow_resumed(follow::Pane::Editor),
            // **幅が変わったら表を作り直す**（v2.2.0）。作り直しは `update` の出口で
            Action::WrapColumns(columns) => self.wrap_columns = Some(columns),
            Action::ScrollXTo { to } => self.editor.scroll_x = to.max(0.0),
            // **改行はリストを続けるかを先に見る**（R-14）
            Action::Insert(text) => {
                // 選択が複数なら、リストは続けず改行だけを入れる（v3 R-11）
                // 上書き・括弧を自動で閉じる（v3.4.0 R-06）が先に受ける
                if self.typed(&text) {
                    return Task::none();
                }
                // リスト・引用でなければ前の行の字下げを引き継ぐ（v3.5.0 R-01）
                if self.is_multi()
                    || text != "\n"
                    || !(self.continue_list() || self.auto_indent_enter())
                {
                    self.insert(&text);
                }
            }
            // 空の組の間なら両方を消す（v3.4.0 R-06）
            Action::Backspace => {
                if !self.backspace_pair() {
                    self.backspace();
                }
            }
            // `Ctrl` + ホイール（v3.4.0 R-09）
            Action::Zoom(up) => self.set_zoom(next_zoom(self.settings.zoom, up)),
            // 選んだ文字のドラッグ移動（v3.4.0 R-11）
            Action::DragMove { line, column, copy } => self.drag_move(line, column, copy),
            Action::Ime(ime) => self.apply_ime(ime),
            Action::ToggleFold { line } => self.toggle_fold_at(line),
            Action::HoverLink(at) => self.hover_editor_link(at),
            Action::OpenLinkAt { line, column } => {
                // 続けて `Ctrl` + ダブルクリックになったら、いまの選択へ語を足す（v3 R-11）
                self.caret_snapshot = Some(self.selections());
                self.editor.place_caret(line, column);
                return self.open_link_at(line, column);
            }
            // 候補の一覧を押した（v2.4.0 R-07 7b）
            Action::PickCompletion(index) => {
                if let Some(completion) = self.completion.as_mut() {
                    completion.selected = index;
                }
                self.accept_completion();
            }
        }
        Task::none()
    }

    /// 主のキャレットを動かす（矢印・Home・End・ページ送り・クリック）。`select` なら掴んだまま。
    /// マルチカーソル（v3 R-11）では、キャレットを 1 つずつ主へ入れ替えてこれを呼ぶ
    fn move_caret(&mut self, movement: crate::render::CursorMove, select: bool) {
        // Home は字下げの後ろと行頭を行き来する（v3.5.0 R-02）
        let movement = self.smart_home(movement);
        // **掴んでいなければここで掴む**（§4.4 の `Shift` + 移動）
        if select && self.editor.anchor.is_none() {
            self.editor.anchor = Some(self.caret_byte());
        }
        let from = self.editor.cursor_line;
        // **折り返していれば、上下とページ送りは見た目の段で動く**（v2.2.0）
        let rows = match movement {
            crate::render::CursorMove::Up => Some(-1),
            crate::render::CursorMove::Down => Some(1),
            crate::render::CursorMove::Page { down, rows } => {
                Some(if down { rows as i64 } else { -(rows as i64) })
            }
            _ => None,
        };
        match (rows, self.wrap.as_ref()) {
            (Some(rows), Some(wrap)) => {
                let (line, column, goal) = wrap.step(
                    &self.document,
                    self.editor.cursor_line,
                    self.editor.cursor_column,
                    self.editor.goal_cells,
                    rows,
                );
                self.editor.cursor_line = line;
                self.editor.cursor_column = column;
                self.editor.goal_column = None;
                self.editor.goal_cells = Some(goal);
            }
            _ => {
                cursor::move_cursor(&self.document, &mut self.editor, movement);
                self.editor.goal_cells = None;
            }
        }
        // **畳んだ行は飛ばす**（R-20）。下へなら次の見える行、
        // 上へなら畳んだ見出しの行へ
        if self.folds.is_hidden(self.editor.cursor_line) {
            let line = if self.editor.cursor_line >= from {
                self.folds.visible_at_or_after(self.editor.cursor_line)
            } else {
                self.folds.visible_at_or_before(self.editor.cursor_line)
            };
            let line = line.min(self.document.text().len_lines().saturating_sub(1));
            let column = self.editor.cursor_column;
            self.editor.extend_caret(line, column);
            let byte = self.document.byte_at(line, column);
            let (line, column) = self.document.position_at(byte);
            self.editor.extend_caret(line, column);
        }
        if !select {
            self.editor.anchor = None;
        }
    }

    /// プレビューからの通知（§3.7）。
    fn apply_preview(&mut self, action: PreviewAction) {
        match action {
            // `handle` が先に受ける（開くには仕事を返す必要がある）
            PreviewAction::LinkClicked { .. }
            | PreviewAction::LinkHover(_)
            | PreviewAction::LinkRest { .. }
            | PreviewAction::ToggleDetails { .. } => {}
            // `handle` が先に受ける（WYSIWYG。v2.5.0 R-01 a）
            PreviewAction::Wysiwyg(_) | PreviewAction::Ime(_) => {}
            // 写すのは `Ctrl + C`・編集 → コピーのとき（v2.2.0）
            PreviewAction::Selected(text) => self.preview_selection = text,
            // 発表の画面で次・前へ（v2.4.0 R-07 7c）
            PreviewAction::PresentStep(step) => self.step_presentation(step),
            // `Ctrl` + ホイール（v3.4.0 R-09）
            PreviewAction::Zoom(up) => self.set_zoom(next_zoom(self.settings.zoom, up)),
            PreviewAction::Scrolled(delta) => {
                self.close_peek();
                // ここでだけアンカーを作り直す
                let before = self.preview.anchor.to_doc_y(self.document.heights());
                self.preview.anchor = self.preview.anchor.scrolled(
                    delta,
                    self.document.heights(),
                    self.preview_viewport(),
                );
                let after = self.preview.anchor.to_doc_y(self.document.heights());
                self.follow_scrolled(follow::Pane::Preview, after < before);
                self.sync_from_preview();
            }
            // 末尾への追従（v5.2.0 R-08）。**同期はしない**（編集画面は自分で末尾へ送る）
            PreviewAction::FollowEnd(y) => {
                if self.follow == follow::Follow::On {
                    self.preview.anchor =
                        crate::layout::ScrollAnchor::from_doc_y(y, self.document.heights());
                }
            }
            PreviewAction::EndShown => self.follow_resumed(follow::Pane::Preview),
            PreviewAction::Viewport(height) => self.preview.viewport = height,
            // キャレットを追って送る（v2.4.0 R-03）。**編集画面は合わせて動かさない**
            PreviewAction::Revealed(delta) => {
                self.preview.anchor = self.preview.anchor.scrolled(
                    delta,
                    self.document.heights(),
                    self.preview_viewport(),
                );
            }
            PreviewAction::JumpToSource { .. }
            | PreviewAction::OpenFigure { .. }
            | PreviewAction::CopyCode { .. }
            | PreviewAction::ContextMenu { .. } => {}
            PreviewAction::Measured {
                embed_requests,
                updates,
                laid_out,
                hit_rate,
                slide_pitch,
                figure_drawn,
            } => {
                // 小窓を開いている図・数式が描けた（v2.5.1 R-01）
                self.figure_drawn(figure_drawn);
                // **依頼はここで投げる。** まとめて渡す（1 件ずつではない）。
                // こうしないと「もう要らなくなったもの」が分からず、
                // 打鍵の途中の図まで描いてしまう（§16.12 のデバウンス）
                self.embeds.sync(embed_requests);
                self.preview.embeds_pending = self.embeds.pending();

                // **アンカーは変えない。** 高さだけを直す。
                // ここで作り直すと、上方の高さが確定したときに内容が飛ぶ（§3.7）
                self.preview.measured = updates.len();
                self.preview.laid_out = laid_out;
                self.preview.hit_rate = hit_rate;
                self.document.set_heights(&updates);
                // スライドの 1 枚の高さが分かったら、見えていないスライドの見積もりも合わせる
                if let Some(pitch) = slide_pitch {
                    if (pitch - self.slide_pitch).abs() > 0.5 {
                        self.slide_pitch = pitch;
                        self.estimate_slides();
                    }
                }

                // **ここが「反映が終わった」時点である**（OPEN-201）。
                // 可視範囲のレイアウトが済み、高さが索引へ戻ったところ
                if let Some(bench) = self.bench.as_mut() {
                    if let Some(started) = bench.pending.take() {
                        bench
                            .latencies
                            .push(started.elapsed().as_secs_f64() * 1000.0);
                    }
                }
            }
        }
    }

    /// スクロールの上限に使う、プレビューの見えている高さ。**低いウィンドウでも末尾まで送れるようにする**（v5.2.0。
    /// これまでは 600 px の決め打ちで、それより低いと末尾が見えなかった）
    fn preview_viewport(&self) -> f32 {
        const LIMIT: f32 = 600.0;
        if self.preview.viewport > 0.0 {
            self.preview.viewport.min(LIMIT)
        } else {
            LIMIT
        }
    }

    /// IME の状態遷移（§4.5）。
    fn apply_ime(&mut self, ime: ImeAction) {
        match ime {
            // **未確定文字列はロープに入れない。** 描画のためだけに持つ
            ImeAction::Preedit(content) => {
                self.editor.preedit = if content.is_empty() {
                    None
                } else {
                    Some(content)
                };
            }
            // 確定したら 1 回の編集として適用する
            ImeAction::Commit(text) => {
                self.editor.preedit = None;
                // 「（」「「」も自動で閉じる（v3.4.0 R-06）
                if !self.typed(&text) {
                    self.insert(&text);
                }
            }
            ImeAction::Opened => {}
            ImeAction::Closed => self.editor.preedit = None,
        }
    }

    /// カーソル位置へ文字列を挿入する。
    fn insert(&mut self, text: &str) {
        // **先に断る**（v2.1.3）。この下で未保存の印を立て、キャレットも動かすため
        if text.is_empty() || self.refuse_edit() {
            return;
        }
        // **WYSIWYG で表のセルへ入れるなら、`|` を逃がし改行を空白に**（v2.5.1 R-01）。
        // 打鍵・IME・貼り付けのどれもここを通る
        let text = &self.cell_text(text);
        // **選択が複数（矩形・追加のキャレット）なら全部へ入れる**（§4.13・v3 R-11）
        if self.is_multi() {
            self.multi_insert(text);
            return;
        }
        // **選んでいたら置き換える**（§4.5 の確定時の処理と同じ順）
        let (at, removed) = match self.selected() {
            Some(range) => {
                let removed = self.document.text().byte_slice(range.clone()).to_string();
                (range.start, removed)
            }
            None => (self.caret_byte(), String::new()),
        };
        let before = self.caret_byte();
        self.editor.anchor = None;

        self.apply_and_record(
            history::Edit::new(at, removed, text),
            before,
            at + text.len(),
        );

        let (line, column) = self.document.position_at(at + text.len());
        self.editor.place_caret(line, column);
        self.meta.dirty = true;
        self.rebuild_toc();
        self.follow_cursor();
    }

    /// キャレットの**右**の 1 文字を消す（Delete）。
    ///
    /// **選んでいればそれを消す。** 後退キーと同じ扱いにする
    fn delete_forward(&mut self) {
        if self.is_multi() {
            self.multi_delete();
            return;
        }
        if self.selected().is_some() {
            self.backspace();
            return;
        }

        let at = self.caret_byte();
        let end = self.document.text().len_bytes();
        if at >= end {
            return;
        }
        // **文字境界まで進める。** 日本語は 1 文字が複数バイト。
        // 行末では改行（`\n`）1 つぶんになる
        let next = self
            .document
            .text()
            .byte_slice(at..end)
            .chars()
            .next()
            .map(|ch| at + ch.len_utf8())
            .unwrap_or(end);

        let removed = self.document.text().byte_slice(at..next).to_string();
        self.apply_and_record(history::Edit::new(at, removed, ""), at, at);
        self.move_caret_to_byte(at);
    }

    /// 語ごと消す（`Ctrl + BackSpace` / `Ctrl + Delete`）。
    ///
    /// **選んでいればそれを消す。** 選んだうえで語ごと消すのは、
    /// どこまで消えるのか予想できない
    fn delete_word(&mut self, forward: bool) {
        if self.is_multi() {
            self.multi_delete_word(forward);
            return;
        }
        if self.selected().is_some() {
            if forward {
                self.delete_forward();
            } else {
                self.backspace();
            }
            return;
        }

        let line = self.editor.cursor_line;
        let column = self.editor.cursor_column;
        let content = self.line_text(line);
        let len = content.chars().count();

        let (from, to) = if forward {
            if column >= len {
                // 行末では改行を 1 つ消す（前進削除と同じ）
                return self.delete_forward();
            }
            let end = selection::next_word(&content, column);
            (
                self.document.byte_at(line, column),
                self.document.byte_at(line, end),
            )
        } else {
            if column == 0 {
                // 行頭では改行を 1 つ消す（後退と同じ）
                return self.backspace();
            }
            let start = selection::prev_word(&content, column);
            (
                self.document.byte_at(line, start),
                self.document.byte_at(line, column),
            )
        };

        if from >= to {
            return;
        }
        let before = self.caret_byte();
        let removed = self.document.text().byte_slice(from..to).to_string();
        self.apply_and_record(history::Edit::new(from, removed, ""), before, from);
        self.move_caret_to_byte(from);
    }

    /// カーソルの直前の 1 文字を消す。
    fn backspace(&mut self) {
        // 先に断る（`insert` と同じ理由。v2.1.3）
        if self.refuse_edit() {
            return;
        }
        // **選択が複数（矩形・追加のキャレット）なら全部で消す**（§4.13・v3 R-11）
        if self.is_multi() {
            self.multi_backspace();
            return;
        }
        // **選んでいたらそれを消す。** 1 文字ではなく選択が対象になる
        if let Some(range) = self.selected() {
            let removed = self.document.text().byte_slice(range.clone()).to_string();
            self.editor.anchor = None;
            let at = range.start;
            self.apply_and_record(history::Edit::new(at, removed, ""), range.end, at);
            let (line, column) = self.document.position_at(at);
            self.editor.place_caret(line, column);
            self.follow_cursor();
            return;
        }

        let at = self.caret_byte();
        if at == 0 {
            return;
        }
        // **文字境界へ下ろす。** 日本語は 1 文字が複数バイトのため
        let (prev_line, prev_column) = if self.editor.cursor_column > 0 {
            (self.editor.cursor_line, self.editor.cursor_column - 1)
        } else if self.editor.cursor_line > 0 {
            let line = self.editor.cursor_line - 1;
            (line, usize::MAX)
        } else {
            return;
        };
        let from = self.document.byte_at(prev_line, prev_column);

        // **消す文字を控えてから消す。** 消したあとでは取り出せない
        let removed = self.document.text().byte_slice(from..at).to_string();
        self.apply_and_record(history::Edit::new(from, removed, ""), at, from);

        let (line, column) = self.document.position_at(from);
        self.editor.place_caret(line, column);
        self.meta.dirty = true;
        self.rebuild_toc();
        self.follow_cursor();
    }

    /// 分割されている側の幅（px）。つまみの換算に使う。
    fn split_area_width(&self) -> f32 {
        let toc = if self.settings.toc_visible {
            self.settings.toc_width + crate::render::DIVIDER_WIDTH
        } else {
            0.0
        };
        // AI パネル（v4.0.0）も右に幅を取る
        let ai = if self.ai_panel_shown() {
            self.settings.ai_panel_width + crate::render::DIVIDER_WIDTH
        } else {
            0.0
        };
        (self.window_width - toc - ai - crate::render::DIVIDER_WIDTH).max(MIN_SPLIT_AREA)
    }

    /// 同期が効く場面か（§8 / §16.14）。
    ///
    /// **分割表示のときだけ効く。** 片方しか見えていないなら合わせる相手がいない
    fn syncing(&self) -> bool {
        self.settings.scroll_sync && self.mode == ViewMode::Split
    }

    /// 先頭行を動かし、**同期も済ませる**。
    ///
    /// # `editor.top_line` へ直に書かない
    ///
    /// 書く場所が散ると、**同期を呼ぶのを忘れた経路だけプレビューが
    /// 取り残される。** 実際、矢印キーでキャレットへ戻るときと、
    /// スクロールバーを掴んだときの 2 つが取り残されていた
    /// （利用者の指摘。§10.59）。
    ///
    /// **同期の設定によらず寄せたい経路はここを通さない**
    /// （検索で飛ぶ・目次で飛ぶ）。あちらは設定に関わらず合わせる。
    fn set_top_line(&mut self, line: usize) {
        self.set_top(line, 0);
    }

    /// 先頭を「行の何段目」にする（v2.2.0。折り返しているとき）。**同期も済ませる**
    fn set_top(&mut self, line: usize, segment: usize) {
        self.editor.top_line = line;
        self.editor.top_segment = (line, segment);
        self.sync_from_editor();
    }

    /// 折り返したいか（v2.2.0）。v3 R-12 から**大きな文書でも折り返す**（書き換えた行だけを数え直すため）
    fn wrap_wanted(&self) -> bool {
        self.settings.soft_wrap
    }

    /// 折り返しの表を、いまの文書・幅・タブ幅・畳み込みに合わせる（v2.2.0）。
    ///
    /// **`update` の出口で毎回呼ぶ。** 鍵が同じなら何もしないので軽い。編集・開く・畳む・
    /// 設定を変えるなど入口がいくつもあるので、出口の 1 か所で見る（`ensure_caret_unfolded` と同じ）
    fn sync_wrap(&mut self) {
        let Some(columns) = self.wrap_columns.filter(|_| self.wrap_wanted()) else {
            self.wrap = None;
            self.wrap_key = None;
            return;
        };
        let tab_width = self.tab_width();
        let key = crate::render::wrap::WrapKey::of(&self.document, &self.folds, columns, tab_width);
        let edits = std::mem::take(&mut self.wrap_edits);
        if self.wrap_key.as_ref() == Some(&key) {
            return;
        }
        // **書き換えただけなら、その行だけを数え直す**（v3 R-12）。幅・タブ幅・畳み込みが同じとき
        let same_shape = self.wrap_key.as_ref().is_some_and(|old| {
            old.columns == key.columns && old.tab_width == key.tab_width && old.folds == key.folds
        });
        if let (true, false, Some(wrap)) = (same_shape, edits.is_empty(), self.wrap.as_mut()) {
            let updated = edits.iter().all(|&(from, removed, added)| {
                wrap.update(&self.document, &self.folds, from, removed, added)
            });
            if updated {
                self.wrap_key = Some(key);
                return;
            }
        }
        self.wrap = Some(crate::render::wrap::Wrap::build(
            &self.document,
            &self.folds,
            columns,
            tab_width,
        ));
        self.wrap_key = Some(key);
    }

    /// エディタの位置をプレビューへ移す。
    ///
    /// **戻りの同期は起きない。** 合わせる側の状態を直接書いており、
    /// メッセージを投げ返さないため、§16.14 が警告するループにならない
    fn sync_from_editor(&mut self) {
        // diff の面を動かしてもプレビューは動かさない（v2.3.0 R-02）
        if !self.syncing() || self.diff_own {
            return;
        }
        self.preview.anchor = sync::to_preview(&self.document, self.editor.top_line);
    }

    /// プレビューの位置をエディタへ移す。
    fn sync_from_preview(&mut self) {
        if !self.syncing() {
            return;
        }
        // **`set_top_line` を通さない。** 通すと合わせた先から
        // また合わせ返し、位置が落ち着かない
        self.editor.top_line = sync::to_editor(&self.document, self.preview.anchor);
    }

    /// 走査をワーカーへ投げる（§15.5）。
    ///
    /// **UI の糸では走査しない。** 10MB を舐めるため、打鍵のたびに止まる
    fn run_search(&mut self) -> Task<Message> {
        self.run_search_with(true)
    }

    /// 走査し直す。`jump` なら結果が届いたときに 1 件目へ飛ぶ。
    ///
    /// **編集で走査し直すときは飛ばない**（§10.40）。打った場所から
    /// 一致の場所へキャレットが飛ぶと、続けて打てない
    fn run_search_with(&mut self, jump: bool) -> Task<Message> {
        self.search.generation += 1;
        let generation = self.search.generation;

        if self.search.query.is_empty() {
            self.search.compiled = None;
            self.search.accept(crate::search::Found::default());
            return Task::none();
        }

        // **書き方の誤りはここで止める。** 走査へ投げても当たらない
        let pattern = match self.search.pattern() {
            Ok(pattern) => {
                self.search.error = None;
                self.search.compiled = Some(pattern.clone());
                pattern
            }
            Err(reason) => {
                self.search.error = Some(reason);
                self.search.compiled = None;
                self.search.accept(crate::search::Found::default());
                return Task::none();
            }
        };

        self.search.searching = true;
        // **ロープの複製は安い。** 木を共有するので 10MB を写さない
        let rope = self.document.text().clone();
        let (sender, receiver) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            // 走査が落ちても理由を返す（§10.32）
            let found = crate::worker::catch("検索", move || pattern.find_all(&rope));
            let _ = sender.send(found);
        });

        Task::perform(
            async move {
                receiver
                    .await
                    .unwrap_or_else(|_| Err("検索が中断されました".to_owned()))
            },
            move |found| Message::SearchFound {
                generation,
                found,
                jump,
            },
        )
    }

    /// 検索バーへ焦点を移す。
    ///
    /// **iced の焦点と自前の印を同時に動かす。** 片方だけ動かすと、
    /// 打鍵がどちらへ行くか分からなくなる
    fn focus_search(&mut self) -> Task<Message> {
        self.search_focused = true;
        iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::focus(
            search_input_id(),
        ))
    }

    /// 本文へ焦点を戻す。
    ///
    /// **検索バーは開いたまま。** 探した場所を見ながら直せるようにする
    /// （利用者の要望。§10.40）
    fn focus_editor(&mut self) -> Task<Message> {
        if !self.search_focused {
            return Task::none();
        }
        self.search_focused = false;
        iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus())
    }

    /// いま選んでいる 1 件を置き換える。
    ///
    /// **置き換えたら次を探し直す。** 長さが変わると、控えてある位置が
    /// ずれるためである
    fn replace_one(&mut self) -> Task<Message> {
        // **選択がちょうど一致と重なっているときだけ置き換える**（v3.5.1。VS Code と同じ）。
        // 重なっていなければ、キャレットの後ろの一致へ移るだけ（見ていない所を置き換えない）
        let Some(index) = self.search.match_at(&self.search_selection()) else {
            self.step_search(true);
            return Task::none();
        };
        self.search.current = index;
        let (Some(at), Ok(pattern)) = (self.search.current_match(), self.search.pattern()) else {
            return Task::none();
        };

        let source = self.document.text().to_string();
        let plan = crate::search::replace::one(&source, &pattern, &at, &self.search.replacement);
        self.apply_replacement(plan);
        // **走査し直すのは `update` の出口が 1 か所で行う**（§10.40）。
        // ここでも呼ぶと二重に走り、どちらの結果が残るかで挙動が変わる。
        // 置換は明示の操作なので、走査のあと次の一致へ移る
        self.search.jump_after = true;
        Task::none()
    }

    /// すべて置き換える。
    ///
    /// **1 回の取り消しで元へ戻る**（§4.7）。まとめて 1 件として積む
    fn replace_all(&mut self) -> Task<Message> {
        let Ok(pattern) = self.search.pattern() else {
            return Task::none();
        };

        let source = self.document.text().to_string();
        let plan = crate::search::replace::all(&source, &pattern, &self.search.replacement);
        // 選んだ範囲の中で探しているなら、範囲の中だけ（v3.4.0 R-03）
        let plan = self.search.within_scope(plan);
        let count = plan.count;
        self.apply_replacement(plan);

        self.notice = Some(notice::Notice::plain(if count == 0 {
            "置き換えるものがありません".to_owned()
        } else {
            format!("{count} 件を置き換えました")
        }));
        Task::none()
    }

    /// 置換を当て、履歴へ 1 件として積む。
    fn apply_replacement(&mut self, plan: crate::search::replace::Plan) {
        if plan.edits.is_empty() {
            return;
        }
        let before = self
            .document
            .byte_at(self.editor.cursor_line, self.editor.cursor_column);
        // **最後に置き換えたところへキャレットを置く**（後ろから当てるので先頭）
        let after = plan
            .edits
            .last()
            .map(|edit| edit.at + edit.inserted.len())
            .unwrap_or(before);

        if !self.apply_edits(&plan.edits) {
            return;
        }
        self.history.push(history::Transaction {
            edits: plan.edits,
            cursor_before: before,
            cursor_after: after,
        });
        self.move_caret_to_byte(after);
    }

    /// いま選んでいる一致を画面に出す。
    fn jump_to_match(&mut self) {
        let Some(found) = self.search.current_match() else {
            return;
        };
        let (line, column) = self.document.position_at(found.start);
        // **一致を選ぶ**（v3.5.1。VS Code と同じ。キャレットは一致の末尾）。
        // もと居た場所からの選択は残さない（一致だけが選ばれる）
        self.editor.place_caret(line, column);
        self.editor.anchor = Some(found.start);
        self.put_caret_at(found.end);
        self.search.landed = Some(found.start..found.end);
        self.editor.scroll_carry = 0.0;
        // **少し上に余白を残す。** 画面の一番上だと前後が読めない
        self.editor.top_line = line.saturating_sub(3);

        // 畳んだ `<details>`・アラートの中なら開く（v5.2.0 R-11）
        self.unfold_at(found.start);
        // プレビューも寄せる。**同期の設定によらない**（探して飛ぶのは明示の操作）
        if self.mode != ViewMode::Edit {
            self.preview.anchor = sync::to_preview(&self.document, line);
        }
    }

    /// 目次の項目へ飛ぶ（受入条件 §23.1）。
    ///
    /// **エディタとプレビューの両方を動かす。** 分割表示のとき、
    /// 片側だけが動くと目次で選んだ見出しが反対側に出てこない
    fn jump_to(&mut self, index: usize) {
        let Some(entry) = self.toc.get(index) else {
            return;
        };
        let (line, block_id) = (entry.line, entry.block_id);
        self.unfold_at(self.document.byte_at(line, 0));

        // **選択は解く**（§4.4）。検索で飛ぶときと同じ規則
        self.editor.place_caret(line, 0);
        self.editor.scroll_carry = 0.0;
        self.ensure_caret_unfolded();
        self.scroll_below_sticky(line, 0);

        // 見出しブロックの先頭を画面の一番上にする
        self.preview.anchor = ScrollAnchor {
            block_id,
            offset_in_block: 0.0,
        };
    }

    /// キャレットのバイト位置。
    fn caret_byte(&self) -> usize {
        self.document
            .byte_at(self.editor.cursor_line, self.editor.cursor_column)
    }

    /// いま選んでいる範囲（バイト）。選んでいなければ `None`。
    fn selected(&self) -> Option<std::ops::Range<usize>> {
        let anchor = self.editor.anchor?;
        let selection = selection::Selection {
            anchor,
            cursor: self.caret_byte(),
        };
        (!selection.is_empty()).then(|| selection.range())
    }

    /// 1 行の中身（改行を除く）。
    fn line_text(&self, line: usize) -> String {
        let total = self.document.text().len_lines();
        if total == 0 {
            return String::new();
        }
        self.document
            .text()
            .line(line.min(total - 1))
            .chars()
            .filter(|ch| *ch != '\n' && *ch != '\r')
            .collect()
    }

    /// 選択の端をキャレットへ移す。**掴んだところは動かさない**
    fn put_caret_at(&mut self, byte: usize) {
        let (line, column) = self.document.position_at(byte);
        self.editor.extend_caret(line, column);
    }

    /// 語を選ぶ（§4.6）。
    fn select_word(&mut self, line: usize, column: usize) {
        let content = self.line_text(line);
        let word = selection::word_at(&content, column);
        let start = self.document.byte_at(line, word.start);
        let end = self.document.byte_at(line, word.end);

        self.editor.anchor = Some(start);
        self.put_caret_at(end);
    }

    /// 行を選ぶ（3 回クリック）。
    fn select_line(&mut self, line: usize) {
        let start = self.document.byte_at(line, 0);
        // **次の行の頭まで。** 改行を含めないと、消しても空行が残る
        let end = self.document.byte_at(line + 1, 0);

        self.editor.anchor = Some(start);
        self.put_caret_at(end);
    }

    /// 編集を文書へ当て、履歴へ積む。
    fn apply_and_record(&mut self, edit: history::Edit, before: usize, after: usize) {
        if !self.apply_edits(std::slice::from_ref(&edit)) {
            return;
        }
        self.history
            .push(history::Transaction::single(edit, before, after));
    }

    /// 編集を文書へ当てる（履歴には積まない）。
    ///
    /// **並びのまま当てる。** 取り消しと置換は後ろから並べてあるので、
    /// ここで並べ替えると位置がずれる
    ///
    /// **当てなかったら `false`**（読み取り専用。v2.1.3）。呼ぶ側は履歴へ積まない。
    /// 積むと、取り消したときに当てていない編集を戻して本文が壊れる
    fn apply_edits(&mut self, edits: &[history::Edit]) -> bool {
        // **裏で読んでいる間は書き換えない**（v2.2.2。差し替えで消える）
        if self.preloading {
            return false;
        }
        if self.refuse_edit() {
            return false;
        }
        // **控えてある一致は、当てた瞬間に古くなる**（§10.38）
        self.search.invalidate();
        // 本文を編集したら、末尾への追従を切る（v5.2.0 R-08。外の変更の反映は、呼び側で戻す）
        if !self.diff_own {
            self.follow = follow::Follow::Off;
        }
        // 検索の範囲・自動で閉じた印などをずらす（v3.4.0）
        self.shift_aids(edits);
        // 折り返しの表のために、書き換える行を控える（v3 R-12。当てる前と後の行で）
        let lines_before = self.wrap.is_some().then(|| self.edited_lines(edits));
        // **いくつもの編集は、まとめて当てる**（v3 R-11。マルチカーソルと、その取り消し）。
        // 並びのまま当てたのと同じになるときだけ。1 つずつ当てると、そのたびに後ろの全部のブロックをずらす
        match multi::original_positions(edits) {
            Some(batch) if edits.len() > 1 => {
                let width = self.width();
                self.document.edit_many(&batch, width, &self.metrics);
            }
            _ => {
                for edit in edits {
                    let range = edit.at..edit.at + edit.removed.len();
                    self.document
                        .edit(range, &edit.inserted, self.width(), &self.metrics);
                }
            }
        }
        if let Some((from, removed, span)) = lines_before {
            // 当てた後の行の数（書き換えた範囲の終わりの行まで）
            let end = span.end.max(0) as usize;
            let rope = self.document.text();
            let added = rope.byte_to_line(end.min(rope.len_bytes())) - from + 1;
            self.wrap_edits.push((from, removed, added));
        }
        // **マルチカーソルの道でなければ、追加のキャレットは消す**（位置が古くなる。v3 R-11）
        if !self.multi_applying {
            self.editor.extra.clear();
        }
        self.meta.dirty = true;
        // 分けたもう片方の面のキャレットを行・桁に戻す（v3.4.0 R-15）
        self.settle_aids();
        // **diff の面の文書なら、ここまで**（v2.3.0 R-02）。目次・畳み込み・退避・自動保存・
        // 図は編集中の文書のもので、面の文書には関わらない
        if self.diff_own {
            return true;
        }
        self.rebuild_toc();
        // 見出しが動いたかもしれない（R-20）
        self.rebuild_folds();
        // **編集の入口はここ 1 つ。** 控えるのもここでまとめる（§18.3）
        self.remember_draft();
        // 止まってから自動保存する（R-22）
        if self.settings.autosave {
            self.autosave_touched = Some(std::time::Instant::now());
        }
        // **図と数式は打鍵のたびに描き直さない**（§16.12）。
        // 本文の再レイアウトは待たせない——待たせるのは図だけである
        self.embeds.touch();
        true
    }

    /// 前回の異常終了で残ったものを本文へ戻す（§18.3）。
    ///
    /// **元のファイルは読み直さない。** 退避したものが最新であり、
    /// ディスク上のものは古い
    fn restore_draft(&mut self) -> Task<Message> {
        let Some(draft) = self.draft.take() else {
            return Task::none();
        };

        let mut saved = None;
        let meta = match draft.path.clone() {
            Some(path) => {
                // **形は読み直して拾う。** 退避に文字コードまでは入れていない
                let mut format = crate::io::FileFormat::default();
                if let Ok(file) = crate::io::load_as(&path, None) {
                    format = file.format;
                    saved = Some((ropey::Rope::from_str(&file.text), file.stamp));
                }
                DocumentMeta::opened(path, format)
            }
            None => DocumentMeta::untitled(),
        };

        self.replace_document(draft.text, meta);
        // 保存してある元は、控えではなくファイルの中身（v5.0.0 R-01）
        if let Some((text, stamp)) = saved {
            self.set_saved_text(text);
            self.sync_watch(stamp);
        }
        // **戻した時点では保存していない。** 印を立てておく
        self.meta.dirty = true;
        self.remember_draft();

        self.notice = Some(notice::Notice::plain(
            "前回の異常終了で失われるはずだった内容を復元しました".to_owned(),
        ));
        Task::none()
    }

    /// いまの本文を控える（§18.3）。
    ///
    /// **保存済みなら控えない。** 控えても、次回起動時に聞く材料が増えるだけ
    fn remember_draft(&mut self) {
        if self.meta.dirty {
            crate::io::recover::remember(self.document.text(), self.meta.path.as_deref());
            // **すぐには書かない。** 打鍵のたびに 10MB を書くとひどく遅い
            if self.settings.autosave_draft {
                self.draft_touched = Some(std::time::Instant::now());
            }
        } else {
            self.draft_touched = None;
            crate::io::recover::forget();
        }
    }

    /// 溜まった編集を退避へ書き出す（§18.3）。
    ///
    /// **編集が止まってから書く。** 打鍵のたびに書くと、10MB の文書で
    /// 数十 ms の書き込みが打鍵ごとに入る。
    ///
    /// **パニックの受け口とは別に要る。** タスクマネージャーからの終了・
    /// 電源落ち・ブルースクリーンでは、プロセスの中のコードが 1 行も
    /// 動かない（利用者の指摘。2026-10-05）
    fn flush_draft(&mut self) {
        const QUIET: std::time::Duration = std::time::Duration::from_secs(3);

        let Some(touched) = self.draft_touched else {
            return;
        };
        if touched.elapsed() < QUIET {
            return;
        }
        self.draft_touched = None;
        // **書けなくても動き続ける。** 退避は保険であり、本体の仕事ではない
        crate::io::recover::flush();
    }

    /// すべて選ぶ（`Ctrl + A`）。
    fn select_all(&mut self) {
        self.editor.rect = None;
        let end = self.document.text().len_bytes();
        // **動かしてから掴む。** 逆にすると `move_caret_to_byte` が解いてしまう
        self.move_caret_to_byte(end);
        self.editor.anchor = Some(0);
    }

    /// 選んでいる範囲を行の境目まで広げる。
    ///
    /// **行に効く変換のために要る。** 行の途中から掛けると、
    /// 行頭の空白を見る変換（字下げ・空白→タブ）が当たらない
    fn line_span(&self, range: std::ops::Range<usize>) -> std::ops::Range<usize> {
        let (first, _) = self.document.position_at(range.start);
        // **終端が行頭のときは 1 つ手前を見る。** 行選択は改行まで含むため、
        // そのまま数えると次の行まで巻き込む
        let probe = range.end.max(range.start + 1).saturating_sub(1);
        let (last, _) = self.document.position_at(probe);
        let start = self.document.byte_at(first, 0);
        let end = self.document.byte_at(last, usize::MAX);
        start..end.max(start)
    }

    /// 選んだ範囲を作り替える（§4.9）。
    ///
    /// **1 つの編集として積む。** 一括変換は 1 回の取り消しで戻る
    fn transform(&mut self, which: crate::edit::transform::Transform) {
        let Some(range) = self.selected() else {
            return;
        };
        // 行ごとの変換（行頭の空白・並べ替え・重複）は、行の頭から掛ける
        let range = if which.is_line_wise() {
            self.line_span(range)
        } else {
            range
        };
        let source = self.document.text().byte_slice(range.clone()).to_string();
        // **読めない入力（壊れた Base64 など）は文書を変えずに理由を知らせる**（選んだままにする）
        // 行の並べ替えで大文字小文字を区別しないか（v3.5.0 R-15）
        let ignore_case = self.settings.aid.sort_ignore_case;
        match which.try_apply_with(&source, self.tab_width(), ignore_case) {
            Ok(replaced) => self.replace_range(range, source, replaced),
            Err(reason) => {
                self.notice = Some(notice::Notice::plain(format!(
                    "「{}」: {reason}",
                    which.label()
                )));
            }
        }
    }

    /// 字下げを増やす・減らす。
    fn reindent(&mut self, deeper: bool) {
        let Some(range) = self.selected() else {
            return;
        };
        let range = self.line_span(range);
        let source = self.document.text().byte_slice(range.clone()).to_string();
        let replaced = if deeper {
            crate::edit::transform::indent(&source, &self.indent_text())
        } else {
            crate::edit::transform::outdent(&source, self.indent_width())
        };
        self.replace_range(range, source, replaced);
    }

    /// 行をつなぐ。
    ///
    /// **選んでいなければ、いまの行と次の行をつなぐ**（TeraPad と同じ）
    fn join_lines(&mut self) {
        let range = match self.selected() {
            Some(range) => self.line_span(range),
            None => {
                let line = self.editor.cursor_line;
                if line + 1 >= self.document.text().len_lines() {
                    return;
                }
                self.document.byte_at(line, 0)..self.document.byte_at(line + 1, usize::MAX)
            }
        };
        let source = self.document.text().byte_slice(range.clone()).to_string();
        let replaced = crate::edit::transform::join_lines(&source);
        self.replace_range(range, source, replaced);
    }

    /// いまの行（改行を含む範囲）。
    fn current_line(&self) -> std::ops::Range<usize> {
        let line = self.editor.cursor_line;
        let start = self.document.byte_at(line, 0);
        let end = self.document.byte_at(line + 1, 0);
        start..end.max(start)
    }

    /// 行を複製する。
    fn duplicate_line(&mut self) {
        let range = self.current_line();
        let mut copy = self.document.text().byte_slice(range.clone()).to_string();
        // **最終行には改行が無い。** そのまま足すと 1 行にくっつく
        if !copy.ends_with('\n') {
            copy.push('\n');
        }
        let at = range.end;
        let before = self.caret_byte();
        self.editor.anchor = None;
        self.apply_and_record(
            history::Edit::new(at, "", &copy),
            before,
            before + copy.len(),
        );
        self.move_caret_to_byte(before + copy.len());
    }

    /// 行を消す。
    fn delete_line(&mut self) {
        let range = self.current_line();
        if range.is_empty() {
            return;
        }
        let removed = self.document.text().byte_slice(range.clone()).to_string();
        let before = self.caret_byte();
        self.editor.anchor = None;
        self.apply_and_record(
            history::Edit::new(range.start, removed, ""),
            before,
            range.start,
        );
        self.move_caret_to_byte(range.start);
    }

    /// 対応する括弧へ飛ぶ（§4.8）。
    fn match_bracket(&mut self) {
        let text = self.document.text().to_string();
        let Some(partner) = crate::edit::matching_bracket(&text, self.caret_byte()) else {
            self.notice = Some(notice::Notice::plain(
                "対応する括弧が見つかりません".to_owned(),
            ));
            return;
        };
        self.editor.anchor = None;
        self.move_caret_to_byte(partner);
    }

    /// 行番号を指定して飛ぶ。
    fn goto_line(&mut self) -> Task<Message> {
        let Some(input) = self.goto.take() else {
            return Task::none();
        };
        let Ok(number) = input.parse::<usize>() else {
            return self.focus_editor_now();
        };
        self.jump_to_line(number);
        self.focus_editor_now()
    }

    /// `number` 行目（1 始まり）を**先頭の行として**開く（起動引数 `-g`。v2.1.3）。
    ///
    /// キャレットを置くだけだと、描画側が「下端にちょうど見える位置」まで送るので、
    /// 指定した行が画面の最後の行になる。読み始める行として渡されるので、先頭に出す
    fn open_at_line(&mut self, number: usize) {
        self.jump_to_line(number);
        self.ensure_caret_unfolded();
        self.set_top_line(self.editor.cursor_line);
        self.scroll_below_sticky(self.editor.cursor_line, 0);
    }

    /// `number` 行目（1 始まり）の頭へキャレットを置く。**範囲の外は端に寄せる**
    fn jump_to_line(&mut self, number: usize) {
        let total = self.document.text().len_lines();
        // **1 から数える。** 画面の行番号と合わせる（§7.4）
        let line = number.clamp(1, total.max(1)) - 1;
        self.editor.anchor = None;
        let byte = self.document.byte_at(line, 0);
        self.move_caret_to_byte(byte);
    }

    /// 入力欄から本文へ焦点を戻す。
    fn focus_editor_now(&mut self) -> Task<Message> {
        iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus())
    }

    /// 範囲を置き換え、1 つの編集として積む。
    fn replace_range(&mut self, range: std::ops::Range<usize>, removed: String, inserted: String) {
        if removed == inserted {
            return;
        }
        let before = self.caret_byte();
        let at = range.start;
        let end = at + inserted.len();
        self.apply_and_record(history::Edit::new(at, removed, &inserted), before, end);
        // **変換したところを選んだままにする。** 続けて別の変換を掛けられる。
        // **動かしてから掴む**（`move_caret_to_byte` は選択を解く）
        self.move_caret_to_byte(end);
        self.editor.anchor = Some(at);
    }

    /// タブ幅（§4.10）。
    fn tab_width(&self) -> usize {
        self.settings.tab_width.max(1)
    }

    /// 選んでいるところをクリップボードへ写す。
    ///
    /// **選んでいなければ何もしない。** 行をまるごと写す作りにはしない
    /// （TeraPad と違い、意図しない貼り付けのほうが直しにくい）
    fn copy(&mut self) -> Task<Message> {
        // **最後にプレビューで選んだなら、その文字を写す**（v2.2.0）。表示されている文字
        // （記法を除いたもの）が写る
        if let Some(text) = self.preview_selection.clone() {
            return self.clip_write(text);
        }
        // WYSIWYG で伏せた値は、伏せ字のまま写す（v5.1.0 R-06）
        if let Some(text) = self.masked_copy() {
            self.line_clip = None;
            return self.clip_write(text);
        }
        // **選択が複数（矩形・追加のキャレット）なら全部を写す**（§4.13・v3 R-11）
        if self.is_multi() {
            let text = self.multi_text();
            return if text.is_empty() {
                Task::none()
            } else {
                self.clip_write(text)
            };
        }
        let Some(range) = self.selected() else {
            // **選んでいなければ行ごと**（v3 R-17。設定で切れる）
            return match self.line_copy_text() {
                Some(text) => self.clip_write(text),
                None => Task::none(),
            };
        };
        // 選んで写したものは行の頭に貼らない
        self.line_clip = None;
        let text = self.document.text().byte_slice(range).to_string();
        self.clip_write(text)
    }

    /// 選んでいるところを切り取る。
    fn cut(&mut self) -> Task<Message> {
        if self.refuse_masked_cut() {
            return Task::none();
        }
        if self.is_multi() {
            let task = self.copy();
            self.multi_delete_selected();
            return task;
        }
        // **写す先が無いなら消さない。** 消してから写せないことに気づくと戻せない
        if self.selected().is_none() {
            // 選んでいなければ行ごと（v3 R-17）
            return self.cut_line();
        }
        let task = self.copy();
        // 消すのは後退キーと同じ道を通る（選択があればそれを消す）
        self.backspace();
        task
    }

    /// 取り消す（§4.7）。
    fn undo(&mut self) {
        // **履歴を動かす前に断る。** 動かしてから断ると、履歴の位置と本文がずれる
        if self.refuse_edit() {
            return;
        }
        let Some((edits, cursor)) = self.history.undo() else {
            return;
        };
        self.apply_edits(&edits);
        self.move_caret_to_byte(cursor);
    }

    /// やり直す。
    fn redo(&mut self) {
        if self.refuse_edit() {
            return;
        }
        let Some((edits, cursor)) = self.history.redo() else {
            return;
        };
        self.apply_edits(&edits);
        self.move_caret_to_byte(cursor);
    }

    /// バイト位置へキャレットを移す。
    fn move_caret_to_byte(&mut self, byte: usize) {
        let byte = byte.min(self.document.text().len_bytes());
        let (line, column) = self.document.position_at(byte);
        // **選択は解く**（§4.4）。選びたいときは、動かしたあとで掴み直す
        self.editor.place_caret(line, column);
        self.follow_cursor();
    }

    /// レイアウト幅。P1 ではウィンドウ幅を追えないため固定値を使う。
    fn width(&self) -> f32 {
        1100.0
    }

    /// ファイル操作を始める（§14.1 / §18.2）。
    ///
    /// **未保存の確認はここに 1 か所だけ置く。** 操作ごとに書くと忘れる。
    fn start_file_command(&mut self, command: FileCommand) -> Task<Message> {
        match command {
            FileCommand::ExportPdf => return self.open_export_dialog(Format::Pdf),
            FileCommand::ExportHtml => return self.open_export_dialog(Format::Html),
            // スライド（v2.4.0 R-07 7e）
            FileCommand::ExportPptx => return self.open_export_dialog(Format::Pptx),
            FileCommand::ExportSlides => {
                let format = match self.settings.marp_export_format {
                    crate::io::settings::SlideExport::Pdf => Format::Pdf,
                    crate::io::settings::SlideExport::Html => Format::Html,
                    crate::io::settings::SlideExport::Pptx => Format::Pptx,
                };
                return self.open_export_dialog(format);
            }
            FileCommand::Save => return self.save_now(needs_save_as(&self.meta), SaveAs::Keep),
            FileCommand::SaveAs => return self.save_now(true, SaveAs::Keep),
            FileCommand::SaveWithBom => {
                return self.save_now(needs_save_as(&self.meta), SaveAs::AddBom)
            }
            // 確認を出した場合は、答えが来るまで進めない
            FileCommand::New => {
                if !self.begin(Pending::New) {
                    return Task::none();
                }
            }
            FileCommand::Open => {
                if !self.begin(Pending::Open) {
                    return Task::none();
                }
            }
        }
        self.run_pending()
    }

    /// 内容を失いうる操作を始める。未保存なら確認を挟む。
    ///
    /// **確認はアプリ内に描く**（§12 / SCR-004）。
    /// OS のメッセージダイアログを使うと、親ウィンドウを渡さない限り
    /// アプリの背面に出ることがあり、**本体が固まったように見える**
    /// （実際に踏んだ）。ファイル選択だけは OS のものを使う。
    fn begin(&mut self, action: Pending) -> bool {
        // 競合の答えを待っている間に別の操作（閉じるなど）を始めたら、保存はやめたものとする（v5.0.0 R-01）
        self.save_conflict = None;
        match decide(&self.meta, action) {
            Next::Proceed(action) => {
                self.pending = Some(action);
                true
            }
            Next::Confirm(action) => {
                self.pending = Some(action);
                self.confirming = true;
                false
            }
        }
    }

    fn apply_answer(&mut self, answer: Answer) {
        if answer == Answer::Cancel {
            self.pending = None;
        }
        self.queued_answer = Some(answer);
    }

    fn answer_confirm(&mut self, answer: Answer) -> Task<Message> {
        self.confirming = false;
        self.apply_answer(answer);
        self.run_pending()
    }

    /// 確認の答えに従って、保留していた操作を進める。
    fn run_pending(&mut self) -> Task<Message> {
        match self.queued_answer.take() {
            Some(Answer::Cancel) => return Task::none(),
            // **保存してから続ける。** 保存に失敗したら続けない
            Some(Answer::Save) => {
                if needs_save_as(&self.meta) {
                    // **保存先を聞いてから続ける。** 聞いている間は保留を持ったまま待つ
                    self.resume_after_save = true;
                    return self.save_now(true, SaveAs::Keep);
                }
                let task = self.save_now(false, SaveAs::Keep);
                return self.resume_saved(task);
            }
            Some(Answer::Discard) | None => {}
        }

        self.finish_pending()
    }

    /// 保留していた操作を実行する（保存の判断が済んだあと）。
    fn finish_pending(&mut self) -> Task<Message> {
        let Some(action) = self.pending.take() else {
            return Task::none();
        };
        match action {
            Pending::New => {
                self.replace_document(NEW_DOCUMENT.to_owned(), DocumentMeta::untitled());
                Task::none()
            }
            Pending::Open => self.ask(picker::Picker::open()).map(Message::PickedOpen),
            Pending::OpenPath(path) => self.load_path(path),
            Pending::OpenUrl(url) => self.fetch_url(url),
            Pending::Reopen(path, encoding) => self.load_path_as(path, Some(encoding)),
            Pending::Exit => {
                // **正常に終わるので控えは要らない**（§18.3）。
                // 残すと、次に開いたときに身に覚えのない復元を聞かれる
                crate::io::recover::forget();
                // **窓の様子を聞いてから終わる**（R-05 の「前回終了時」）。
                // 動かしていなければ位置の知らせは来ていないので、ここで聞く。
                // 聞けなくても終わる
                let size = self.window_size.unwrap_or(iced::Size::new(1200.0, 800.0));
                iced::window::latest().then(move |id| match id {
                    Some(id) => iced::window::is_maximized(id).then(move |maximized| {
                        iced::window::position(id).then(move |position| {
                            iced::window::size(id).map(move |size| Message::ExitGeometry {
                                maximized,
                                position,
                                size,
                            })
                        })
                    }),
                    None => Task::done(Message::ExitGeometry {
                        maximized: false,
                        position: None,
                        size,
                    }),
                })
            }
        }
    }

    /// 読み込みを走らせる。**UI スレッドで読まない**（遅い共有ドライブを考慮。§4.3）。
    fn load_path(&mut self, path: std::path::PathBuf) -> Task<Message> {
        self.load_path_as(path, None)
    }

    /// 読み込みを走らせる。文字コードを指定すると、判定の代わりに使う（§19.4）。
    fn load_path_as(
        &mut self,
        path: std::path::PathBuf,
        encoding: Option<crate::io::Encoding>,
    ) -> Task<Message> {
        // 読めたら覚える（v5.0.0 R-03。外で変わって読み直すときにも、指定を使う）
        self.forced_next = encoding;
        // **大きすぎれば先頭だけ**（v3 R-12）
        Task::perform(
            async move {
                crate::io::load_limited(&path, encoding)
                    .map(Box::new)
                    .map_err(|e| e.to_string())
            },
            Message::Loaded,
        )
    }

    fn finish_load(&mut self, result: Result<Box<crate::io::LoadedFile>, String>) {
        let forced = self.forced_next.take();
        match result {
            Ok(file) => {
                if file.oversized {
                    self.notice = Some(notice::Notice::plain(format!(
                        "{} は 10MB を超えています。動作が重くなることがあります",
                        file.path.display()
                    )));
                } else if file.lossy {
                    // **黙って  に置き換えない**（§19.4）。
                    // そのまま保存すると壊れた文書が残る
                    self.notice = Some(notice::Notice::plain(format!(
                        "{} として読み込めない部分がありました。文字コードを指定して開き直してください",
                        file.format.encoding.label()
                    )));
                } else {
                    self.notice = None;
                }
                // **開けたものだけ覚える**（§19.7）。失敗したパスを並べない
                self.settings.remember(&file.path);
                // タスクバー・Dock の「最近使ったもの」にも（v3 R-18）
                self.note_recent(&file.path);
                self.touch_settings();
                let meta = DocumentMeta {
                    truncated: file.truncated,
                    ..DocumentMeta::opened(file.path.clone(), file.format.clone())
                };
                // **外の変更を読み直したときは、居た場所に留まる**（R-21）
                let keep = std::mem::take(&mut self.reloading).then_some((
                    self.editor.top_line,
                    self.editor.cursor_line,
                    self.editor.cursor_column,
                ));
                self.replace_document(file.text.clone(), meta);
                self.forced_encoding = forced;
                self.sync_watch(file.stamp);
                if let Some((top, line, column)) = keep {
                    let last = self.document.text().len_lines().saturating_sub(1);
                    self.editor.top_line = top.min(last);
                    let byte = self.document.byte_at(line.min(last), column);
                    let (line, column) = self.document.position_at(byte);
                    self.editor.place_caret(line, column);
                    self.notice = Some(notice::Notice::plain(
                        "他のアプリで変更されたため、再読み込みしました".to_owned(),
                    ));
                }
            }
            Err(reason) => {
                self.reloading = false;
                self.notice = Some(notice::Notice::plain(reason));
            }
        }
    }

    /// Markdown の記法を書き込む補助を効かせるか（v2.2.0）。
    ///
    /// **テキストとして読む文書では効かせない。** リストの続きや表の整形、
    /// URL をリンクにする・画像を `![]()` で入れる、はソースファイルを壊す
    pub(super) fn markdown_assist(&self) -> bool {
        !self.document.is_plain()
    }

    /// Markdown 以外のファイルの言語（v2.8.0 R-01）。設定で切っていれば `None`
    fn wanted_code_language(&self) -> Option<String> {
        if !self.settings.code_colors || !self.document.is_plain() {
            return None;
        }
        let only = crate::parse::highlight::parse_extensions(&self.settings.code_color_extensions);
        crate::parse::highlight::language_of_path(self.meta.path.as_deref()?, &only)
    }

    /// 色を付けるブロックの上限（バイト。v2.8.0 R-01）
    fn wanted_code_limit(&self) -> usize {
        self.settings.code_color_limit_kb as usize * 1024
    }

    /// 組み方・編集画面へ渡す色付け（v2.8.0 R-01）
    pub(super) fn plain_colors(&self) -> Option<crate::layout::PlainColors<'_>> {
        self.code_language
            .as_deref()
            .map(|language| crate::layout::PlainColors {
                language,
                limit: self.code_limit,
            })
    }

    /// 検索の一致の色・いまの一致の色（v2.8.0 R-02。設定が空・読めなければ `None` ＝テーマに合わせる）
    pub(super) fn match_colors(&self) -> (Option<iced::Color>, Option<iced::Color>) {
        let color = |text: &str| crate::io::palette::parse_hex(text.trim());
        (
            color(&self.settings.search_match_color),
            color(&self.settings.search_current_color),
        )
    }

    /// プレビューのタブの幅を設定に合わせる（v2.8.1 R-02）。**変わったら文書を組み直す**（組み方の覚えを捨てるため）
    pub(super) fn refresh_tab_width(&mut self) {
        let width = self.settings.tab_width;
        // 試験では変えない（ほかの試験と同じ置き場を使うため）
        if cfg!(test) || crate::layout::tab_width() == width.clamp(1, 16) {
            return;
        }
        crate::layout::set_tab_width(width);
        self.rebuild_document_kind(self.document.is_plain());
    }

    /// HTML の表を表として描くかを合わせる（v2.8.0 R-05）。**変わったら文書を組み直す**（組み方の覚えを捨てるため）
    /// 決まった HTML（v2.9.0 R-03）・GitHub のアラート（v3 R-08）も同じ所で合わせる
    pub(super) fn refresh_html_tables(&mut self) {
        // 試験では変えない（ほかの試験と同じ置き場を使うため）
        if cfg!(test)
            || (crate::parse::html_table::enabled() == self.settings.html_tables
                && crate::parse::html_inline::enabled() == self.settings.html_elements
                && crate::parse::alert::enabled() == self.settings.github_alerts)
        {
            return;
        }
        crate::parse::html_table::set_enabled(self.settings.html_tables);
        crate::parse::html_inline::set_enabled(self.settings.html_elements);
        crate::parse::alert::set_enabled(self.settings.github_alerts);
        self.rebuild_document_kind(self.document.is_plain());
    }

    /// 着色の言語と上限を決め直す（v2.8.0 R-01）。**変わったら文書を組み直す**（プレビューの組み方の覚えを捨てるため）
    pub(super) fn refresh_code_language(&mut self) {
        let wanted = self.wanted_code_language();
        let limit = self.wanted_code_limit();
        if wanted == self.code_language && (wanted.is_none() || limit == self.code_limit) {
            self.code_limit = limit;
            return;
        }
        self.code_language = wanted;
        self.code_limit = limit;
        self.rebuild_document_kind(self.document.is_plain());
    }

    /// 保存先の拡張子に合わせて読み方を変える（v2.2.0）。**変わらなければ何もしない**
    ///
    /// 本文は同じなので、カーソルとスクロールはそのまま使える
    fn refresh_kind(&mut self) {
        let plain = reads_as_plain(self.meta.path.as_deref());
        if plain == self.document.is_plain() {
            // 拡張子だけ変わった（`.py` → `.rs`）なら、色の言語だけを決め直す（v2.8.0 R-01）
            self.refresh_code_language();
            return;
        }
        self.rebuild_document_kind(plain);
        self.code_language = self.wanted_code_language();
        self.code_limit = self.wanted_code_limit();
    }

    /// 同じ本文で文書を組み直す（読み方・着色の言語が変わったとき）
    fn rebuild_document_kind(&mut self, plain: bool) {
        self.document = Document::plain_text(self.document.text().to_string(), plain);
        self.preview = PreviewState::default();
        self.rebuild_toc();
        self.folded.clear();
        self.rebuild_folds();
    }

    /// 文書を差し替える。**状態を残さない。**
    ///
    /// カーソル・スクロール・キャッシュを持ち越すと、前の文書の位置に
    /// 飛んだり古い図が出たりする。
    fn replace_document(&mut self, text: String, meta: DocumentMeta) {
        self.link_hover = None;
        let document = Document::plain_text(text, reads_as_plain(meta.path.as_deref()));
        self.install_document(document, meta);
    }

    /// 出来上がった文書を据え付ける。**状態を残さない**（`replace_document` と同じ後始末）
    fn install_document(&mut self, document: Document, meta: DocumentMeta) {
        // ファイルごとの位置（v3 R-10）。**差し替える前に、いまの文書の位置を覚える**
        self.remember_position();
        // 起動時の裏の読み込みより後に開いたものが勝つ（v2.2.2）
        self.preloading = false;
        // 前の文書で控えた書き換えの行は捨てる（折り返しの表は作り直す。v3 R-12）
        self.wrap_edits.clear();
        // 図のファイルの絵は描き直す（v3 R-13）
        self.file_figure = None;
        self.follow = follow::Follow::Off;
        self.document = document;
        self.editor = EditorState {
            caret_visible: true,
            ..EditorState::default()
        };
        self.preview = PreviewState::default();
        self.meta = meta;
        self.code_language = self.wanted_code_language();
        self.code_limit = self.wanted_code_limit();
        // **別の文書の取り消しは当たらない**（§4.7）
        self.history.clear();
        self.rebuild_toc();
        // 畳んだ状態と一覧は持ち越さない（R-19 / R-20）
        self.folded.clear();
        self.rebuild_folds();
        self.results = None;
        self.sync_watch(None);
        self.save_conflict = None;
        self.forced_encoding = None;
        self.reloaded_at = None;
        self.external_marks = None;
        self.autosave_touched = None;
        self.refresh_saved_bytes();
        // URL から開いたので読み取り専用にしていたら、ほかの文書では戻す（v2.4.0 R-09）
        if self.meta.url.is_none() && self.read_only_by_url {
            self.read_only = false;
            self.read_only_by_url = false;
        }
        self.sync_remote_images();
        // 先頭だけを開いたなら読み取り専用に、全部を開いたら外す（v3 R-12）
        self.settle_truncation();
        // ブックマーク・移動の履歴は捨て、保存してある元を控える（v3.4.0 R-12〜R-14）
        self.reset_aids();
        // 覚えた位置へ戻す（v3 R-10）。起動の `-g` の行は、このあとで当てるので勝つ
        self.restore_position();
    }

    /// 保存する。`ask` なら保存先を聞く。
    ///
    /// **聞く場合は待たない。** ダイアログは親を渡すために `Task` 越しに出すので、
    /// 結果は `Message::PickedSave` で戻ってくる
    fn save_now(&mut self, ask: bool, how: SaveAs) -> Task<Message> {
        // **裏で読んでいる間は保存しない**（v2.2.2。空の本文で元のファイルを上書きしない）
        if self.preloading {
            return Task::none();
        }
        // **先頭だけを開いていれば、名前を付けても保存しない**（v3 R-12。元のファイルへ書くと後ろが消える）
        if self.meta.truncated.is_some() {
            self.notice = Some(notice::Notice::plain(large::LOCKED_NOTICE.to_owned()));
            return Task::none();
        }
        // **元のファイルは書き換えない**（読み取り専用。v2.1.3）。
        // 名前を付けて保存（新しいファイルへ書く）は許す
        if !ask && self.read_only {
            self.notice = Some(notice::Notice::plain(READ_ONLY_NOTICE.to_owned()));
            return Task::none();
        }
        if ask {
            return self
                .ask(save_picker(&self.meta))
                .map(move |path| Message::PickedSave(path, how));
        }
        let Some(path) = self.meta.path.clone() else {
            return Task::none();
        };
        // **外で変わっていたら書かずに、選択肢を出す**（v5.0.0 R-01）
        if self.stop_for_conflict(&path, how) {
            return Task::none();
        }
        // 保存するときに当てる設定なら当てる（v2.5.0 R-03。自動保存では当てない）
        self.tidy_on(crate::render::TidyTrigger::Save);
        // 利用者が保存した。**権限が無ければ OS の確認を経て書く**（v3 R-14）
        self.write_to(path, how, true)
    }

    /// 文字コードを指定して開き直す（§19.4）。
    ///
    /// **未保存の確認を通す。** 開き直すと編集中の内容は消える
    fn reopen_as(&mut self, encoding: crate::io::Encoding) -> Task<Message> {
        let Some(path) = self.meta.path.clone() else {
            return Task::none();
        };
        if !self.begin(Pending::Reopen(path, encoding)) {
            return Task::none();
        }
        self.run_pending()
    }

    /// 指定の場所へ書く（自動保存・整形して閉じる・MCP など。**権限が無くても OS の確認は出さない**）
    fn save_to(&mut self, path: std::path::PathBuf, how: SaveAs) -> Task<Message> {
        self.write_to(path, how, false)
    }

    /// 指定の場所へ書く。`elevate` なら、権限が無いときに OS の確認を経て書き直す（v3 R-14）
    fn write_to(&mut self, path: std::path::PathBuf, how: SaveAs, elevate: bool) -> Task<Message> {
        // 権限を上げて書いている間は、次の保存を始めない（同じ先へ 2 つが書く）
        if self.elevating.is_some() {
            self.notice = Some(notice::Notice::plain(
                "管理者の権限での保存を待っています".to_owned(),
            ));
            return Task::none();
        }
        // **書く前に、目次と見出しの番号を作り直す**（v2.3.0 R-10。印がある・番号を振った文書だけ）
        self.refresh_toc_before_save();
        let text = self.document.text().to_string();
        let mut format = self.meta.format.clone();
        match how {
            SaveAs::Keep => {}
            // **すでに付いていれば増やさない**（BOM は 1 つだけ）
            SaveAs::AddBom => format.has_bom = true,
            SaveAs::With(encoding, has_bom) => {
                format.encoding = encoding;
                // 付けられない文字コードでは「あり」にしない
                format.has_bom = has_bom && encoding.supports_bom();
            }
            SaveAs::Newline(ending) => format.line_ending = ending,
            // 文字コード・BOM・改行をまとめて（R-04）
            SaveAs::Full(encoding, has_bom, ending) => {
                format.encoding = encoding;
                format.has_bom = has_bom && encoding.supports_bom();
                format.line_ending = ending;
            }
        }

        // 自分で書くので、ロックを外す（v3.5.0 R-18。書けたら出口で掛け直す）
        self.release_lock_for_write();
        // 書く前のバックアップ（v3.5.0 R-10。設定のときだけ）
        self.backup_before_write(&path);
        // **成功を先に反映しない。** 書けたことを確かめてから未保存を下ろす
        match crate::io::save(&path, &text, &format) {
            Ok(()) => {
                // 書いた本文を版として残す（v3.5.0 R-10 ローカル履歴）
                self.record_history(&path, &text);
                self.saved(path, format, None)
            }
            // **権限が無ければ、OS の確認を経て書き直す**（v3 R-14）。読み取り専用の属性なら上げても書けない
            Err(crate::io::LoadError::Denied(_)) if elevate && !readonly_attribute(&path) => {
                return self.save_elevated(path, &text, format);
            }
            Err(error) => self.notice = Some(notice::Notice::plain(format!("{error}"))),
        }
        Task::none()
    }

    /// 書けたあと。`written` は書いた本文とその版（権限を上げて書いたとき。**その後に打った分は未保存のまま**）
    fn saved(
        &mut self,
        path: std::path::PathBuf,
        format: crate::io::FileFormat,
        written: Option<(ropey::Rope, u64)>,
    ) {
        self.meta.path = Some(path.clone());
        self.meta.dirty = written
            .as_ref()
            .is_some_and(|(_, version)| *version != self.document.version());
        // 拡張子が変われば読み方も変える（v2.2.0。`.txt` → `.md` など）
        self.refresh_kind();
        // 書いた本文が「保存してある元」になる（変更行の印と、次の保存の競合チェックに使う）
        match written {
            Some((text, _)) if self.meta.dirty => self.set_saved_text(text),
            _ => self.saved_aids(),
        }
        // 書けてから覚える。取り消しや失敗で表示だけが変わらないように
        self.forced_encoding = self.forced_encoding.map(|_| format.encoding);
        self.meta.format = format;
        self.settings.remember(&path);
        // タスクバー・Dock の「最近使ったもの」にも（v3 R-18）
        self.note_recent(&path);
        self.touch_settings();
        // **保存できたので控えは要らない**（§18.3）
        crate::io::recover::forget();
        self.notice = None;
        // **自分で書いたものを外の変更と取り違えない**（R-21）
        self.sync_watch(None);
        self.autosave_touched = None;
    }

    fn finish_save(&mut self, result: Result<std::path::PathBuf, String>) {
        match result {
            Ok(path) => {
                self.meta.path = Some(path);
                self.meta.dirty = false;
                self.refresh_kind();
                // いまの本文が「保存してある元」になる（v3.4.0 R-14）
                self.saved_aids();
            }
            Err(reason) => self.notice = Some(notice::Notice::plain(reason)),
        }
    }

    /// PDF に出力する（§17）。
    ///
    /// **未保存の確認は挟まない。** 出力は文書を変えないため、
    /// 保存していなくても、いま見えているものをそのまま出せばよい
    /// ダイアログを出す。**親を渡すために窓の取っ手を借りる**。
    ///
    /// 取っ手は iced の `Task` 越しにしか取れないので、選んだ結果は
    /// メッセージで戻ってくる（同期では受け取れない）
    fn ask(&mut self, picker: picker::Picker) -> Task<Option<std::path::PathBuf>> {
        self.picking = true;
        // 前の選択で選んだ文字コードを持ち越さない（R-04）
        self.browser_choice = None;

        // **OS のダイアログが出せないなら自前のものを出す**（§14.1）。
        // Linux は portal（D-Bus）越しにしか出せず、WSL の既定には
        // セッションバスが無い。呼んでも `None` が返るだけで、
        // 利用者からは「押しても何も起きない」ように見える
        //
        // **試験のときも自前のものを出す。** OS のダイアログは試験の口から操作できない
        if !browser::os_dialog_available() || self.automation {
            return self.ask_in_app(browser_from(&picker, &self.meta));
        }

        // `and_then` は窓が無ければ何も流さない。**親無しでは出さない**
        // （親が無いとダイアログが背面へ回る。§10.29）
        iced::window::latest()
            .and_then(move |id| {
                let picker = picker.clone();
                // 取っ手を借りるのは主の糸。**出すのは別の糸**（§10.31）
                iced::window::run(id, move |handle| picker.show(handle))
            })
            .then(Task::future)
    }

    /// 自前の選択を出し、**答えが決まるまで待つ仕事**を返す。
    ///
    /// **呼ぶ側は OS のダイアログと区別しなくてよい。** 返す仕事の形が
    /// 同じなので、`.map(Message::Picked...)` がそのまま使える
    fn ask_in_app(&mut self, browser: browser::Browser) -> Task<Option<std::path::PathBuf>> {
        let (sender, receiver) = iced::futures::channel::oneshot::channel();
        // **前のものが残っていたら取り消しとして閉じる。**
        // 閉じないと、待っている仕事が永久に終わらない
        if let Some(previous) = self.browser_reply.take() {
            let _ = previous.send(None);
        }
        self.browser_reply = Some(sender);
        self.browser = Some(browser);
        Task::future(async move { receiver.await.ok().flatten() })
    }

    /// 自前の選択を閉じ、答えを返す。
    ///
    /// **必ず返す。** 返さないと、呼び出し側の仕事が終わらず
    /// `picking` が立ったままになる（ファイル操作が押せなくなる）
    fn answer_browser(&mut self, path: Option<std::path::PathBuf>) {
        // **選んだ文字コードを答えと一緒に渡す**（R-04）。
        // Markdown を開く・保存するときだけ（出力の保存先では関係しない）
        self.browser_choice = match (&self.browser, &path) {
            (Some(browser), Some(_)) if browser.is_markdown() => Some(BrowserChoice {
                open: (!browser.save).then_some(browser.open_encoding).flatten(),
                save: browser.save.then_some(browser.save_format),
            }),
            _ => None,
        };
        self.browser = None;
        self.picking = false;
        if let Some(sender) = self.browser_reply.take() {
            let _ = sender.send(path);
        }
    }

    /// 出力範囲のダイアログを開く（SCR-005）。
    ///
    /// **いきなり出力しない。** 10MB の文書は約 9,400 ページになるため、
    /// どこを出すのかを選ばせる（§17.11）
    fn open_export_dialog(&mut self, format: Format) -> Task<Message> {
        if self.export.is_some() {
            return Task::none();
        }
        // **PPTX はスライドにしか無い**（v2.4.0 R-07 7e）
        if format == Format::Pptx && self.deck.is_none() {
            self.notice = Some(notice::Notice::plain(
                "PPTX に出力できるのは、Marp の文書をスライドに分けて表示しているときです"
                    .to_owned(),
            ));
            return Task::none();
        }
        self.ask(export_picker(&self.meta, format))
            .map(move |path| Message::PickedExport(path, format))
    }

    /// 出力範囲のダイアログを出す
    fn show_export_dialog(&mut self, path: std::path::PathBuf, format: Format) {
        // スライドとして書き出すなら、枚数がそのままページ数（v2.4.0 R-07 7d）
        let estimate = match &self.deck {
            Some(deck) => deck.slides.len(),
            None => crate::export::range::estimate_pages(self.document.text().len_lines()),
        };
        let mut dialog = export_dialog::ExportDialog::new(path, estimate, format);
        // 初めは表示に合わせる（v5.1.0 R-06）
        dialog.mask = self.mask().is_some();
        self.export_dialog = Some(dialog);
    }

    /// 印刷のダイアログを出す（v5.2.0 R-13）。範囲の選び方は PDF の出力と同じ
    fn open_print_dialog(&mut self) {
        if self.export.is_none() && !self.picking && self.export_dialog.is_none() {
            self.show_export_dialog(std::path::PathBuf::new(), Format::Print);
        }
    }

    /// 保存先が決まったあとの処理。
    ///
    /// **保留していた操作があれば、書けたときだけ続ける**（§18.2）。
    fn finish_pick_save(&mut self, path: Option<std::path::PathBuf>, how: SaveAs) -> Task<Message> {
        let resume = std::mem::take(&mut self.resume_after_save);

        let Some(path) = path else {
            // 取り消した。保留していた操作もやめる（保存せずには進めない）
            if resume {
                self.pending = None;
            }
            return Task::none();
        };

        // 保存するときに当てる設定なら当てる（v2.5.0 R-03。名前を付けて保存も）
        self.tidy_on(crate::render::TidyTrigger::Save);
        let task = self.write_to(path, how, true);
        if !resume {
            return task;
        }
        self.resume_saved(task)
    }

    fn export_pdf(&mut self) -> Task<Message> {
        // **二重に走らせない。** 同じ先へ 2 つが書き込む
        if self.export.is_some() {
            return Task::none();
        }
        let Some(dialog) = self.export_dialog.take() else {
            return Task::none();
        };
        let path = dialog.destination.clone();
        // 目次の項目をブロック添字へ直す（見出し単位の指定に使う）
        let headings: Vec<usize> = self.toc.iter().map(|entry| entry.block_id).collect();
        let chosen = dialog.range(&headings);
        let format = dialog.format;

        let job = ExportJob::new(format);
        let watcher = job.watch();
        let sending = job.sending.clone();
        self.export = Some(job);

        // **その時点の文書を写して渡す**（§17.10）。写さずに借りると、
        // 出力中は編集できなくなる。ロープは木を共有するので複写は軽い
        let document = self.document.clone();
        // 機密値のマスク（v5.1.0 R-06）
        let masker = dialog
            .mask
            .then(|| crate::mask::Masker::new(&self.settings.aid.mask_secret_names.0))
            .filter(|masker| !masker.is_empty());
        let title = self.meta.display_title();
        let base_dir = self.meta.base_dir().map(std::path::Path::to_path_buf);
        let destination = path.clone();
        let selection = chosen;
        // **Marp の文書はスライドとして書き出す**（v2.4.0 R-07 7d。スライドに分けて見せているときだけ）
        let deck = self.deck.clone();
        // 印刷の画面の親（v5.2.0 R-13。Windows だけ）
        #[cfg(windows)]
        let owner = self.mica.hwnd.unwrap_or_default();
        // 操作口（GUI の試験）では OS の印刷の画面を出さず、ほかの OS と同じく PDF を開く
        #[cfg(windows)]
        let temporary = self.automation;
        // PPTX に字体を埋め込むか（v2.8.0 R-04）
        let embed_fonts = self.settings.pptx_embed_fonts;

        let (sender, receiver) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            // **落ちても理由を返す**（§10.32）。返さないと「中断されました」
            // としか出ず、何が起きたのか画面から分からない
            let outcome = crate::worker::catch("出力", move || {
                // **先にプリンターを選んでもらう**（v5.2.0 R-13）。後にすると、準備の間に始めた作業へ割り込む
                #[cfg(windows)]
                let printer = if format == Format::Print && !temporary {
                    match crate::print::choose(owner, deck.is_some())? {
                        Some(printer) => Some(printer),
                        // 利用者が取り消した。知らせることは無い
                        None => return Err(String::new()),
                    }
                } else {
                    None
                };
                // **元の値を持たない文書に差し替えてから出力する**（v5.1.0 R-06）
                let (document, deck, selection) = match &masker {
                    Some(masker) => {
                        let masked = reading::masked_document(&document, masker);
                        let selection = match selection {
                            crate::export::range::ExportRange::Heading(block) => {
                                crate::export::range::ExportRange::Heading(reading::same_block(
                                    &document, &masked, block,
                                ))
                            }
                            other => other,
                        };
                        let deck = deck.and_then(|_| {
                            crate::marp::deck_of(masked.blocks(), |block| {
                                masked.text().byte_slice(block.bytes.clone()).to_string()
                            })
                        });
                        (masked, deck, selection)
                    }
                    None => (document, deck, selection),
                };
                // **画面と同じ測り方をする**（§17.3）。書体も大きさも同じ規則で選ぶ
                let measurer = crate::render::PdfMeasurer::new(crate::export::pdf::BODY_SIZE);
                let result = match (format, deck) {
                    (Format::Pdf | Format::Print, Some(deck)) => crate::export::slides::pdf(
                        &|size| Box::new(crate::render::PdfMeasurer::new(size)),
                        &document,
                        &deck,
                        &title,
                        base_dir.as_deref(),
                        &watcher,
                        selection,
                    )
                    .map(|bytes| (bytes, 0)),
                    (Format::Pptx, Some(deck)) => crate::export::slides::pptx(
                        &|size| Box::new(crate::render::PdfMeasurer::new(size)),
                        &document,
                        &deck,
                        &title,
                        base_dir.as_deref(),
                        &watcher,
                        selection,
                        embed_fonts,
                    )
                    .map(|bytes| (bytes, 0)),
                    (Format::Pptx, None) => Err(crate::export::pdf::ExportError::Write(
                        "PPTX にできるのはスライドだけです".to_owned(),
                    )),
                    (Format::Html, Some(deck)) => crate::export::slides::html(
                        &document,
                        &deck,
                        &title,
                        base_dir.as_deref(),
                        &watcher,
                    )
                    .map(|html| (html.text.into_bytes(), html.skipped_images)),
                    (Format::Pdf | Format::Print, None) => crate::export::export_pdf(
                        &document,
                        &measurer,
                        &title,
                        base_dir.as_deref(),
                        &watcher,
                        selection,
                    )
                    .map(|bytes| (bytes, 0)),
                    // **HTML は範囲を取らない。** ページという単位が無く、
                    // 1 ファイルで完結させるのが目的だからである（§17A.2）
                    (Format::Html, None) => {
                        crate::export::export_html(&document, &title, base_dir.as_deref(), &watcher)
                            .map(|html| (html.text.into_bytes(), html.skipped_images))
                    }
                }
                .map_err(|error| format!("{error}"))
                // **書き出すのは最後だけ。** 途中で書くと、取り消したときに
                // 書きかけのファイルが残る（§17.10）
                .and_then(|(bytes, skipped)| {
                    if format == Format::Print {
                        sending.store(true, std::sync::atomic::Ordering::Relaxed);
                        #[cfg(windows)]
                        if let Some(printer) = printer {
                            return crate::print::print(&printer, &title, &bytes, &watcher)
                                .map(|()| (std::path::PathBuf::new(), skipped));
                        }
                        return crate::print::write_temporary(&title, &bytes)
                            .map(|path| (path, skipped));
                    }
                    std::fs::write(&destination, bytes)
                        .map(|()| (destination.clone(), skipped))
                        .map_err(|error| {
                            format!("{} に出力できません: {error}", destination.display())
                        })
                });
                result
            });
            let _ = sender.send(outcome.unwrap_or_else(Err));
        });

        Task::perform(
            async move {
                receiver
                    .await
                    .unwrap_or_else(|_| Err("出力が中断されました".to_owned()))
            },
            Message::Exported,
        )
    }

    fn finish_export(&mut self, result: Result<(std::path::PathBuf, usize), String>) {
        let printing = self
            .export
            .take()
            .is_some_and(|job| job.format == Format::Print);
        if printing {
            self.finish_print(result.map(|(path, _)| path));
            return;
        }
        self.notice = Some(match result {
            // **その場から開けるようにする。** 出力して終わりではなく、
            // たいていは中身を確かめたい
            Ok((path, skipped)) => {
                // 埋め込めなかった画像は件数で知らせる（§17A.5）
                let text = if skipped > 0 {
                    format!("出力しました（埋め込めない画像が {skipped} 件）")
                } else {
                    "出力しました".to_owned()
                };
                notice::Notice::file(text, path)
            }
            Err(reason) => notice::Notice::plain(reason),
        });
    }

    /// 印刷が終わった（v5.2.0 R-13）。Windows 以外は、作った PDF を既定のアプリで開いて印刷してもらう
    fn finish_print(&mut self, result: Result<std::path::PathBuf, String>) {
        let text = match result {
            Ok(path) if path.as_os_str().is_empty() => "プリンターに送りました".to_owned(),
            Ok(path) => match self.launch_external(&path.display().to_string()) {
                Ok(()) => "印刷用の PDF を開きました。開いたアプリから印刷してください".to_owned(),
                Err(error) => format!("印刷用の PDF を開けません: {error}"),
            },
            // 印刷の画面で取り消した
            Err(reason) if reason.is_empty() => return,
            Err(reason) => reason,
        };
        self.notice = Some(notice::Notice::plain(text));
    }

    /// 知らせに出ているファイルを OS の既定のアプリで開く。
    fn open_notice_link(&mut self) {
        let Some(path) = self.notice.as_ref().and_then(|notice| notice.link.clone()) else {
            return;
        };
        // **開けなかったことも知らせる。** 黙って何も起きないのが一番困る
        if let Err(error) = self.launch_external(&path.display().to_string()) {
            self.notice = Some(notice::Notice::plain(format!(
                "{} を開けません: {error}",
                path.display()
            )));
        }
    }

    /// 設定が変わった。**すぐには書かない**（§13.5）。
    ///
    /// ズームやパネル幅は連続して変わるため、変更のたびに書くと
    /// ディスクを叩き続けることになる。
    fn touch_settings(&mut self) {
        self.settings_touched = Some(std::time::Instant::now());
    }

    /// 設定が変わった。**次の刻みで書く**（設定画面の変更。v2.1.0）。
    ///
    /// 設定画面で変えたものは、他の窓へすぐに届けたい。
    /// デバウンスは、倍率や幅のように**続けて変わるもの**のためにある
    fn touch_settings_now(&mut self) {
        self.settings_touched = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        self.flush_settings();
    }

    /// 他の窓が設定ファイルを書いていたら、取り込む（v2.1.0）。
    ///
    /// **この窓でまだ書いていない変更は残す**（`merge_changes`）。
    /// 窓ごとの項目（表示モード・目次・倍率など）は取り込まない
    fn poll_settings(&mut self) {
        if cfg!(test) || self.settings_touched.is_some() {
            return;
        }
        let stamp = settings_stamp();
        if stamp == self.settings_stamp {
            return;
        }
        // **他の窓が書き終えるまで待ってから読む**（v2.3.0）。書きかけを読むと欠けた設定になる。
        // 印は掴んでから取り直す（待つ間に書かれた分も、この 1 回で取り込む）
        let _lock = Settings::lock();
        self.settings_stamp = settings_stamp();
        let disk = Settings::load();
        let mut merged = Settings::merge_changes(&disk, &self.settings_baseline, &self.settings);
        merged.keep_window_local(&self.settings);
        self.settings_baseline = merged.clone();
        self.adopt_settings(merged);
    }

    /// 新しい設定を使い始める。**効き目のあるものを作り直す**
    fn adopt_settings(&mut self, settings: Settings) {
        let previous = std::mem::replace(&mut self.settings, settings);
        // 手元の HTTP（v2.4.0 R-06 6d）。受ける・口が変わったら受け持ちへ伝える
        if !cfg!(test)
            && (previous.mcp_enabled != self.settings.mcp_enabled
                || previous.mcp_http != self.settings.mcp_http
                || previous.mcp_http_port != self.settings.mcp_http_port)
        {
            crate::mcp::http::want(&self.settings);
        }
        if previous.keys != self.settings.keys {
            self.keymap = keymap::Keymap::new(&self.settings.keys);
        }
        if previous.preview_font_size != self.settings.preview_font_size {
            self.refresh_metrics();
        }
        if previous.watch_external != self.settings.watch_external {
            self.reset_watch();
        }
        if previous.toc_visible != self.settings.toc_visible {
            self.rebuild_toc();
        }
        // HTML の表（v2.8.0 R-05）。ほかの窓で変えたときも効かせる
        if (previous.html_tables != self.settings.html_tables
            || previous.html_elements != self.settings.html_elements
            || previous.github_alerts != self.settings.github_alerts)
            && !cfg!(test)
        {
            self.refresh_html_tables();
        }
        // タブの幅（v2.8.1 R-02）
        if previous.tab_width != self.settings.tab_width {
            self.refresh_tab_width();
        }
        // 言語ごとの色（v2.8.0 R-01）。ほかの窓で変えたときも効かせる
        if previous.code_colors != self.settings.code_colors
            || previous.code_color_limit_kb != self.settings.code_color_limit_kb
            || previous.code_color_extensions != self.settings.code_color_extensions
        {
            self.refresh_code_language();
        }
        // 比べ方（v2.3.0 R-02）。**ここでは比べ直さない**（仕事を返せないので `update` の出口で）
        if previous.diff_layout != self.settings.diff_layout
            || previous.diff_whitespace != self.settings.diff_whitespace
            || previous.diff_ignore_case != self.settings.diff_ignore_case
            || previous.diff_ignore_eol != self.settings.diff_ignore_eol
        {
            self.diff_resync = true;
        }
        // **打ちかけの欄は、値が外から変わったときだけ作り直す。**
        // いつも作り直すと、欄を空にして打ち直すことができない
        let outside = previous.window_custom != self.settings.window_custom
            || previous.mcp_http_port != self.settings.mcp_http_port
            || previous.autosave_seconds != self.settings.autosave_seconds
            || previous.sun_latitude != self.settings.sun_latitude
            || previous.sun_longitude != self.settings.sun_longitude
            || previous.sun_rise_offset != self.settings.sun_rise_offset
            || previous.sun_set_offset != self.settings.sun_set_offset
            || previous.code_color_limit_kb != self.settings.code_color_limit_kb
            || previous.large_file_mb != self.settings.large_file_mb;
        if let Some(screen) = self.settings_screen.as_mut().filter(|_| outside) {
            screen.refresh(&self.settings);
        }
    }

    /// 溜まった設定の変更を書く。**変更から 1 秒**（§13.5）。
    fn flush_settings(&mut self) {
        let Some(touched) = self.settings_touched else {
            return;
        };
        if touched.elapsed() < std::time::Duration::from_secs(1) {
            return;
        }
        self.settings_touched = None;
        // 試験では利用者の設定ファイルを触らない
        if cfg!(test) {
            self.settings_baseline = self.settings.clone();
            return;
        }
        // **この窓で変えた項目だけを、ディスク上のものへ重ねて書く**（v2.1.0）。
        // 他の窓の変更を古い値で上書きしない。窓ごとの項目はこの窓の値を保つ。
        // **読んでから印を取るまで、他の窓に書かせない**（v2.3.0）。間に書かれると、
        // その変更を知らずに上書きし、印も取り違えて取り込まない
        let _lock = Settings::lock();
        let disk = Settings::load();
        let mut merged = Settings::merge_changes(&disk, &self.settings_baseline, &self.settings);
        // **書けなくても動き続ける。** 設定は保存できなくても致命ではない
        if let Err(reason) = merged.save() {
            self.notice = Some(notice::Notice::plain(format!(
                "設定を保存できません: {reason}"
            )));
        }
        self.settings_stamp = settings_stamp();
        merged.keep_window_local(&self.settings);
        self.settings_baseline = merged.clone();
        self.adopt_settings(merged);
    }

    /// いま使う外観（§10.4）。
    /// 編集画面の記法の色（v2.3.0 R-05 C-1）。**切っていれば `None`**（1 色で描く）。
    /// 自分の配色を使っていれば、その色で上書きする
    pub(super) fn syntax_colors(&self) -> Option<crate::render::syntax::SyntaxColors> {
        if !self.settings.editor_syntax {
            return None;
        }
        let mut colors = crate::render::syntax::SyntaxColors::for_text(self.theme().palette().text);
        if let Some(palette) = self.active_palette() {
            for (key, slot) in [
                ("editor.heading", &mut colors.heading),
                ("editor.emphasis", &mut colors.emphasis),
                ("editor.code", &mut colors.code),
                ("editor.link", &mut colors.link),
                ("editor.quote", &mut colors.quote),
                ("editor.marker", &mut colors.marker),
            ] {
                if let Some(color) = palette.color(key) {
                    *slot = color;
                }
            }
        }
        Some(colors)
    }

    /// プレビューの色の上書き（v2.3.0 R-05）。自分の配色を使っていなければ何も上書きしない
    fn preview_colors(&self) -> crate::render::PreviewColors {
        let Some(palette) = self.active_palette() else {
            return crate::render::PreviewColors::default();
        };
        crate::render::PreviewColors {
            heading: palette.color("preview.heading"),
            link: palette.color("preview.link"),
            emphasis: palette.color("preview.emphasis"),
            code_background: palette.color("preview.code_background"),
            keyword: palette.color("preview.keyword"),
            string: palette.color("preview.string"),
            comment: palette.color("preview.comment"),
            number: palette.color("preview.number"),
            kind: palette.color("preview.type"),
            function: palette.color("preview.function"),
            table_rule: palette.color("preview.table_rule"),
            quote_rule: palette.color("preview.quote_rule"),
        }
    }

    /// キャレットのある行の文字（ルーラーの印に使う。v2.3.0 R-07）
    fn cursor_line_text(&self) -> String {
        let rope = self.document.text();
        if self.editor.cursor_line >= rope.len_lines() {
            return String::new();
        }
        rope.line(self.editor.cursor_line).to_string()
    }

    /// いま使っている配色の指定。**日の出・日の入りに合わせるなら、いまの時刻で明るい・暗いを選ぶ**
    pub(super) fn effective_theme(&self) -> ThemePreference {
        self.effective_theme_at(chrono::Utc::now())
    }

    /// `now` の時刻での配色の指定（試験で時刻を決めるため）
    pub(super) fn effective_theme_at(&self, now: chrono::DateTime<chrono::Utc>) -> ThemePreference {
        if self.settings.theme != ThemePreference::Sun {
            return self.settings.theme.clone();
        }
        let today = now.with_timezone(&chrono::Local).date_naive();
        let day = crate::io::sun::is_day(
            now,
            today,
            self.settings.sun_latitude,
            self.settings.sun_longitude,
            self.settings.sun_rise_offset,
            self.settings.sun_set_offset,
        );
        if day {
            self.settings.sun_day_theme.clone()
        } else {
            self.settings.sun_night_theme.clone()
        }
    }

    /// いま使っている自分の配色（プリセットを使っていれば `None`）
    pub(super) fn active_palette(&self) -> Option<&crate::io::palette::CustomPalette> {
        let ThemePreference::Custom(name) = self.effective_theme() else {
            return None;
        };
        self.palette_named(&name)
    }

    pub fn theme(&self) -> iced::Theme {
        let theme = self.theme_of(&self.effective_theme());
        // **強調色は OS から**（v3 R-07。OS に寄せた見た目のとき）。配色の主色にすると、型を付けていない部品にも効く
        match look::current().accent {
            Some(accent) => {
                let mut palette = theme.palette();
                palette.primary = accent;
                iced::Theme::custom(theme.to_string(), palette)
            }
            None => theme,
        }
    }

    /// 配色の指定を iced の配色にする。**自分の配色は、元のプリセットに色を上書きして作る**
    pub(super) fn theme_of(&self, preference: &ThemePreference) -> iced::Theme {
        if let ThemePreference::Custom(name) = preference {
            let Some(palette) = self.palette_named(name) else {
                // 消した配色を指していたら OS に合わせる
                return self.theme_of(&ThemePreference::System);
            };
            let base = ThemePreference::parse(&palette.base);
            // 自分の配色は元にしない（巡回を作らない）
            let base = match base {
                ThemePreference::Custom(_) => ThemePreference::System,
                other => other,
            };
            let mut colors = self.theme_of(&base).palette();
            for (key, slot) in [
                ("ui.background", &mut colors.background),
                ("ui.text", &mut colors.text),
                ("ui.primary", &mut colors.primary),
            ] {
                if let Some(color) = palette.color(key) {
                    *slot = color;
                }
            }
            return iced::Theme::custom(palette.name.clone(), colors);
        }
        let system = || {
            if self.system_dark {
                iced::Theme::Dark
            } else {
                iced::Theme::Light
            }
        };
        match preference {
            ThemePreference::Light => iced::Theme::Light,
            ThemePreference::Dark => iced::Theme::Dark,
            ThemePreference::System => system(),
            // **知らない名前なら OS に合わせる**（iced が配色を減らしたとき）
            ThemePreference::Named(name) => iced::Theme::ALL
                .iter()
                .find(|theme| theme.to_string() == *name)
                .cloned()
                .unwrap_or_else(system),
            ThemePreference::Custom(_) => system(),
            // 明るい時間・暗い時間の配色に「日の出・日の入り」は入らない（入っていても OS に合わせる）
            ThemePreference::Sun => system(),
        }
    }

    /// カーソルが画面外へ出たらスクロールする。
    fn follow_cursor(&mut self) {
        // **上へ外れた場合だけ、ここで寄せる。** 画面の高さが要らないため
        // 正確に決められる。下へ外れた場合は行数が要るので、描画側が
        // `Action::ScrollTo` で知らせてくる（§10.48）
        if self.editor.cursor_line < self.editor.top_line {
            self.set_top_line(self.editor.cursor_line);
        }
    }

    /// スクロール計測を 1 フレーム進める。
    fn bench_tick(&mut self) -> Task<Message> {
        let total = self.document.text().len_lines();
        let max_top = total.saturating_sub(44);

        let Some(bench) = self.bench.as_mut() else {
            return Task::none();
        };
        bench.ticks += 1;

        let elapsed = bench.started.elapsed().as_secs_f64();
        if elapsed >= BENCH_SECS {
            let frames = bench.frames.get();
            let (median, worst, count) = latency_summary(&mut bench.latencies);
            println!(
                "BENCHRESULT {{\"lines\":{total},\"ticks\":{},\"frames\":{frames},                 \"elapsed_s\":{elapsed:.2},\"fps\":{:.1},\"tick_ms\":{},\"gutter\":{},                 \"edits\":{count},\"latency_median_ms\":{median:.2},\"latency_worst_ms\":{worst:.2}}}",
                bench.ticks,
                frames as f64 / elapsed,
                bench_tick_ms(),
                bench_show_gutter()
            );
            return iced::exit();
        }

        if bench.edit_mode {
            // **前の打鍵の反映を待ってから次を打つ。** 待たずに打つと
            // レイテンシではなく処理の滞留を測ることになる
            if let Some(started) = bench.pending {
                // **返ってこない回がある。** 可視範囲に変化が無いと
                // 測り直しの知らせが来ない。待ち続けると 1 打鍵で止まり、
                // 計測そのものが無効になる（2026-10-05 に 6 本中 1 本で起きた）
                if started.elapsed() < std::time::Duration::from_millis(500) {
                    return Task::none();
                }
                // 諦めて次へ。**この回は測らない**（遅かったのではなく届かなかった）
                bench.pending = None;
            }
            bench.pending = Some(std::time::Instant::now());
            self.bench_edit();
            return Task::none();
        }

        self.editor.top_line += BENCH_LINES_PER_FRAME;
        if self.editor.top_line > max_top {
            self.editor.top_line = 0;
        }

        // プレビューも同時に送る。**レイアウトの負荷を含めて測る**ため
        let heights = self.document.heights();
        let step = 7.0 * 24.0;
        self.preview.anchor = self.preview.anchor.scrolled(step, heights, 600.0);

        Task::none()
    }

    /// 計測用の 1 打鍵。**文書の中ほど**へ 1 文字入れる（§12.8 の通常ケース）。
    fn bench_edit(&mut self) {
        if self.editor.cursor_line == 0 {
            let middle = self.document.text().len_lines() / 2;
            self.editor.cursor_line = middle;
            self.editor.cursor_column = 0;
            self.editor.top_line = middle.saturating_sub(20);
            // プレビューも同じあたりを見る。**編集箇所が可視範囲に入っていないと
            // 再レイアウトが起きず、測りたいものを測れない**
            let at = self.document.byte_at(middle, 0);
            if let Some(block_id) = self.document.block_at_byte(at) {
                self.preview.anchor = ScrollAnchor {
                    block_id,
                    offset_in_block: 0.0,
                };
            }
            // 下の行へキャレットを足す（v3 R-11）
            for _ in 1..bench_carets() {
                self.add_caret(true);
            }
        }
        self.insert("あ");
    }

    /// キャレットの点滅と、計測中の駆動。
    pub fn subscription(&self) -> iced::Subscription<Message> {
        if self.bench.is_some() {
            // vsync（約 60Hz）に合わせる。PoC と同じ駆動間隔
            // **実フレーム駆動で測る。**
            // タイマー駆動だと、刻みと vsync の食い違いがフレーム数に混ざる。
            // `BENCH_TICK_MS` を指定したときだけタイマー駆動にする（切り分け用）。
            return if std::env::var("BENCH_TICK_MS").is_ok() {
                iced::time::every(std::time::Duration::from_millis(bench_tick_ms()))
                    .map(|_| Message::BenchTick)
            } else {
                iced::window::frames().map(|_| Message::BenchTick)
            };
        }
        // **閉じる要求を自分で受ける。** 既定では確認する間もなく終了する（§18.2）
        iced::Subscription::batch([
            iced::time::every(std::time::Duration::from_millis(500)).map(|_| Message::BlinkCaret),
            iced::window::close_requests().map(|_| Message::CloseRequested),
            // **修飾キー付きの打鍵は、割り当ての表で引く**（R-10）。
            // `Alt` + 文字（メニューの割り当て文字。§7.2）も、表に無ければ
            // こちらから割り当て文字として流す。
            //
            // **捕まった出来事も見る。** 焦点のある入力欄は打鍵を捕まえるため、
            // 捕まっていないものだけを見ると `Ctrl + S` が検索欄で効かない。
            // 捕まったかどうかは `free` で運び、本文を書き換える操作は止める
            iced::event::listen_with(|event, status, _window| {
                let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    ref key,
                    modifiers,
                    ..
                }) = event
                else {
                    return None;
                };
                let chord = keymap::Chord::from_event(key, modifiers)?;
                chord.is_shortcut_candidate().then_some(Message::KeyChord {
                    chord,
                    free: status == iced::event::Status::Ignored,
                })
            }),
            // 検索欄・置換欄の ↑ / ↓ で履歴をたどる（v3.4.0 R-04）
            if self.search.open && self.search_focused {
                iced::event::listen_with(|event, _status, _window| {
                    use iced::keyboard::key::Named;
                    let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                        ref key,
                        modifiers,
                        ..
                    }) = event
                    else {
                        return None;
                    };
                    if modifiers.command() || modifiers.alt() || modifiers.shift() {
                        return None;
                    }
                    let older = match key.as_ref() {
                        iced::keyboard::Key::Named(Named::ArrowUp) => true,
                        iced::keyboard::Key::Named(Named::ArrowDown) => false,
                        _ => return None,
                    };
                    Some(Message::Aid(aids::Aid::HistoryKey { older }))
                })
            } else {
                iced::Subscription::none()
            },
            // **開いている間は、文字だけで中身を選べる**（§7.2）
            if self.open_menu.is_some() {
                iced::event::listen_with(|event, _status, _window| {
                    let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                        ref key,
                        modifiers,
                        ..
                    }) = event
                    else {
                        return None;
                    };
                    if modifiers.command() || modifiers.alt() {
                        return None;
                    }
                    // 矢印と Enter で動く・押す（v3 R-05）
                    {
                        use iced::keyboard::key::Named;
                        let moved = match key.as_ref() {
                            iced::keyboard::Key::Named(Named::ArrowUp) => Some(MenuKey::Up),
                            iced::keyboard::Key::Named(Named::ArrowDown) => Some(MenuKey::Down),
                            iced::keyboard::Key::Named(Named::ArrowLeft) => Some(MenuKey::Left),
                            iced::keyboard::Key::Named(Named::ArrowRight) => Some(MenuKey::Right),
                            iced::keyboard::Key::Named(Named::Enter) => Some(MenuKey::Enter),
                            _ => None,
                        };
                        if let Some(moved) = moved {
                            return Some(Message::MenuKey(moved));
                        }
                    }
                    let iced::keyboard::Key::Character(typed) = key.as_ref() else {
                        return None;
                    };
                    typed
                        .chars()
                        .next()
                        .map(|key| Message::AccessKey { key, alt: false })
                })
            } else {
                iced::Subscription::none()
            },
            // **修飾キーの状態を覚える**（§10.40）。`on_submit` が運ばないため
            iced::event::listen_with(|event, _status, _window| {
                let iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(modifiers)) =
                    event
                else {
                    return None;
                };
                Some(Message::ModifiersChanged(modifiers))
            }),
            // **窓へ落とされたファイルを開く**（§19.7）。
            // 拡張子は見ない——開いてみて読めれば開く（§19.3 と同じ扱い）
            iced::event::listen_with(|event, _status, _window| {
                let iced::Event::Window(iced::window::Event::FileDropped(path)) = event else {
                    return None;
                };
                Some(Message::FileDropped(path))
            }),
            // つまみは px でしか動かないため、比率へ直すのに窓幅が要る。
            // 大きさは「前回終了時」にも使う（R-05）
            iced::window::resize_events().map(|(_, size)| Message::WindowSized(size)),
            iced::event::listen_with(|event, _status, _window| {
                let iced::Event::Window(iced::window::Event::Moved(position)) = event else {
                    return None;
                };
                Some(Message::WindowMoved(position))
            }),
            // **自前のファイル選択を打鍵で操る**（§14.1）。
            // 入力欄が焦点を持っていても、↑↓ は受け取らないので横取りできる
            if self.browser.is_some() {
                iced::event::listen_with(|event, status, _window| {
                    use iced::keyboard::key::Named;
                    let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                        ref key, ..
                    }) = event
                    else {
                        return None;
                    };
                    // **入力欄が受け取ったものは横取りしない。**
                    // `Enter` と `Backspace` は欄の中でも使う（§10.40 と同じ形）
                    let free = status == iced::event::Status::Ignored;
                    match key.as_ref() {
                        iced::keyboard::Key::Named(Named::Enter) if free => {
                            Some(Message::BrowserSubmit)
                        }
                        iced::keyboard::Key::Named(Named::Backspace) if free => {
                            Some(Message::BrowserUp)
                        }
                        iced::keyboard::Key::Named(Named::ArrowDown) => {
                            Some(Message::BrowserMove(1))
                        }
                        iced::keyboard::Key::Named(Named::ArrowUp) => {
                            Some(Message::BrowserMove(-1))
                        }
                        iced::keyboard::Key::Named(Named::PageDown) => {
                            Some(Message::BrowserMove(10))
                        }
                        iced::keyboard::Key::Named(Named::PageUp) => {
                            Some(Message::BrowserMove(-10))
                        }
                        iced::keyboard::Key::Named(Named::Escape) => Some(Message::BrowserCancel),
                        _ => None,
                    }
                })
            } else {
                iced::Subscription::none()
            },
            // **開いたものは `Esc` で閉じる。** メニューと About は
            // 枠の外を押しても閉じないため、逃げ道を用意する
            if self.goto.is_some() {
                iced::event::listen_with(|event, _status, _window| {
                    use iced::keyboard::key::Named;
                    let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                        ref key, ..
                    }) = event
                    else {
                        return None;
                    };
                    (key.as_ref() == iced::keyboard::Key::Named(Named::Escape))
                        .then_some(Message::CloseGoto)
                })
            } else {
                iced::Subscription::none()
            },
            // イースターエッグ（v2.5.0 R-04）: 動いている間は画面の刻み、About の間は打鍵
            if self.egg_animating() {
                iced::window::frames().map(|_| Message::EggTick)
            } else {
                iced::Subscription::none()
            },
            if self.about_open {
                iced::event::listen_with(|event, _status, _window| {
                    use iced::keyboard::key::Named;
                    let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                        ref key, ..
                    }) = event
                    else {
                        return None;
                    };
                    let egg = match key.as_ref() {
                        iced::keyboard::Key::Named(Named::ArrowUp) => crate::render::EggKey::Up,
                        iced::keyboard::Key::Named(Named::ArrowDown) => crate::render::EggKey::Down,
                        iced::keyboard::Key::Named(Named::ArrowLeft) => crate::render::EggKey::Left,
                        iced::keyboard::Key::Named(Named::ArrowRight) => {
                            crate::render::EggKey::Right
                        }
                        iced::keyboard::Key::Named(Named::Enter) => crate::render::EggKey::Enter,
                        iced::keyboard::Key::Character("b" | "B") => crate::render::EggKey::B,
                        iced::keyboard::Key::Character("a" | "A") => crate::render::EggKey::A,
                        _ => return None,
                    };
                    Some(Message::EggKey(egg))
                })
            } else {
                iced::Subscription::none()
            },
            // Acrylic は非アクティブになると単色に戻るので、透過を保つ
            if self.acrylic_active() {
                iced::event::listen_with(|event, _status, _window| {
                    matches!(event, iced::Event::Window(iced::window::Event::Unfocused))
                        .then_some(Message::AcrylicUnfocused)
                })
            } else {
                iced::Subscription::none()
            },
            // メニューを開いたまま窓が非アクティブになったら閉じる（v4.1.0 R-16。Windows の標準のメニューと同じ）。
            // **試験の操作口では閉じない。** 別の窓が前に出るかは試験の内容と関係が無く、項目を押す前に閉じて
            // ときどき失敗していた（v5.3.0。並行して流したとき・macOS の CI）
            if self.open_menu.is_some() && !self.automation {
                iced::event::listen_with(|event, _status, _window| {
                    matches!(event, iced::Event::Window(iced::window::Event::Unfocused))
                        .then_some(Message::DismissMenu)
                })
            } else {
                iced::Subscription::none()
            },
            // メニューを開いていれば、`Esc` は 1 段戻る（v3 R-05。下の階層を閉じ、上の階層ならメニューを閉じる）
            if self.open_menu.is_some() {
                escape(|| Message::MenuKey(MenuKey::Escape))
            } else if self.about_open {
                iced::event::listen_with(|event, _status, _window| {
                    let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                        ref key, ..
                    }) = event
                    else {
                        return None;
                    };
                    (key.as_ref() == iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape))
                        .then_some(Message::CloseMenu)
                })
            } else {
                iced::Subscription::none()
            },
            // OS のメニューで押されたものを受け取る（v3 R-06。macOS だけ）
            if self.native_menu_bar() {
                iced::time::every(std::time::Duration::from_millis(50))
                    .map(|_| Message::NativeMenuPoll)
            } else {
                iced::Subscription::none()
            },
            // 検索窓・通知のドラッグ（v3.5.1）。掴んでいる間だけマウスの動きを受ける
            if self.overlay_drag.is_some() {
                iced::event::listen_with(|event, _status, _window| match event {
                    iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                        Some(Message::OverlayDrag(position))
                    }
                    iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                        iced::mouse::Button::Left,
                    )) => Some(Message::OverlayRelease),
                    _ => None,
                })
            } else {
                iced::Subscription::none()
            },
            // 通知を自動で消す（v3.5.1）。出している間だけ刻む
            if self.notice.is_some() && self.settings.aid.notice_timeout > 0 {
                iced::time::every(std::time::Duration::from_millis(500))
                    .map(|_| Message::NoticeTick)
            } else {
                iced::Subscription::none()
            },
            // 乗ってから下の階層を切り替えるまでの待ち（v3 R-05）と、`▲` `▼` に乗っている間（v3.5.1）だけ刻む
            if self.menu_pending.is_some() || self.menu_arrow.is_some() {
                iced::time::every(std::time::Duration::from_millis(50)).map(|_| Message::MenuTick)
            } else {
                iced::Subscription::none()
            },
            // **MCP サーバーからの頼みを受ける**（v2.4.0 R-06 6b。手元だけの通り道）
            if cfg!(test) {
                iced::Subscription::none()
            } else {
                iced::Subscription::run(crate::ipc::serve).map(Message::Ipc)
            },
            // 発表の最中の打鍵（v2.4.0 R-07 7c）
            if self.presenting.is_some() {
                present::keys()
            } else {
                iced::Subscription::none()
            },
            // 変数の入力欄（v5.1.0 R-05）
            self.reading_keys(),
            // フォルダーの検索の画面（v5.3.0 R-14）
            self.folder_search_keys(),
            // 試験用の操作口（`--automation` のときだけ標準入力を読む）
            if self.automation {
                iced::Subscription::run(automation::requests)
            } else {
                iced::Subscription::none()
            },
            // **v2.1.0 の画面も `Esc` で閉じる**（設定画面・ダイアログ・絞り込み）。
            // MCP から頼まれた確認（v2.4.0 R-06 6c）は、いちばん上に出しているので先に断る
            if self.reading.peek.is_some() {
                // リンク先のプレビュー（v5.1.0 R-07）
                escape(|| Message::Reading(reading::Reading::PeekClose))
            } else if self.save_conflict.is_some() {
                escape(|| Message::SaveConflict(ConflictAnswer::Cancel))
            } else if self.mcp_confirm.is_some() {
                escape(|| Message::McpAnswer(false))
            } else if self.plugin_confirm.is_some() {
                escape(|| Message::Plugin(plugins::PluginMessage::Answer(false)))
            } else if self.presenting.is_some() {
                // 発表は Esc で終わる（v2.4.0 R-07 7c）
                escape(|| Message::TogglePresentation)
            } else if self.url_dialog.is_some() && !self.confirming {
                escape(|| Message::CloseUrlDialog)
            } else if self
                .settings_screen
                .as_ref()
                .is_some_and(|screen| screen.capturing.is_some())
            {
                escape(|| Message::Setting(SettingChange::CancelCapture))
            } else if self.settings_screen.is_some() && self.browser.is_none() {
                escape(|| Message::CloseSettings)
            } else if self.encoding_dialog.is_some() {
                escape(|| Message::CloseEncodingDialog)
            } else if self.heading_picker.is_some() {
                escape(|| Message::CloseHeadingPicker)
            } else if self.snippet_picker.is_some() {
                escape(|| Message::CloseSnippetPicker)
            } else if self.command_palette.is_some() {
                escape(|| Message::CloseCommandPalette)
            } else if self.aids.macros.naming.is_some() {
                escape(|| Message::Aid(aids::Aid::MacroDiscard))
            } else if self.reading.vars.is_some() {
                escape(|| Message::Reading(reading::Reading::VarClose))
            } else if self.aids.list.is_some() {
                escape(|| Message::Aid(aids::Aid::ListClose))
            } else if self.plugin_form.is_some() && self.browser.is_none() {
                escape(|| {
                    Message::Plugin(plugins::PluginMessage::Form(
                        plugin_form::FormMessage::Cancel,
                    ))
                })
            } else if self.plugin_panel.is_some() {
                escape(|| Message::Plugin(plugins::PluginMessage::ClosePanel))
            } else if self.figure.is_some() && self.browser.is_none() {
                escape(|| Message::Figure(FigureMessage::Close))
            } else if self.diff_screen.is_some() && self.browser.is_none() && !self.search.open {
                // 検索の欄を出していれば、Esc は検索の欄を閉じる（v2.8.0 R-02）
                escape(|| Message::Diff(diff::DiffMessage::Close))
            } else if self.merge_screen.is_some() && self.browser.is_none() && !self.search.open {
                escape(|| Message::Merge(MergeMessage::Close))
            } else if self.folder_screen.is_some() && self.browser.is_none() {
                escape(|| Message::Folder(FolderMessage::Close))
            } else if self.folder_search.is_some() && self.browser.is_none() {
                escape(|| Message::FolderSearch(FolderSearchMessage::Close))
            } else if self.completion.is_some() && self.nothing_on_top() {
                // 打っている所の候補（v2.4.0 R-07 7b）
                escape(|| Message::CloseCompletion)
            } else if self.focus_mode && self.nothing_on_top() && self.figure_hold.is_none() {
                // **集中モードは Esc でも出られる**（v2.3.0 R-13）。開いたものを先に閉じる
                // （WYSIWYG の図・数式の小窓はプレビューの部品が Esc を受けて閉じる。v2.6.0 R-05）
                escape(|| Message::ToggleFocusMode)
            } else {
                iced::Subscription::none()
            },
            // **検索バーを出している間だけ効かせる。** 常時だと本文の Enter を奪う
            if self.search.open {
                // **Enter をどちらへ届けるかは受け取ってから決める**（§10.40）。
                // `listen_with` は捕まえない関数しか取れないので、
                // **Esc だけを見る。** Enter は入力欄が受け取る
                iced::event::listen_with(|event, _status, _window| {
                    use iced::keyboard::key::Named;
                    let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                        ref key, ..
                    }) = event
                    else {
                        return None;
                    };
                    match key.as_ref() {
                        iced::keyboard::Key::Named(Named::Escape) => Some(Message::CloseSearch),
                        _ => None,
                    }
                })
            } else {
                iced::Subscription::none()
            },
        ])
    }

    /// 編集画面の部品 1 つ（v3.4.0 R-15 で面ごとに呼ぶ）。`active` は操作の相手の面か。
    ///
    /// **相手でない面は打鍵を受けない**（受けると、打った文字が 2 つの面から二重に入る）。
    /// 押されたら `Aid::OtherPane` で知らせ、受けた側で面を入れ替える
    fn editor_pane<'a>(&'a self, state: &'a EditorState, active: bool) -> EditorView<'a> {
        let (editor_size, editor_line) = self.editor_sizes();
        EditorView::new(&self.document, state, move |action| {
            if active {
                Message::Editor(action)
            } else {
                Message::Aid(aids::Aid::OtherPane(action))
            }
        })
        .font(self.editor_font())
        .sizes(editor_size, editor_line)
        .folding(&self.folds, &self.fold_headings)
        // 右端で折り返す（v2.2.0）
        .wrapping(self.wrap.as_ref(), self.wrap_wanted())
        // 集中モードではミニマップを出さない（v2.3.0 R-13）
        .minimap((self.settings.minimap && !self.focus_mode).then_some(self.settings.minimap_width))
        // 記法の色（v2.3.0 R-05 C-1）
        .syntax(self.syntax_colors())
        // Markdown 以外のファイルの言語ごとの色（v2.8.0 R-01）
        .code_colors(self.plain_colors().map(|colors| (&self.code_cache, colors)))
        // 検索の一致の色（v2.8.0 R-02）
        .match_colors(self.match_colors())
        // 目 grep（v2.3.0 R-05 C-3）
        .eye_marks(self.eye.compiled.as_slice())
        // Markdown の検査の波線（v2.3.0 R-11）
        .lint_marks(&self.lint.results)
        // Marp の指示の候補（v2.4.0 R-07 7b）
        .completion(
            self.completion
                .as_ref()
                .filter(|_| active)
                .map(|completion| crate::render::CompletionView {
                    items: &completion.suggestion.items,
                    selected: completion.selected,
                    background: self.theme().palette().background,
                }),
        )
        // 指定した桁の縦線（v2.3.0 R-07）
        .guides(if self.settings.editor_guides {
            self.settings.editor_guide_columns.as_slice()
        } else {
            &[]
        })
        .highlight(&self.search.matches, self.search.current_match())
        // 現在行・括弧の強調（v3.4.0 R-01・R-02）
        .aids(
            self.settings.highlight_current_line,
            self.aids.brackets.filter(|_| active),
            self.gutter_marks(),
            self.aids.overwrite && active,
        )
        // 選んだ文字と同じ所（v3.5.0 R-03）
        .occurrences(if active {
            self.aids.occurrences.as_slice()
        } else {
            &[]
        })
        // キャレットの送り方・いまの段落以外を薄くする（v3.5.0 R-11）
        .caret_scroll(self.caret_scroll_mode())
        .follow_end(if active {
            self.follow_of(follow::Pane::Editor)
        } else {
            crate::render::FollowEnd::Off
        })
        .dim_outside(
            self.dim_lines().filter(|_| active),
            self.theme().palette().background,
        )
        // 選んだ文字のドラッグ移動（v3.4.0 R-11）
        .drag_move(true)
        // **検索バーへ入力している間だけ本文へ入れない**（§10.40）。
        // 開いているだけなら打てる——探した場所を見ながら直せるように
        // メニューを開いている間は本文へ入れない（割り当て文字が入ってしまう）
        .accept_keys(
            active
                && !self.search_focused
                && self.goto.is_none()
                && self.open_menu.is_none()
                && self.heading_picker.is_none()
                && self.snippet_picker.is_none()
                && self.command_palette.is_none()
                && self.aids.list.is_none()
                && self.aids.macros.naming.is_none(),
        )
        .display(
            self.tab_width(),
            self.settings.show_invisibles,
            self.settings.show_gremlins,
            // 行末の印は、保存時に戻す改行コードで形が変わる（§4.11）
            self.meta.format.line_ending == crate::io::LineEnding::Crlf,
        )
    }

    pub fn view(&self) -> Element<'_, Message> {
        // 初回描画の時刻を 1 度だけ出す（設計メモ DD-OPEN-01）。
        //
        // **計測のときだけ出す**（v2.1.3。`MDVIEW_STARTUP_LOG=1`）。いつも出していたため、
        // 端末から起動すると経過時間が流れていた。`measure-startup.ps1` が立てる
        static LOGGED: std::sync::Once = std::sync::Once::new();
        LOGGED.call_once(|| {
            if std::env::var(mdview_core::env_name("STARTUP_LOG")).as_deref() != Ok("1") {
                return;
            }
            if let Some(start) = crate::PROCESS_START.get() {
                eprintln!(
                    "STARTUP 起動〜初回描画 {:.0}ms",
                    start.elapsed().as_secs_f64() * 1000.0
                );
            }
        });

        // 実描画回数を数える。**タイマーの刻み数とは一致しない**ため別に数える
        // （PoC で 1 度取り違え、vsync を超える値が出た。§6.1）
        if let Some(bench) = &self.bench {
            bench.frames.set(bench.frames.get() + 1);
        }

        // 発表の画面（v2.4.0 R-07 7c）。**窓いっぱいに 1 枚だけ**
        if let Some(view) = self.present_view() {
            return view;
        }

        // **文字の大きさと行間は設定から**（R-11）。表示倍率を掛け合わせる
        let editor_size = self.editor_sizes().0;
        let mut editor = self.editor_pane(&self.editor, true);
        if self.bench.is_some() {
            editor = editor.show_gutter(bench_show_gutter());
        }
        // 編集画面を上下に分ける（v3.4.0 R-15）。**操作の相手の面がいつも `self.editor`**
        let editor: Element<'_, Message> = match self.aids.split.as_ref() {
            Some(split) => {
                let other: Element<'_, Message> = self.editor_pane(&split.other, false).into();
                let editor: Element<'_, Message> = editor.into();
                let (top, bottom) = if split.active_top {
                    (editor, other)
                } else {
                    (other, editor)
                };
                column![
                    container(top).width(Length::Fill).height(Length::Fill),
                    iced::widget::rule::horizontal(1),
                    container(bottom).width(Length::Fill).height(Length::Fill),
                ]
                .into()
            }
            // 画面の外の見出しを上端に重ねる（v3.5.0 R-12）
            None => aids::with_sticky(editor.into(), self.sticky_view()),
        };
        // 桁の目盛り（v2.3.0 R-07）。**本文の上に置き、本文の左端と横の送りに揃える**
        let editor: Element<'_, Message> = if self.settings.editor_ruler && !self.focus_mode {
            let left = crate::render::text_left(self.document.text().len_lines(), editor_size);
            let scroll_x = if self
                .wrap
                .as_ref()
                .is_some_and(crate::render::wrap::Wrap::wraps)
            {
                0.0
            } else {
                self.editor.scroll_x
            };
            let line = self.cursor_line_text();
            let caret =
                crate::render::cells_before(&line, self.editor.cursor_column, self.tab_width());
            column![
                crate::render::ruler::Ruler::new(
                    left,
                    scroll_x,
                    caret,
                    self.editor_font(),
                    editor_size
                )
                // ミニマップの上には描かない
                .right_reserve(if self.settings.minimap {
                    self.settings.minimap_width
                } else {
                    0.0
                }),
                editor,
            ]
            .into()
        } else {
            editor
        };
        let editor = container(editor).width(Length::Fill).height(Length::Fill);
        // 背景画像を本文の下に敷く（v2.4.0 R-01）
        let editor = container(self.with_backdrop(backdrop_view::Layer::Editor, editor))
            .width(Length::Fill)
            .height(Length::Fill);
        let wysiwyg = self.mode == ViewMode::Wysiwyg;
        let preview = container(
            PreviewView::new(&self.document, &self.preview, Message::Preview)
                // `<details>` の開き方（v2.9.0 R-03）
                .details(self.details_folds())
                .zoom(preview_factor(&self.settings))
                // Markdown 以外のファイルの言語ごとの色（v2.8.0 R-01）
                .code_language(self.plain_colors())
                .match_color(self.match_colors().0)
                // 自分の配色（v2.3.0 R-05）
                .colors(self.preview_colors())
                .eye_marks(self.eye.compiled.as_slice())
                .embeds(&self.embeds)
                // 押して編集画面の行へ飛ぶ・キャレットを追う（v2.4.0 R-03）。**WYSIWYG では押すとキャレットを置く**
                .jump(
                    (self.settings.preview_jump && !wysiwyg)
                        .then_some(self.settings.preview_jump_click),
                )
                .reveal(if wysiwyg {
                    self.document.block_at_byte(self.caret_byte())
                } else {
                    self.preview_reveal()
                })
                // 図を拡大して見る（v2.4.0 R-04）
                .figures(
                    self.settings.figure_zoom && !wysiwyg,
                    self.settings.figure_button,
                )
                // コードブロックのコピー（v2.4.0 R-04 b）
                .code_copy(self.settings.code_copy_button && !wysiwyg)
                // Marp の文書はスライドの枠で（v2.4.0 R-07 7a）。**WYSIWYG では普通の文書として直す**（v2.5.0 §0.2）
                .slides(if wysiwyg { None } else { self.deck.as_ref() })
                // 欄を出している frontmatter は本文では描かない（v2.6.0 R-03。スライドの枠のときはスライドが扱う）
                .hide_front(if self.deck.is_some() && !wysiwyg {
                    None
                } else {
                    self.front_hidden_end()
                })
                // 描いた文字の上で直す（v2.5.0 R-01 a）
                // 図・数式の原文の小窓（v2.5.1 R-01）
                .figure_edit(if wysiwyg {
                    self.open_figure_edit()
                } else {
                    None
                })
                .wysiwyg(wysiwyg.then(|| crate::render::WysiwygCaret {
                    byte: self.caret_byte(),
                    anchor: self.editor.anchor,
                    preedit: self.editor.preedit.as_deref(),
                    visible: self.editor.caret_visible,
                }))
                .base_dir(self.meta.base_dir())
                // v5.1.0 R-05〜R-07
                .mask(self.mask())
                .code_vars(self.settings.aid.code_variables && !wysiwyg)
                .link_rest(self.settings.aid.link_preview && !wysiwyg)
                .follow_end(self.follow_of(follow::Pane::Preview))
                .highlight(if self.search.open {
                    self.search.compiled.as_ref()
                } else {
                    None
                }),
        )
        .width(Length::Fill)
        .height(Length::Fill);
        // 図のファイル（`.mmd`・`.svg`）は、ファイル全体を 1 枚の図として出す（v3 R-13）
        let preview: Element<'_, Message> = match self.file_figure_view() {
            Some(view) => view,
            None => preview.into(),
        };
        let preview = container(self.with_backdrop(backdrop_view::Layer::Preview, preview))
            .width(Length::Fill)
            .height(Length::Fill);
        // frontmatter の欄（v2.6.0 R-03）。プレビューの頭に
        let preview: Element<'_, Message> = match self.front_panel() {
            Some(panel) => column![panel, preview].into(),
            None => preview.into(),
        };

        // 表示モード（§8）
        let main: Element<'_, Message> = match self.mode {
            ViewMode::Edit => editor.into(),
            ViewMode::Preview => preview,
            // 描いた文字の上で直す（v2.5.0 R-01 a）。上に書式の道具の帯
            ViewMode::Wysiwyg => column![self.wysiwyg_toolbar(), preview].into(),
            ViewMode::Split => {
                // 設定の比率で分ける（§13.5）。つまみで変える口は次の段階
                let left = (self.settings.split_ratio * 100.0).round().max(1.0) as u16;
                let right = (100 - left.min(99)).max(1);
                // 分割表示の 2 つにまたがって 1 枚（v2.4.0 R-01）
                self.with_backdrop(
                    backdrop_view::Layer::Span,
                    row![
                        container(editor).width(Length::FillPortion(left)),
                        // **掴んで動かせる**（受入条件 §23.1）
                        Divider::new(Message::SplitRatio),
                        container(preview).width(Length::FillPortion(right)),
                    ],
                )
            }
        };

        // **確認中は本文を覆う**（§18.2 / SCR-004）。
        // 答えるまで編集させないことで、状態の食い違いを防ぐ
        let main: Element<'_, Message> = if let Some(conflict) = &self.save_conflict {
            // 保存先が外で変わっていた（v5.0.0 R-01）
            self.conflict_view(conflict)
        } else if let Some(confirm) = &self.mcp_confirm {
            // **MCP から頼まれた確認がいちばん先**（v2.4.0 R-06 6c。答えるまで AI が待っている）
            self.mcp_confirm_view(confirm)
        } else if let Some(confirm) = &self.plugin_confirm {
            // プラグインのスクリプトを動かしてよいか（答えるまで本文を触らせない）
            self.plugin_confirm_view(confirm)
        } else if let Some(browser) = &self.browser {
            // **答えるまで本文を触らせない**（確認ダイアログと同じ扱い）。
            // **設定画面より前に見る**（v2.4.0。設定画面の「選ぶ…」から開く）
            self.browser_view(browser)
        } else if let Some(screen) = &self.settings_screen {
            // **設定画面は本文を覆う**（R-03）。About と同じ扱い
            self.settings_view(screen)
        } else if self.about_open {
            self.about_view()
        } else if let Some(screen) = &self.figure {
            // **図を拡大して見る画面は本文を覆う**（v2.4.0 R-04）
            self.figure_view(screen)
        } else if let Some(screen) = &self.diff_screen {
            // **diff の画面は本文を覆う**（v2.3.0 R-02。設定画面と同じ扱い）
            self.diff_view(screen)
        } else if let Some(screen) = &self.merge_screen {
            // マージ・フォルダーの比較の画面も本文を覆う（v2.6.0 R-04）
            self.merge_view(screen)
        } else if let Some(screen) = &self.folder_screen {
            self.folder_view(screen)
        } else if let Some(screen) = &self.folder_search {
            self.folder_search_view(screen)
        } else if let Some(draft) = &self.draft {
            // **いちばん先に出す**（§18.3）。起動直後に答えるもの
            self.draft_view(draft)
        } else if self.confirming {
            self.confirm_view()
        } else if let Some(dialog) = &self.encoding_dialog {
            self.encoding_dialog_view(dialog)
        } else if let Some(dialog) = &self.url_dialog {
            // 「URL を開く」（v2.4.0 R-09）
            container(self.url_dialog_view(dialog))
                .center(Length::Fill)
                .into()
        } else if let Some(dialog) = &self.export_dialog {
            // **答えるまで本文を触らせない**（確認ダイアログと同じ扱い）
            self.export_dialog_view(dialog)
        } else if self.settings.toc_visible && !self.focus_mode {
            row![
                container(self.toc_view())
                    .width(Length::Fixed(self.settings.toc_width))
                    .height(Length::Fill),
                Divider::new(Message::TocWidth),
                main,
            ]
            .into()
        } else {
            main
        };
        // AI パネル（v4.0.0 R-01）。右端。確認やダイアログを出している間も見せる（AI の頼みで出た確認もあるため）
        let main: Element<'_, Message> = if self.ai_panel_shown() {
            row![
                main,
                Divider::new(Message::AiWidth),
                container(self.ai_panel_view())
                    .width(Length::Fixed(self.settings.ai_panel_width))
                    .height(Length::Fill),
            ]
            .into()
        } else {
            main
        };

        // **文字コードの表示は押せる**（R-04）。押すとダイアログが開く
        // 書式に `{encoding}` が無ければ押す所は無い（v2.2.0）
        let (head, encoding, tail) = self.status().parts(&self.settings.status_format);
        let mut status = row![text(head).size(12)];
        if let Some(encoding) = encoding {
            status = status.push(
                button(text(encoding).size(12))
                    .padding([0, 2])
                    .style(button::text)
                    .on_press(Message::OpenEncodingDialog),
            );
        }
        let status = status
            .push(text(tail).size(12))
            // 最後に読み直した時刻（v5.0.0 R-02）
            .push(text(self.reload_status().unwrap_or_default()).size(12))
            .align_y(iced::Alignment::Center);

        // **集中モードではメニューを隠す**（v2.3.0 R-13）。打鍵と Esc で出られる
        let mut body = if self.focus_mode || self.native_menu_bar() {
            column![]
        } else {
            column![container(self.chrome()).padding(6)]
        };

        // 検索バー（§8.2）は本文の右上に重ねる（v3.5.1。`with_overlays`）。
        // **本文の上の帯は一段浮かせる**（v2.3.0 R-12。行へ移動・絞り込み）
        if let Some(input) = &self.goto {
            body = body.push(fluent::float(self.goto_view(input)));
        }
        if let Some(picker) = &self.heading_picker {
            body = body.push(fluent::float(self.heading_picker_view(picker)));
        }
        // スニペットの一覧（v2.3.0 R-08）
        if let Some(query) = &self.snippet_picker {
            body = body.push(fluent::float(self.snippet_picker_view(query)));
        }
        // コマンドパレット（v2.4.0 R-02）
        if let Some(query) = &self.command_palette {
            body = body.push(fluent::float(self.command_palette_view(query)));
        }
        // 記録を終えたマクロの名前（v3.5.1）
        if let Some(naming) = &self.aids.macros.naming {
            body = body.push(fluent::float(self.macro_naming_view(naming)));
        }
        // 変数の入力欄（v5.1.0 R-05）
        if let Some(form) = &self.reading.vars {
            body = body.push(fluent::float(self.vars_view(form)));
        }
        // 浮かせた一覧（v3.5.0 R-10 ローカル履歴）
        if let Some(list) = &self.aids.list {
            body = body.push(fluent::float(self.aid_list_view(list)));
        }
        // プラグインの入力フォーム・設定
        if let Some(form) = &self.plugin_form {
            body = body.push(fluent::float(self.plugin_form_view(form)));
        }
        // プラグインのパネル
        if let Some(panel) = &self.plugin_panel {
            body = body.push(fluent::float(self.plugin_panel_view(panel)));
        }

        // 大きすぎるので先頭だけを開いていることを帯で知らせる（v3 R-12）
        if let Some(band) = self.large_band() {
            body = body.push(band);
        }
        // **外で書き換えられたことを帯で知らせる**（R-21）
        if self.watch.changed {
            let warning = if self.meta.dirty {
                "このファイルは他のアプリで変更されました。再読み込みすると、編集中の内容はファイルの内容に置き換わります（元に戻せます）。"
            } else {
                "このファイルは他のアプリで書き換えられました。"
            };
            let choice = |label: &'static str, message: Message| {
                button(text(label).size(11))
                    .padding([2, 8])
                    .on_press(message)
            };
            let mut band = row![
                text(warning).size(12),
                choice("再読み込み", Message::ReloadExternal),
            ];
            if self.meta.dirty {
                band = band.push(choice("マージ", Message::MergeExternal));
            }
            if !self.settings.reload_unmodified {
                band = band.push(choice(
                    external::RELOAD_ALWAYS,
                    Message::ReloadExternalAlways,
                ));
            }
            body = body.push(
                container(
                    band.push(choice("無視する", Message::IgnoreExternal))
                        .spacing(8)
                        .align_y(iced::Alignment::Center),
                )
                .padding(6),
            );
        }

        // 出力の進み具合（§17.10）。**取り消せる**
        if let Some(job) = &self.export {
            body = body.push(
                container(
                    row![
                        text(job.label()).size(12),
                        button(text("キャンセル").size(11))
                            .padding([2, 8])
                            .on_press(Message::CancelExport),
                    ]
                    .spacing(8)
                    .align_y(iced::Alignment::Center),
                )
                .padding(6),
            );
        }

        // 通知は本文の右下に重ねる（v3.5.1。`with_overlays`）
        let main = self.with_overlays(main);

        // **どのファイルの部分を当てるか選ぶ帯**（v2.3.0 R-04 D-6）
        if let Some(files) = &self.patch_choice {
            body = body.push(container(self.patch_choice_view(files)).padding([0, 6]));
        }
        let body = body.push(main);
        self.view_tail(body, status)
    }

    /// 本文に重ねる検索の欄（右上）と通知（右下）（v3.5.1）。**差し込まないので本文がずれない**。
    /// 欄の上ではマウスを下の本文へ渡さない（押してもキャレットが動かない）
    fn with_overlays<'a>(&'a self, main: Element<'a, Message>) -> Element<'a, Message> {
        // **ドラッグで動かせる**（v3.5.1）。位置は角からのずれで持ち、本文の領域の大きさ（`responsive`）で収める。
        // 検索窓と通知は別の層にする（片方を動かしても、もう片方を押さない）
        // **何も重ねないときも、同じ重なりの形にする**（v5.1.0）。形が変わると、プレビューの部品の状態
        // （ポインターの下のリンク・レイアウトのキャッシュ）が捨てられ、リンクの上で止まったことが分からない
        // **リンクの行き先**（v3.5.1）。ブラウザと同じく左下。押せないのでマウスは下へ通す
        let link = self.link_hover.as_ref().map(|target| {
            column![
                iced::widget::Space::new().height(Length::Fill),
                row![
                    container(text(target).size(11))
                        .padding([3, 8])
                        .max_width(720)
                        .style(container::bordered_box),
                    iced::widget::Space::new().width(Length::Fill),
                ],
            ]
            .padding([4, 6])
        });
        let search = self.search.open.then(|| {
            iced::widget::responsive(move |area| {
                let width = SEARCH_WIDTH.min((area.width - 24.0).max(200.0));
                let (x, y) = clamp_search_offset(self.settings.search_offset, area, width);
                column![
                    iced::widget::Space::new().height(Length::Fixed(y)),
                    row![
                        iced::widget::Space::new().width(Length::Fill),
                        iced::widget::mouse_area(
                            container(fluent::float(focusable(self.search_view())))
                                .width(Length::Fixed(width)),
                        )
                        .interaction(iced::mouse::Interaction::Idle),
                        iced::widget::Space::new().width(Length::Fixed(x)),
                    ],
                ]
                .padding([4, 6])
                .into()
            })
        });
        let notice = self.notice.as_ref().map(|notice| {
            iced::widget::responsive(move |area| {
                let width = NOTICE_WIDTH.min((area.width - 24.0).max(200.0));
                let (x, y) = clamp_notice_offset(self.settings.notice_offset, area);
                column![
                    iced::widget::Space::new().height(Length::Fill),
                    row![
                        iced::widget::Space::new().width(Length::Fill),
                        iced::widget::mouse_area(
                            container(fluent::float(self.notice_view(notice))).max_width(width),
                        )
                        .interaction(iced::mouse::Interaction::Idle)
                        .on_enter(Message::NoticeHover(true))
                        .on_exit(Message::NoticeHover(false)),
                        iced::widget::Space::new().width(Length::Fixed(x)),
                    ],
                    iced::widget::Space::new().height(Length::Fixed(y)),
                ]
                .padding([4, 6])
                .into()
            })
        });
        iced::widget::stack![main, link, search, notice].into()
    }

    /// 掴む所（v3.5.1）。押して動かす・ダブルクリックで元の位置へ。乗ると手の形になる
    fn overlay_grip<'a>(
        &self,
        content: impl Into<Element<'a, Message>>,
        kind: OverlayKind,
    ) -> Element<'a, Message> {
        let dragging = self.overlay_drag.is_some_and(|(k, _)| k == kind);
        iced::widget::mouse_area(content)
            .on_press(Message::OverlayGrab(kind))
            .on_double_click(Message::OverlayReset(kind))
            .interaction(if dragging {
                iced::mouse::Interaction::Grabbing
            } else {
                iced::mouse::Interaction::Grab
            })
            .into()
    }

    /// 掴んで動かした（v3.5.1）。動いた量だけ角からのずれを変え、窓の中に収める
    fn drag_overlay(&mut self, at: iced::Point) {
        let Some((kind, last)) = self.overlay_drag else {
            return;
        };
        self.overlay_drag = Some((kind, Some(at)));
        let Some(last) = last else {
            return;
        };
        let (dx, dy) = (at.x - last.x, at.y - last.y);
        // 収める大きさは窓の大きさで見積もる（描くときに本文の領域で収め直す）
        let area = iced::Size::new(self.window_width, self.window_height);
        match kind {
            OverlayKind::Search => {
                let (x, y) = self.settings.search_offset;
                let width = SEARCH_WIDTH.min((area.width - 24.0).max(200.0));
                self.settings.search_offset = clamp_search_offset((x - dx, y + dy), area, width);
            }
            OverlayKind::Notice => {
                let (x, y) = self.settings.notice_offset;
                self.settings.notice_offset = clamp_notice_offset((x - dx, y - dy), area);
            }
        }
    }

    /// 通知の中身（v3.5.1 から本文の右下に重ねる）
    fn notice_view<'a>(&'a self, notice: &'a notice::Notice) -> Element<'a, Message> {
        {
            // 字の部分を掴んで動かせる（v3.5.1）。× とリンクは押せるまま
            let mut line =
                row![self.overlay_grip(text(&notice.text).size(12), OverlayKind::Notice)]
                    .spacing(8)
                    .align_y(iced::Alignment::Center);

            // 出力したファイルは、その場から開けるようにする。
            // **長いパスは真ん中を省く**（窓の幅を押し広げないため）
            if let Some(label) = notice.link_label(NOTICE_PATH_CHARS) {
                line = line.push(
                    button(text(label).size(12))
                        .padding([2, 4])
                        .style(button::text)
                        .on_press(Message::OpenNoticeLink),
                );
            }

            // **閉じる印は右上に置く**（v3.5.1。複数行の通知でも上端に揃える）
            row![
                container(line).width(Length::Fill),
                iced::widget::tooltip(
                    button(text("×").size(13))
                        .padding([0, 6])
                        .style(button::text)
                        .on_press(Message::DismissNotice),
                    container(text("閉じる").size(11))
                        .padding([3, 6])
                        .style(container::bordered_box),
                    iced::widget::tooltip::Position::Left,
                ),
            ]
            .spacing(4)
            .align_y(iced::Alignment::Start)
            .into()
        }
    }

    /// いまの選択（無ければキャレットの位置の空の範囲。バイト）
    fn search_selection(&self) -> std::ops::Range<usize> {
        self.selected().unwrap_or_else(|| {
            let caret = self.caret_byte();
            caret..caret
        })
    }

    /// 探し始める位置（v3.5.1）。最後に一致へ移してから選択・キャレットが動いていれば（利用者が動かした・
    /// 編集した）、いまの位置に取り直す。動いていなければ（欄に打っている間）そのまま
    fn search_origin(&mut self) -> usize {
        let now = self.search_selection();
        if self.search.origin.is_none() || self.search.landed.as_ref() != Some(&now) {
            self.search.origin = Some(now.start);
        }
        self.search.origin.unwrap_or(0)
    }

    /// 次・前の一致へ（v3.5.1）。**いまの選択・キャレットから探す**。端で回ったら知らせる
    fn step_search(&mut self, forward: bool) {
        let now = self.search_selection();
        let step = if forward {
            self.search.first_from(now.end)
        } else {
            self.search.last_before(now.start)
        };
        let Some((index, wrapped)) = step else {
            return;
        };
        self.search.current = index;
        self.jump_to_match();
        // 移った先から打ち直せるよう、起点も移す
        self.search.origin = self.search.landed.as_ref().map(|r| r.start);
        if wrapped && self.search.matches.len() > 1 {
            self.notice = Some(notice::Notice::plain(if forward {
                "末尾まで検索したため、先頭から検索しました"
            } else {
                "先頭まで検索したため、末尾から検索しました"
            }));
        }
    }

    /// 件数の表示（v3.5.1。編集中の文書で、選択が一致の上に無ければ `?/12`）
    fn search_label(&self) -> String {
        let on_match = self.search_target != SearchTarget::Main
            || self.search.match_at(&self.search_selection()) == Some(self.search.current);
        self.search.label_at(on_match)
    }

    /// ボタンに乗ったら、その操作の打鍵を出す（v3.5.1。割り当てを変えていればその打鍵。無ければ出さない）
    fn key_tip<'a>(
        &self,
        button: iced::widget::Button<'a, Message>,
        command: keymap::Command,
    ) -> Element<'a, Message> {
        let accel = self.keymap.accel(command);
        if accel.is_empty() {
            return button.into();
        }
        iced::widget::tooltip(
            button,
            container(text(accel).size(11))
                .padding([3, 6])
                .style(container::bordered_box),
            iced::widget::tooltip::Position::Bottom,
        )
        .into()
    }

    /// 検索・置換の欄の中身が語とずれていたら作り直す（v3.5.1）。キャレットは末尾に置く
    fn sync_search_box(&mut self) {
        fn sync(content: &mut iced::widget::text_editor::Content, text: &str) {
            if search_box_text(content) != text {
                *content = iced::widget::text_editor::Content::with_text(text);
                content.perform(iced::widget::text_editor::Action::Move(
                    iced::widget::text_editor::Motion::DocumentEnd,
                ));
            }
        }
        sync(&mut self.search_box, &self.search.query);
        sync(&mut self.replace_box, &self.search.replacement);
    }

    /// 通知を消すかを見る（v3.5.1）。出してから設定の秒数が経っていれば消す。**乗せている間は数え直す**
    fn notice_tick(&mut self, now: std::time::Instant) {
        let Some(notice) = &self.notice else {
            self.notice_since = None;
            self.notice_hover = false;
            return;
        };
        let timeout = self.settings.aid.notice_timeout;
        let fresh = self
            .notice_since
            .as_ref()
            .is_none_or(|(text, _)| *text != notice.text);
        // 乗せている間・動かしている間は数えない
        let held = self.notice_hover
            || self
                .overlay_drag
                .is_some_and(|(k, _)| k == OverlayKind::Notice);
        if fresh || held || timeout == 0 {
            self.notice_since = Some((notice.text.clone(), now));
            return;
        }
        if let Some((_, since)) = &self.notice_since {
            if now.duration_since(*since) >= std::time::Duration::from_secs(u64::from(timeout)) {
                self.notice = None;
                self.notice_since = None;
            }
        }
    }

    /// `view` の残り（本文の下の一覧・ステータスバー・メニュー）
    fn view_tail<'a>(
        &'a self,
        mut body: iced::widget::Column<'a, Message>,
        status: iced::widget::Row<'a, Message>,
    ) -> Element<'a, Message> {
        // Markdown の検査の一覧（v2.3.0 R-11）。**本文の下に出す**
        if self.lint.panel
            && self.settings_screen.is_none()
            && self.diff_screen.is_none()
            && self.merge_screen.is_none()
            && self.folder_screen.is_none()
            && self.folder_search.is_none()
            && !self.focus_mode
        {
            body = body.push(self.lint_panel());
        }
        // 参照・リンク切れの一覧（R-07 / R-19）。**本文の下に出す**
        if let Some(results) = &self.results {
            if self.settings_screen.is_none() && !self.focus_mode {
                body = body.push(container(self.results_view(results)).padding([0, 6]));
            }
        }
        // 集中モードではステータスバーを隠す（v2.3.0 R-13）
        if !self.focus_mode {
            body = body.push(container(status).padding(6));
        }

        // 窓全体に敷く（v2.4.0 R-01）
        let body = self.with_backdrop(backdrop_view::Layer::Window, body);
        // Mica 風の地（v2.4.0 R-05）。**いちばん下に敷く**
        let body = self.with_mica(body);
        // リンク先のプレビュー（v5.1.0 R-07）。**出していないときも同じ重なりの形にする**（`with_overlays` と同じ理由）
        let body: Element<'a, Message> = iced::widget::stack![body, self.peek_layer()].into();

        // **開いたメニューは本文の上に重ねる。** 押し下げると画面が跳ねる
        match self.open_menu {
            // 右クリックのメニューは、**外を押したら閉じるだけ**にする（OS のメニューと同じ）。
            // 窓全体に敷いた受け口が、下の本文より先に押下を受ける
            Some(open) if open.is_context() => {
                let catcher = iced::widget::mouse_area(
                    iced::widget::Space::new()
                        .width(Length::Fill)
                        .height(Length::Fill),
                )
                .on_press(Message::DismissContextMenu)
                .on_right_press(Message::DismissContextMenu)
                .on_middle_press(Message::DismissContextMenu);
                iced::widget::stack![body, catcher, self.dropdown(open)].into()
            }
            // メニューバーのメニューも、**外を押したら閉じるだけ**にする（v4.1.0 R-16）。
            // メニューバーの行は受け口から外し、見出しの切り替え（押す・乗せる）を妨げない
            Some(open) => {
                let catcher = iced::widget::mouse_area(
                    iced::widget::Space::new()
                        .width(Length::Fill)
                        .height(Length::Fill),
                )
                .on_press(Message::DismissMenu)
                .on_right_press(Message::DismissMenu)
                .on_middle_press(Message::DismissMenu);
                let catcher = iced::widget::column![
                    iced::widget::Space::new().height(Length::Fixed(MENU_BAR_HEIGHT)),
                    catcher
                ];
                iced::widget::stack![body, catcher, self.dropdown(open)].into()
            }
            None => body,
        }
    }
}

#[cfg(test)]
mod menu_close_tests {
    use super::*;

    /// **エディタが自分から出す知らせでは、開いたメニューを閉じない**。
    ///
    /// Linux（X11）では IME の開閉が入力の受け口の変化のたびに届き、
    /// 開いた直後に閉じていた（GUI 試験で見つかった）
    #[test]
    fn editor_housekeeping_keeps_the_menu_open() {
        let mut app = App::new().0;
        let _ = app.update(Message::OpenMenu(menu::Menu::File));
        for message in [
            Message::Editor(Action::Ime(ImeAction::Opened)),
            Message::Editor(Action::Ime(ImeAction::Closed)),
            Message::Editor(Action::ScrollTo { top_line: 0 }),
            Message::Editor(Action::ScrollXTo { to: 0.0 }),
        ] {
            let _ = app.update(message);
            assert_eq!(app.open_menu, Some(menu::Menu::File));
        }
        // 利用者の操作では閉じる
        let _ = app.update(Message::Editor(Action::Insert("a".to_owned())));
        assert_eq!(app.open_menu, None);
    }
}

#[cfg(test)]
mod notice_tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// 通知は設定の秒数で消える。乗せている間・0 秒の設定では消えない。新しい通知は数え直す（v3.5.1）
    #[test]
    fn notices_fade_after_the_timeout() {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        assert_eq!(app.settings.aid.notice_timeout, 10);
        let start = Instant::now();
        app.notice = Some(notice::Notice::plain("保存しました"));
        app.notice_tick(start);
        app.notice_tick(start + Duration::from_secs(9));
        assert!(app.notice.is_some(), "早すぎる");
        // 別の通知に替われば数え直す
        app.notice = Some(notice::Notice::plain("別の知らせ"));
        app.notice_tick(start + Duration::from_secs(9));
        app.notice_tick(start + Duration::from_secs(12));
        assert!(app.notice.is_some(), "替わったのに数え直さない");
        // 乗せている間は消えない
        let _ = app.update(Message::NoticeHover(true));
        app.notice_tick(start + Duration::from_secs(60));
        assert!(app.notice.is_some());
        let _ = app.update(Message::NoticeHover(false));
        app.notice_tick(start + Duration::from_secs(65));
        assert!(app.notice.is_some(), "離してすぐ消えた");
        app.notice_tick(start + Duration::from_secs(71));
        assert!(app.notice.is_none());
        // 0 秒なら消さない
        app.settings.aid.notice_timeout = 0;
        app.notice = Some(notice::Notice::plain("残る"));
        app.notice_tick(start);
        app.notice_tick(start + Duration::from_secs(3600));
        assert!(app.notice.is_some());
    }
}

#[cfg(test)]
mod search_box_tests {
    use super::*;
    use iced::widget::text_editor::{Action as EditorAction, Edit};

    /// 検索の欄は複数行を打てる（v3.5.1）。貼り付けた CRLF は LF にそろえ、正規表現なしで行をまたいで当たる。
    /// 語が外から変われば欄を作り直す。F3 は次の一致へ
    #[test]
    fn the_search_box_takes_several_lines() {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        app.replace_document("a\nb\nab\nb\na\nb\n".to_owned(), DocumentMeta::untitled());
        let _ = app.update(Message::OpenSearch);
        let _ = app.update(Message::SearchEdit(EditorAction::Edit(Edit::Paste(
            std::sync::Arc::new("a\r\nb".to_owned()),
        ))));
        assert_eq!(app.search.query, "a\nb");
        assert!(!app.search.use_regex);
        let pattern = app.search.pattern().expect("語");
        let generation = app.search.generation;
        let found = pattern.find_all(app.document.text());
        let _ = app.update(Message::SearchFound {
            generation,
            found: Ok(found),
            jump: true,
        });
        assert_eq!(app.search.matches.len(), 2, "行をまたいで当たらない");
        // F3 で次の一致へ
        let before = app.search.current;
        let _ = app.update(keymap::Command::FindNext.message());
        assert_ne!(app.search.current, before);
        // Enter は改行を足す
        let _ = app.update(Message::SearchEdit(EditorAction::Edit(Edit::Enter)));
        assert_eq!(app.search.query, "a\nb\n");
        // 語が外から変われば欄もそれに揃う
        let _ = app.update(Message::SearchInput("xyz".to_owned()));
        assert_eq!(search_box_text(&app.search_box), "xyz");
        // 置換の打鍵: 置換の欄が閉じていれば開くだけ（置換しない）
        assert!(!app.search.replacing);
        let before = app.document.text().to_string();
        let _ = app.update(keymap::Command::ReplaceAll.message());
        assert!(app.search.replacing);
        assert_eq!(
            app.document.text().to_string(),
            before,
            "開いただけで置換した"
        );
        // 置換の欄も複数行を打てる。外から変われば揃う
        let _ = app.update(Message::ReplaceEdit(EditorAction::Edit(Edit::Paste(
            std::sync::Arc::new("x\r\ny".to_owned()),
        ))));
        assert_eq!(app.search.replacement, "x\ny");
        let _ = app.update(Message::ReplaceInput("z".to_owned()));
        assert_eq!(search_box_text(&app.replace_box), "z");
        // 複数行の欄では ↑ / ↓ で履歴をたどらない
        app.settings.search_history = vec!["old".to_owned()];
        let _ = app.update(Message::SearchInput("p\nq".to_owned()));
        let _ = app.update(Message::Aid(aids::Aid::History {
            replace: false,
            older: true,
        }));
        assert_eq!(app.search.query, "p\nq");
    }
}

#[cfg(test)]
mod search_origin_tests {
    use super::*;

    fn app_with(text: &str) -> App {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        app.replace_document(text.to_owned(), DocumentMeta::untitled());
        app
    }

    /// 走査の結果を手で届ける（裏の仕事の代わり）
    fn finish(app: &mut App, jump: bool) {
        let pattern = app.search.pattern().expect("語");
        let generation = app.search.generation;
        let found = pattern.find_all(app.document.text());
        let _ = app.update(Message::SearchFound {
            generation,
            found: Ok(found),
            jump,
        });
    }

    fn selected_text(app: &App) -> Option<(usize, usize)> {
        app.selected().map(|range| (range.start, range.end))
    }

    /// キャレットの後ろの一致へ飛び、それを選ぶ。F3 は選択の後ろから、端で回ると知らせる（v3.5.1）
    #[test]
    fn searching_starts_at_the_caret() {
        // a の位置: 0・4・8
        let mut app = app_with("a..\na..\na..\n");
        app.editor.place_caret(1, 1);
        let _ = app.update(Message::OpenSearch);
        let _ = app.update(Message::SearchInput("a".to_owned()));
        finish(&mut app, true);
        assert_eq!(app.search.current, 2, "先頭の 1 件目へ戻った");
        assert_eq!(selected_text(&app), Some((8, 9)), "一致を選ばない");
        assert_eq!(app.search_label(), "3/3");
        // 末尾から次へ: 先頭へ回って知らせる
        app.notice = None;
        let _ = app.update(Message::SearchStep(true));
        assert_eq!(app.search.current, 0);
        assert!(app
            .notice
            .as_ref()
            .is_some_and(|n| n.text.contains("先頭から")));
        // キャレットを自分で動かすと、番号は ? になり、次へはそこから探す
        app.editor.place_caret(1, 2);
        assert_eq!(app.search_label(), "?/3");
        let _ = app.update(Message::SearchStep(true));
        assert_eq!(app.search.current, 2);
        let _ = app.update(Message::SearchStep(false));
        assert_eq!(app.search.current, 1);
    }

    /// 置換は選んだ一致だけ。続けて押すと前から順に進み、先頭へ戻らない。
    /// 一致の上に居なければ移るだけ（v3.5.1）
    #[test]
    fn replacing_moves_forward() {
        let mut app = app_with("a\na\na\na\n");
        app.editor.place_caret(1, 0);
        let _ = app.update(Message::OpenSearch);
        let _ = app.update(Message::ToggleReplace);
        let _ = app.update(Message::SearchInput("a".to_owned()));
        let _ = app.update(Message::ReplaceInput("b".to_owned()));
        finish(&mut app, true);
        assert_eq!(app.search.current, 1);
        let _ = app.update(Message::ReplaceOne);
        assert_eq!(app.document.text().to_string(), "a\nb\na\na\n");
        // 置換のあとの走査は、次の一致へ飛ぶ（本番では結果に `jump` が付いて届く）
        finish(&mut app, true);
        assert_eq!(selected_text(&app), Some((4, 5)), "次の一致へ進まない");
        let _ = app.update(Message::ReplaceOne);
        assert_eq!(app.document.text().to_string(), "a\nb\nb\na\n");
        // 一致の上に居なければ、置き換えずに移るだけ
        // 置換のあとの走査は、次の一致へ飛ぶ（本番では結果に `jump` が付いて届く）
        finish(&mut app, true);
        app.editor.place_caret(0, 1);
        let _ = app.update(Message::ReplaceOne);
        assert_eq!(
            app.document.text().to_string(),
            "a\nb\nb\na\n",
            "見ていない所を置き換えた"
        );
        assert_eq!(selected_text(&app), Some((6, 7)));
    }
}

#[cfg(test)]
mod settings_search_tests {
    use super::*;

    /// 検索の結果を押すと、その分類を開いて語を消す（v3.5.1）
    #[test]
    fn jumping_from_a_hit_opens_the_page() {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        let _ = app.update(Message::OpenSettings);
        let _ = app.update(Message::SettingsQuery("ミニマップ".to_owned()));
        assert_eq!(app.settings_screen.as_ref().unwrap().query, "ミニマップ");
        let _ = app.update(Message::SettingsJump(settings_view::SettingsPage::Editor));
        let screen = app.settings_screen.as_ref().unwrap();
        assert!(screen.query.is_empty());
        assert_eq!(screen.page, settings_view::SettingsPage::Editor);
    }
}

#[cfg(test)]
mod link_hover_tests {
    use super::*;

    /// リンクに乗ると行き先を出し、離れると消す（v3.5.1）。編集画面では開き方も添える
    #[test]
    fn hovering_a_link_shows_where_it_goes() {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        app.replace_document(
            "[文書](sub/b.md) と [外](https://example.com/x) と [見](#head)
"
            .to_owned(),
            DocumentMeta::untitled(),
        );
        let _ = app.update(Message::Editor(Action::HoverLink(Some((0, 0)))));
        let shown = app.link_hover.clone().expect("出ない");
        assert!(
            shown.contains("sub/b.md（文書を保存すると開けます）"),
            "{shown}"
        );
        assert!(shown.contains("Ctrl + クリック"), "{shown}");
        let _ = app.update(Message::Editor(Action::HoverLink(None)));
        assert!(app.link_hover.is_none());
        // プレビューは見えている文字から拾う
        let _ = app.update(Message::Preview(PreviewAction::LinkHover(Some((
            0,
            "外".to_owned(),
        )))));
        assert_eq!(app.link_hover.as_deref(), Some("https://example.com/x"));
        let _ = app.update(Message::Preview(PreviewAction::LinkHover(Some((
            0,
            "見".to_owned(),
        )))));
        assert_eq!(app.link_hover.as_deref(), Some("#head（この文書の見出し）"));
        // 保存してある文書なら、置き場から解決した絶対パス（無ければそう書く）
        let dir = std::env::temp_dir().join("mdview-link-hover");
        let _ = std::fs::create_dir_all(dir.join("sub"));
        let _ = std::fs::write(dir.join("sub").join("b.md"), "x");
        app.meta.path = Some(dir.join("a.md"));
        let shown = app.describe_target("./sub/b.md");
        assert_eq!(shown, dir.join("sub").join("b.md").display().to_string());
        assert!(app
            .describe_target("none.md")
            .ends_with("（見つかりません）"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod overlay_drag_tests {
    use super::*;

    /// 掴んで動かすと角からのずれが変わり、窓の中に収まる。ダブルクリックで戻る（v3.5.1）
    #[test]
    fn overlays_can_be_dragged() {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        app.window_width = 1000.0;
        app.window_height = 700.0;
        let _ = app.update(Message::OverlayGrab(OverlayKind::Search));
        let _ = app.update(Message::OverlayDrag(iced::Point::new(500.0, 100.0)));
        // 左へ 200・下へ 50
        let _ = app.update(Message::OverlayDrag(iced::Point::new(300.0, 150.0)));
        let _ = app.update(Message::OverlayRelease);
        assert_eq!(app.settings.search_offset, (200.0, 50.0));
        // 離したあとは動かない
        let _ = app.update(Message::OverlayDrag(iced::Point::new(0.0, 0.0)));
        assert_eq!(app.settings.search_offset, (200.0, 50.0));
        // 通知は右下から。上へ動かすとずれが増える。右へ行きすぎても角で止まる
        let _ = app.update(Message::OverlayGrab(OverlayKind::Notice));
        let _ = app.update(Message::OverlayDrag(iced::Point::new(500.0, 500.0)));
        let _ = app.update(Message::OverlayDrag(iced::Point::new(900.0, 400.0)));
        let _ = app.update(Message::OverlayRelease);
        assert_eq!(app.settings.notice_offset, (0.0, 100.0));
        let _ = app.update(Message::OverlayReset(OverlayKind::Search));
        assert_eq!(app.settings.search_offset, (0.0, 0.0));
    }

    /// 窓を縮めても、収まる所まで押し戻す
    #[test]
    fn offsets_stay_inside_the_area() {
        let area = iced::Size::new(600.0, 400.0);
        assert_eq!(
            clamp_search_offset((900.0, 900.0), area, 440.0),
            (148.0, 360.0)
        );
        assert_eq!(clamp_notice_offset((900.0, 900.0), area), (400.0, 360.0));
        assert_eq!(clamp_search_offset((-5.0, -5.0), area, 440.0), (0.0, 0.0));
    }
}

#[cfg(test)]
mod scroll_tests {
    use super::*;

    /// 行数の多い文書を抱えたアプリ。
    fn app_with_lines(count: usize) -> App {
        let mut app = App::new().0;
        let text: String = (1..=count).map(|n| format!("{n} 行目\n")).collect();
        app.replace_document(text, DocumentMeta::untitled());
        app
    }

    /// **ホイールで下まで巻き上げられる**（利用者の指摘。§10.58）。
    ///
    /// キャレットは先頭に居る。毎回キャレットへ寄せていたため、
    /// 巻き上げても引き戻されて下まで行けなかった
    #[test]
    fn the_wheel_can_reach_the_bottom() {
        let mut app = app_with_lines(500);
        assert_eq!(app.editor.top_line, 0);
        assert_eq!(app.editor.cursor_line, 0, "キャレットは先頭に居る");

        // 1 ノッチ 3 行を 300 回
        for _ in 0..300 {
            let _ = app.update(Message::Editor(Action::Scrolled {
                lines: -3.0,
                max_top_line: usize::MAX,
            }));
        }

        // 末尾に改行があるため `len_lines()` は 501 を返す（空の最終行）。
        // 上限を `usize::MAX` で渡しているので、行数の側で止まる
        assert_eq!(
            app.editor.top_line, 500,
            "下まで行けていない（キャレットへ引き戻された）"
        );
        assert_eq!(app.editor.cursor_line, 0, "キャレットは動かない");
    }

    /// **巻き上げは端で止まる。** 行数を超えない
    #[test]
    fn scrolling_stops_at_the_last_line() {
        let mut app = app_with_lines(10);
        for _ in 0..100 {
            let _ = app.update(Message::Editor(Action::Scrolled {
                lines: -3.0,
                max_top_line: usize::MAX,
            }));
        }
        assert_eq!(app.editor.top_line, 10, "末尾の空行まで送れる");
    }

    /// 上へも戻れる。
    #[test]
    fn it_scrolls_back_up() {
        let mut app = app_with_lines(500);
        for _ in 0..50 {
            let _ = app.update(Message::Editor(Action::Scrolled {
                lines: -3.0,
                max_top_line: usize::MAX,
            }));
        }
        assert!(app.editor.top_line > 0);

        for _ in 0..100 {
            let _ = app.update(Message::Editor(Action::Scrolled {
                lines: 3.0,
                max_top_line: usize::MAX,
            }));
        }
        assert_eq!(app.editor.top_line, 0);
    }

    /// **端数を繰り越す。** ゆっくり回しても必ず動く（§10.10）
    #[test]
    fn small_notches_still_move() {
        let mut app = app_with_lines(500);
        for _ in 0..40 {
            let _ = app.update(Message::Editor(Action::Scrolled {
                lines: -0.1,
                max_top_line: usize::MAX,
            }));
        }
        assert!(app.editor.top_line >= 4, "{}", app.editor.top_line);
    }

    /// **つまみで飛ばした先が残る。**
    #[test]
    fn a_jump_from_the_bar_sticks() {
        let mut app = app_with_lines(500);
        let _ = app.update(Message::Editor(Action::ScrollTo { top_line: 300 }));
        assert_eq!(app.editor.top_line, 300);

        // そのあと別の催促が来ても戻らない
        let _ = app.update(Message::BlinkCaret);
        assert_eq!(app.editor.top_line, 300, "引き戻された");
    }
}

#[cfg(test)]
mod sync_tests {
    use super::*;

    /// 分割表示・同期オンのアプリ。
    fn split_app(lines: usize) -> App {
        let mut app = App::new().0;
        let text: String = (1..=lines)
            .map(|n| format!("# 見出し {n}\n\n本文 {n}\n\n"))
            .collect();
        app.replace_document(text, DocumentMeta::untitled());
        app.mode = ViewMode::Split;
        app.settings.scroll_sync = true;
        app
    }

    fn preview_y(app: &App) -> f32 {
        app.preview.anchor.to_doc_y(app.document.heights())
    }

    /// **スクロールバーで動かすとプレビューも付いてくる**（§10.59）。
    ///
    /// つまみは `Action::ScrollTo` を出す。ここに同期が無く、
    /// プレビューが取り残されていた（利用者の指摘）
    #[test]
    fn the_scrollbar_moves_the_preview_too() {
        let mut app = split_app(200);
        let before = preview_y(&app);

        let _ = app.update(Message::Editor(Action::ScrollTo { top_line: 300 }));

        assert_eq!(app.editor.top_line, 300);
        assert!(
            preview_y(&app) > before,
            "プレビューが付いてきていない（{before} のまま）"
        );
    }

    /// **打鍵でキャレットへ戻るときもプレビューが付いてくる**（同上）。
    ///
    /// 上へ外れたぶんは `follow_cursor` が寄せる。ここにも同期が無かった。
    ///
    /// > **矢印キーはこの経路を通らない。** あちらは描画層が
    /// > `Action::ScrollTo` で知らせる（画面の高さが要るため。§10.48）。
    /// > 最初はそちらで試験を書いてしまい、落ちて気づいた
    #[test]
    fn typing_back_at_the_caret_moves_the_preview_too() {
        let mut app = split_app(200);
        // 巻き上げてキャレットから離れる
        let _ = app.update(Message::Editor(Action::ScrollTo { top_line: 300 }));
        let away = preview_y(&app);
        assert!(away > 0.0);

        // キャレット（先頭）で打つ
        let _ = app.update(Message::Editor(Action::Insert("あ".to_owned())));

        assert_eq!(app.editor.top_line, 0, "キャレットへ戻っていない");
        assert!(
            preview_y(&app) < away,
            "プレビューが取り残されている（{} のまま）",
            preview_y(&app)
        );
    }

    /// ホイールでも付いてくる（もともと効いていた経路）。
    #[test]
    fn the_wheel_moves_the_preview_too() {
        let mut app = split_app(200);
        let before = preview_y(&app);
        for _ in 0..30 {
            let _ = app.update(Message::Editor(Action::Scrolled {
                lines: -3.0,
                max_top_line: usize::MAX,
            }));
        }
        assert!(preview_y(&app) > before);
    }

    /// **同期を切っていれば動かさない。** 設定を無視しない
    #[test]
    fn with_sync_off_the_preview_stays() {
        let mut app = split_app(200);
        app.settings.scroll_sync = false;
        let before = preview_y(&app);

        let _ = app.update(Message::Editor(Action::ScrollTo { top_line: 300 }));

        assert_eq!(app.editor.top_line, 300, "エディタは動く");
        assert_eq!(preview_y(&app), before, "プレビューは動かない");
    }

    /// **分割表示でなければ動かさない。**
    #[test]
    fn outside_split_the_preview_stays() {
        let mut app = split_app(200);
        app.mode = ViewMode::Edit;
        let before = preview_y(&app);

        let _ = app.update(Message::Editor(Action::ScrollTo { top_line: 300 }));

        assert_eq!(preview_y(&app), before);
    }
}

#[cfg(test)]
mod browser_wiring_tests {
    use super::*;

    /// **窓を出さずにアプリを組み立てる。**
    ///
    /// `update` は状態を変えるだけなので、窓が無くても確かめられる。
    /// 画面写真で確かめようとすると、何を撮ったのかで判断を誤る
    /// （実際に踏んだ。2026-10-06）
    fn app() -> App {
        App::new().0
    }

    /// 修飾キーの無い打鍵は割り当てず、待ち続ける（R-10）。
    #[test]
    fn a_plain_key_is_not_captured() {
        let mut app = app();
        app.open_settings();
        let _ = app.update(Message::Setting(SettingChange::CaptureKey(
            keymap::Command::Bold,
        )));
        let plain = keymap::Chord::parse("A").expect("読める");
        assert!(!app.capture_key(plain), "修飾キー無しを受けた");
        assert!(
            app.settings_screen
                .as_ref()
                .is_some_and(|screen| screen.capturing.is_some()),
            "待つのをやめた"
        );
        let chord = keymap::Chord::parse("Ctrl+Alt+B").expect("読める");
        assert!(app.capture_key(chord));
        assert_eq!(
            app.settings.keys.get("bold").map(String::as_str),
            Some("Ctrl+Alt+B")
        );
    }

    /// 自前の選択が開き、本文の代わりに出る。
    #[test]
    fn opening_the_browser_puts_it_on_screen() {
        let mut app = app();
        assert!(app.browser.is_none());

        let _ = app.update(Message::OpenBrowser);
        assert!(app.browser.is_some(), "開いていない");
        assert!(app.picking, "ファイル操作が止まっていない");
    }

    /// **取り消すと必ず閉じ、ファイル操作が押せるようになる。**
    ///
    /// 閉じ損ねると `picking` が立ったままになり、以後なにも開けない
    #[test]
    fn cancelling_releases_the_lock() {
        let mut app = app();
        let _ = app.update(Message::OpenBrowser);
        let _ = app.update(Message::BrowserCancel);

        assert!(app.browser.is_none(), "閉じていない");
        assert!(!app.picking, "止めたままになっている");
    }

    /// 選択が上下に動き、**端で止まる**。
    #[test]
    fn the_selection_moves_and_stops() {
        let mut app = app();
        let _ = app.update(Message::OpenBrowser);

        let _ = app.update(Message::BrowserMove(-1));
        assert_eq!(app.browser.as_ref().expect("開いている").selected, 0);

        let _ = app.update(Message::BrowserMove(1));
        let browser = app.browser.as_ref().expect("開いている");
        let expected = if browser.entries.len() > 1 { 1 } else { 0 };
        assert_eq!(browser.selected, expected);
    }

    /// **フォルダを決めると中へ入り、閉じない。**
    #[test]
    fn walking_into_a_directory_keeps_the_browser_open() {
        let root = std::env::temp_dir().join("mdview-wiring-walk");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("inner")).expect("作れない");

        let mut app = app();
        let _ = app.update(Message::OpenBrowser);
        app.browser = Some(browser::Browser::open(Some(root.clone()), Vec::new()));

        let _ = app.update(Message::BrowserActivate);
        let browser = app.browser.as_ref().expect("閉じてしまった");
        assert_eq!(browser.directory, root.join("inner"));

        let _ = app.update(Message::BrowserUp);
        assert_eq!(app.browser.as_ref().expect("開いている").directory, root);

        let _ = app.update(Message::BrowserCancel);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **ファイルを決めると閉じ、その文書が開く。**
    #[test]
    fn choosing_a_file_opens_it() {
        let root = std::env::temp_dir().join("mdview-wiring-open");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("作れない");
        std::fs::write(root.join("えらんだ.md"), "# 選んだ文書\n").expect("書けない");

        let mut app = app();
        let _ = app.update(Message::OpenBrowser);
        app.browser = Some(browser::Browser::open(
            Some(root.clone()),
            vec!["md".to_owned()],
        ));

        let _ = app.update(Message::BrowserActivate);
        assert!(app.browser.is_none(), "閉じていない");
        assert!(!app.picking, "止めたままになっている");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// **打った欄が空なら、選んでいるものを決める。**
    ///
    /// 打っていないのに「見つかりません」と出すのは不親切
    #[test]
    fn an_empty_field_falls_back_to_the_selection() {
        let root = std::env::temp_dir().join("mdview-wiring-empty");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("作れない");
        std::fs::write(root.join("a.md"), "x").expect("書けない");

        let mut app = app();
        let _ = app.update(Message::OpenBrowser);
        app.browser = Some(browser::Browser::open(
            Some(root.clone()),
            vec!["md".to_owned()],
        ));

        let _ = app.update(Message::BrowserSubmit);
        assert!(app.browser.is_none(), "決まっていない");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// 打った名前が見つからないときは**閉じずに理由を出す**。
    #[test]
    fn a_missing_name_keeps_the_browser_open_with_a_reason() {
        let mut app = app();
        let _ = app.update(Message::OpenBrowser);
        let _ = app.update(Message::BrowserTyped("この名前は無い.md".to_owned()));
        let _ = app.update(Message::BrowserSubmit);

        let browser = app.browser.as_ref().expect("閉じてしまった");
        assert!(browser.error.is_some(), "理由が出ていない");

        let _ = app.update(Message::BrowserCancel);
    }

    /// **二重に開かない。** 開いている間にもう一度呼んでも増えない
    #[test]
    fn it_does_not_open_twice() {
        let mut app = app();
        let _ = app.update(Message::OpenBrowser);
        let first = app.browser.as_ref().expect("開いている").directory.clone();

        let _ = app.update(Message::BrowserUp);
        let moved = app.browser.as_ref().expect("開いている").directory.clone();

        let _ = app.update(Message::OpenBrowser);
        assert_eq!(
            app.browser.as_ref().expect("開いている").directory,
            moved,
            "開き直してしまった"
        );
        assert_ne!(first, moved, "そもそも動いていない");

        let _ = app.update(Message::BrowserCancel);
    }
}

#[cfg(test)]
mod zoom_tests {
    use super::*;

    /// **1 段ずつ動く。** 押した回数と見た目が結びつく
    #[test]
    fn it_steps_through_the_list() {
        assert_eq!(next_zoom(1.0, true), 1.1);
        assert_eq!(next_zoom(1.1, true), 1.25);
        assert_eq!(next_zoom(1.0, false), 0.9);
        assert_eq!(next_zoom(0.9, false), 0.75);
    }

    /// **端では止まる。** 押し続けても範囲の外へは出ない
    #[test]
    fn it_stops_at_both_ends() {
        assert_eq!(next_zoom(ZOOM_MAX, true), ZOOM_MAX);
        assert_eq!(next_zoom(ZOOM_MIN, false), ZOOM_MIN);
        assert_eq!(next_zoom(99.0, true), ZOOM_MAX);
        assert_eq!(next_zoom(0.01, false), ZOOM_MIN);
    }

    /// 刻みの間に居ても、次の刻みへ乗る（設定ファイルを手で書いた場合）。
    #[test]
    fn a_value_between_steps_lands_on_one() {
        assert_eq!(next_zoom(1.05, true), 1.1);
        assert_eq!(next_zoom(1.05, false), 1.0);
    }

    /// **推定の寸法も倍率で伸びる**（§4.13）。
    #[test]
    fn the_estimates_follow_the_zoom() {
        let base = crate::layout::Metrics::default();
        let big = crate::layout::Metrics::scaled(2.0);
        assert_eq!(big.line_height, base.line_height * 2.0);
        assert_eq!(big.char_width, base.char_width * 2.0);
        assert_eq!(big.placeholder_height, base.placeholder_height * 2.0);
    }

    /// **設定ファイルが受け付ける範囲と揃っている**（揃えないと戻せない）。
    #[test]
    fn the_range_matches_the_settings_file() {
        assert_eq!(
            crate::io::settings::Settings::from_toml("zoom = 0.5").zoom,
            ZOOM_MIN
        );
        assert_eq!(
            crate::io::settings::Settings::from_toml("zoom = 3.0").zoom,
            ZOOM_MAX
        );
        // 範囲の外は既定値に落ちる
        assert_eq!(
            crate::io::settings::Settings::from_toml("zoom = 3.1").zoom,
            1.0
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **他のアプリからの CRLF をそろえる**（§3.2）。
    #[test]
    fn pasted_newlines_become_lf() {
        assert_eq!(normalize_newlines("a\r\nb\r\nc"), "a\nb\nc");
    }

    /// 古い Mac 由来の CR だけの行末もそろえる。
    #[test]
    fn a_lone_cr_becomes_lf() {
        assert_eq!(normalize_newlines("a\rb"), "a\nb");
    }

    /// **CR が無ければ写さない。** 貼り付けのたびに 10MB を複製しない
    #[test]
    fn text_without_cr_is_untouched() {
        assert_eq!(normalize_newlines("a\nb"), "a\nb");
    }
}

#[cfg(test)]
mod read_only_tests {
    use super::*;

    fn app() -> App {
        App::new().0
    }

    /// **読み取り専用では打っても本文が変わらず、履歴にも積まない**（v2.1.3）。
    #[test]
    fn typing_does_not_change_the_text() {
        let mut app = app();
        // **利用者の設定に左右されない**（題名の書式は変えられる。v2.2.0）
        app.settings.title_format = crate::io::settings::DEFAULT_TITLE_FORMAT.to_owned();
        let before = app.document.text().to_string();
        let _ = app.update(Message::ToggleReadOnly);
        assert!(app.read_only);
        let _ = app.update(Message::Editor(Action::Insert("a".to_owned())));
        assert_eq!(app.document.text().to_string(), before, "本文が変わった");
        assert!(!app.meta.dirty, "未保存になった");
        assert!(app.notice.is_some(), "断ったことを知らせていない");
        assert!(app.title().contains("読み取り専用"), "題名で分からない");
    }

    /// 編集してから読み取り専用にしても、**取り消しで本文と履歴がずれない**。
    ///
    /// 履歴を動かしてから断ると、外したあとの取り消しが当てていない編集を戻して壊れる
    #[test]
    fn undo_is_refused_without_moving_the_history() {
        let mut app = app();
        let _ = app.update(Message::Editor(Action::Insert("x".to_owned())));
        let edited = app.document.text().to_string();
        let _ = app.update(Message::ToggleReadOnly);
        let _ = app.update(Message::Undo);
        assert_eq!(
            app.document.text().to_string(),
            edited,
            "読み取り専用なのに戻した"
        );

        // 外せば、1 回の取り消しで打つ前へ戻る（履歴の位置が動いていない）
        let _ = app.update(Message::ToggleReadOnly);
        let _ = app.update(Message::Undo);
        assert!(
            !app.document.text().to_string().contains('x'),
            "取り消せない"
        );
    }

    /// **元のファイルへ上書きしない。** 名前を付けて保存は止めない
    #[test]
    fn overwriting_the_file_is_refused() {
        let dir = std::env::temp_dir().join(format!("mdview-ro-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("置き場を作れる");
        let path = dir.join("a.md");
        std::fs::write(&path, "# 元のまま\n").expect("書ける");
        let file = crate::io::load(&path).expect("読める");

        let mut app = app();
        app.meta = DocumentMeta::opened(file.path, file.format);
        app.read_only = true;
        let _ = app.save_now(false, SaveAs::Keep);
        assert_eq!(
            std::fs::read_to_string(&path).expect("読める"),
            "# 元のまま\n"
        );
        assert!(app.notice.is_some(), "断ったことを知らせていない");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod goto_tests {
    use super::*;

    fn app_with(lines: usize) -> App {
        let mut app = App::new().0;
        let text: String = (1..=lines)
            .map(|n| {
                format!(
                    "{n} 行目
"
                )
            })
            .collect();
        app.document = Document::from_text(text);
        app
    }

    /// **`-g 120` は 120 行目を先頭に出す**（v2.1.3）。キャレットもそこに置く
    #[test]
    fn goto_puts_the_line_at_the_top() {
        let mut app = app_with(300);
        app.open_at_line(120);
        assert_eq!(app.editor.cursor_line, 119);
        assert_eq!(app.editor.top_line, 119, "120 行目が先頭に来ていない");
    }

    /// 行が足りなければ最終行。**最終行も先頭に出す**（最終行の先まで送れるため）
    #[test]
    fn goto_past_the_end_puts_the_last_line_at_the_top() {
        let mut app = app_with(300);
        app.open_at_line(9_999);
        let last = app.document.text().len_lines() - 1;
        assert_eq!(app.editor.cursor_line, last);
        assert_eq!(app.editor.top_line, last);
    }
}

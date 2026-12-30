//! mdview の土台（v3 R-01）。
//!
//! **UI に依存しない部分**: 文書の保持・解析・レイアウト・編集・出力・図と数式・文字コード・設定・検索・比較。
//! PC 版（iced）とモバイル版（Dioxus）で共有する。窓と GPU の部品は持たず、値の型だけ `iced_core` を使う。
//!
//! 本体からは `crate::parse` などの同じ道筋で使えるよう、本体の根で `use mdview_core::parse;` のように読み直している。

// コードブロックの変数 `{{名前}}`（v5.1.0 R-05）
pub mod code_vars;
// 2 つの文書の差分（v2.3.0 R-02）
pub mod diff;
pub mod document;
// 編集の道具（TeraPad から取り込んだもの）
pub mod edit;
pub mod embed;
// PDF・HTML 出力（§17）
pub mod export;
pub mod io;
pub mod layout;
pub mod marp;
// 機密値のマスク（v5.1.0 R-06）
pub mod mask;
// PDF のページ分割（§5）
pub mod paginate;
pub mod parse;
// プラグインの定義（plugin.json）を読む。コードは動かさない
pub mod plugin;
// 字体・見開きの組み方・字句の色（UI 層から移した継ぎ目。v3 R-01）
pub mod render;
// 文書内検索（§15.5）
pub mod search;
// 別の糸の後始末（落ちた理由を拾う）
pub mod worker;

/// 値の型（色など）。**モバイル版が土台の色を CSS にするため**に出す（v3.1 R-04）
pub use iced;

/// 土台の版数。**本体と同じ値**（本体の試験でそろっているかを見る）
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// 画面・`--version`・実行ファイルのプロパティに出すアプリの名前。
///
/// **組むときの環境変数 `MDVIEW_APP_NAME` で差し替えられる**（別名で組む版のため）。
/// 無ければ `mdview`。設定の置き場（`io::settings`）は名前に依らず同じにする
pub const APP_NAME: &str = match option_env!("MDVIEW_APP_NAME") {
    Some(name) => name,
    None => "mdview",
};

/// 画面・`--version` に出す版数。
///
/// **組むときの環境変数 `MDVIEW_DISPLAY_VERSION` で差し替えられる**（版数に印を足して組む版のため）。
/// 無ければ `VERSION` と同じ。`VERSION`（User-Agent・本体との照合）は差し替えない
pub const DISPLAY_VERSION: &str = match option_env!("MDVIEW_DISPLAY_VERSION") {
    Some(version) => version,
    None => VERSION,
};

/// 実行時に読む環境変数の名前（`<アプリの名前の大文字>_<suffix>`。既定の版なら `MDVIEW_CONFIG_DIR` など）。
///
/// **別名で組んだ版はその名前で読む**（実行ファイルにも子の環境にも mdview の字を残さない）
pub fn env_name(suffix: &str) -> String {
    format!("{}_{suffix}", APP_NAME.to_ascii_uppercase())
}

/// 通信で名乗る名前（`<アプリの名前>/<版数>`）
pub fn user_agent() -> String {
    format!("{APP_NAME}/{VERSION}")
}

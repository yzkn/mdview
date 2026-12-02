//! 出力（§17 / §17A）。
//!
//! **画面と同じレイアウトエンジンを使う。** 別々に組むと見た目が食い違う。

// HTML 出力（§17A）
pub mod html;
// 1 ページ目（題名と目次）
mod front;
pub mod pdf;
// PDF に字を描くときの絵文字（v3 R-19）
pub mod emoji_text;
// 出力範囲（§17.11）
pub mod range;
// Marp の文書をスライドとして（v2.4.0 R-07 7d）
pub mod slides;
// PPTX とその入れ物（v2.4.0 R-07 7e）・1 枚の文字を直せる図形（v2.7.0 R-01）
mod pptx;
mod pptx_slide;
// PPTX に埋め込む字体（使った字だけ。v2.8.0 R-04）
mod font_embed;
mod zip;

/// 出力の試験で使う画像の置き場（`img/sample.png` を置いたフォルダ）。**試験の中で作る**
/// （リポジトリの見本 `samples/` を入れない一式でも、画像を埋め込む試験を流せるように）
#[cfg(test)]
pub(crate) fn test_images() -> &'static std::path::Path {
    static DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!(
            "{}-export-test-images-{}",
            crate::APP_NAME,
            std::process::id()
        ));
        std::fs::create_dir_all(dir.join("img")).expect("試験の画像のフォルダを作れる");
        let mut pixmap = resvg::tiny_skia::Pixmap::new(8, 8).expect("8 × 8 の画素");
        pixmap.fill(resvg::tiny_skia::Color::from_rgba8(0x4a, 0x7f, 0xd6, 0xff));
        std::fs::write(
            dir.join("img").join("sample.png"),
            pixmap.encode_png().expect("PNG にできる"),
        )
        .expect("試験の画像を書ける");
        dir
    })
}

pub use html::export as export_html;
pub use pdf::export as export_pdf;

/// 出力の進み具合を受け取り、取り消しを伝える口（§17.10）。
///
/// **出力側が画面を知らないようにする。** 進捗の出し方や取り消しの押し方は
/// アプリ層の都合であり、PDF の組み立てが知ることではない。
pub trait ExportWatch: Sync {
    /// 総ページ数が決まった
    fn total(&self, _pages: usize) {}
    /// 1 ページ書き終えた
    fn done(&self, _pages: usize) {}
    /// 取り消されたか。**各ページで見る**
    fn cancelled(&self) -> bool {
        false
    }
}

/// 何もしない見張り（試験と、進捗の要らない呼び出し用）。
pub struct Silent;

impl ExportWatch for Silent {}

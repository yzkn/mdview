//! プラグインが描くコードブロック（段 3）。
//!
//! ` ```<言語> ` のブロックを、プラグインのスクリプトが返す SVG で描く。**土台はスクリプトを知らない**:
//! 本体が「描ける言語」と「描く関数」を [`install`] で挿し、ここはそれを呼んで画素にするだけ。
//!
//! - 組み込みの言語（mermaid・math・latex）は上書きできない（本体の検査で捨てる）
//! - 挿し直すたびに**世代**が進む。レイアウトの鍵と描画の鍵に混ぜるので、読み込み直すと描き直す
//! - 描く関数はワーカーの糸から呼ばれる（待ってよい。画面の糸ではない）

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use super::EmbedError;

/// 描く関数（言語・本文 → SVG。失敗なら理由）
pub type Render = dyn Fn(&str, &str) -> Result<String, String> + Send + Sync;

/// 組み込みで描く言語（プラグインでは上書きできない）
pub const BUILTIN: [&str; 3] = ["mermaid", "math", "latex"];

struct Registry {
    languages: Vec<String>,
    render: Option<Arc<Render>>,
}

static REGISTRY: RwLock<Registry> = RwLock::new(Registry {
    languages: Vec::new(),
    render: None,
});

static GENERATION: AtomicU64 = AtomicU64::new(0);

/// 描ける言語と描く関数を挿す（前のものは捨てる）。言語は小文字にそろえる
pub fn install(languages: Vec<String>, render: Arc<Render>) {
    if let Ok(mut registry) = REGISTRY.write() {
        registry.languages = languages
            .into_iter()
            .map(|language| language.trim().to_ascii_lowercase())
            .filter(|language| !BUILTIN.contains(&language.as_str()))
            .collect();
        registry.render = Some(render);
    }
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// 何も描かない状態に戻す
pub fn clear() {
    if let Ok(mut registry) = REGISTRY.write() {
        registry.languages.clear();
        registry.render = None;
    }
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// 挿し直した回数（鍵に混ぜる）
pub fn generation() -> u64 {
    GENERATION.load(Ordering::SeqCst)
}

/// その言語をプラグインが描くか
pub fn handles(language: &str) -> bool {
    let language = language.trim().to_ascii_lowercase();
    REGISTRY
        .read()
        .map(|registry| registry.languages.contains(&language))
        .unwrap_or(false)
}

/// 描く依頼の本文（`<言語>\n<本文>`）
pub fn source_text(language: &str, code: &str) -> String {
    format!("{}\n{code}", language.trim().to_ascii_lowercase())
}

/// 依頼の本文を言語と本文に分ける
pub fn split(text: &str) -> (&str, &str) {
    text.split_once('\n').unwrap_or((text, ""))
}

/// SVG にする
pub fn svg(text: &str) -> Result<String, EmbedError> {
    let (language, code) = split(text);
    let render = REGISTRY
        .read()
        .ok()
        .and_then(|registry| registry.render.clone())
        .ok_or_else(|| {
            EmbedError::Failed("このブロックを描画するプラグインがありません".to_owned())
        })?;
    render(language, code).map_err(EmbedError::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 挿した関数で描き、組み込みの言語は取らない。挿し直すと世代が進む
    ///
    /// **登録は全体で 1 つ**なので、この試験だけで挿して戻す
    #[test]
    fn installed_languages_are_rendered() {
        let before = generation();
        install(
            vec!["ABC".to_owned(), "mermaid".to_owned()],
            Arc::new(|language, code| {
                Ok(format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><!--{language}:{code}--></svg>"#
                ))
            }),
        );
        assert!(generation() > before);
        assert!(handles("abc") && handles(" Abc "));
        assert!(!handles("mermaid"), "組み込みは上書きしない");
        let text = source_text("ABC", "x\ny");
        assert_eq!(split(&text), ("abc", "x\ny"));
        assert!(svg(&text).unwrap().contains("abc:x\ny"));
        clear();
        assert!(!handles("abc"));
        assert!(svg(&text).is_err());
    }
}

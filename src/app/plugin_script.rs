//! プラグインのスクリプト（段 2）。JavaScript を組み込みの処理系（Boa。純 Rust）で動かす。
//!
//! # 動かし方
//!
//! - **専用の糸 1 本で動かす。** 画面の糸では動かさない（重い処理で画面を止めない）。処理系はプラグインごとに 1 つ作り、
//!   読み込んだまま使い回す（`main` を毎回読み直さない）
//! - 操作を押したときの**文書の写し**を渡し、スクリプトが頼んだ変更（`Effect`）を並べて返す。画面の糸が受け取って当てる
//!   （返すまで文書は変えない。変更ごとに「元に戻す」で戻せる。動いている間に文書が変わったら当てない）
//! - 回数の上限（1 つの繰り返しの回数・呼び出しの深さ）を超えたら止める（止まらないスクリプトで糸を塞がない）
//!
//! # スクリプトから使えるもの（API 1）
//!
//! **API の入口の名前はアプリの名前**（`mdview`。別名で組んだ版はその名前。例は `mdview` で書く）。
//!
//! ```js
//! mdview.commands.register("example.count", () => {
//!   const text = mdview.document.getText();          // 許可: document.read
//!   mdview.ui.notify(`${text.length} 文字`);
//! });
//! mdview.commands.register("example.upper", () => {
//!   const sel = mdview.document.getSelection();      // 許可: document.read
//!   mdview.document.replaceSelection(sel.toUpperCase()); // 許可: document.write
//! });
//! ```
//!
//! - `mdview.document`: `getText()`・`getSelection()`・`getPath()`（読む。`document.read`）、
//!   `replaceSelection(text)`・`insert(text)`・`setText(text)`（変える。`document.write`）
//! - `mdview.ui.notify(text)`: 知らせに出す（許可は要らない）
//! - `mdview.ui.showPanel({ title, items })`: 本文の上にパネルを出す（段 3。`items` は
//!   `{ type: "text", text }`・`{ type: "button", label, command }`・`{ type: "separator" }`。ボタンは同じプラグインの操作を動かす）
//! - `mdview.app`: `name`・`version`・`apiVersion`
//! - `mdview.preview.registerCodeBlock(language, (code) => svg)`: ` ```<language> ` のブロックを SVG で描く
//!   （段 3。`plugin.json` の `contributes.codeBlocks` に言語を書く。描く関数は文書に触れない）
//! - `mdview.document.getCaret()`: キャレットの位置 `{ line, column }`（1 始まり。`document.read`。API 2）
//! - `mdview.editor.revealLine(line, column?, length?)`: その行へ移る（変更を当てた後。API 2）
//! - `mdview.ui.showForm({ title, description, fields, submit, command })`: 入力フォームを出す。決めたら `command` の関数に値を渡す（API 2）
//! - `mdview.settings.get(key)` / `all()`: `contributes.settings` の値（API 2）
//! - **`host`** は `mdview` と同じもの（API 2）。アプリの名前によらずに書ける
//! - `console.log` / `warn` / `error`: プラグインのログ（「プラグイン › ログを見る」）
//! - 関数は `async` でもよい（`await` できるのは Promise だけ。タイマーやネットワークは無い）
//!
//! **ファイル・ネットワーク・外部のプログラムには触れない**（そういう口を処理系に入れていない）。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc;

use boa_engine::{js_string, Context, JsNativeError, JsResult, JsValue, NativeFunction, Source};

/// 読む許可の名前
pub const READ: &str = "document.read";
/// 変える許可の名前
pub const WRITE: &str = "document.write";

/// 1 つの繰り返しの回数の上限（超えたら止める）
const LOOP_LIMIT: u64 = if cfg!(test) { 100_000 } else { 50_000_000 };
/// 呼び出しの深さの上限
const RECURSION_LIMIT: usize = 400;
/// ログに残す行数（プラグインごと）
pub const LOG_MAX: usize = 200;
/// ログ 1 行の長さの上限（字数）
const LOG_LINE_MAX: usize = 2000;

/// 操作を押したときの文書の写し
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub text: String,
    pub selection: String,
    pub path: Option<String>,
    /// キャレットの行と桁（1 始まり。桁は UTF-16 の単位で、JavaScript の文字列の位置 + 1）
    pub line: usize,
    pub column: usize,
}

/// 移る先（1 始まり。桁と長さは UTF-16 の単位）
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reveal {
    pub line: usize,
    pub column: Option<usize>,
    /// 0 でなければ、その長さを選ぶ
    pub length: usize,
    /// ほかのファイルなら道筋（絶対。別の窓で開く）
    pub path: Option<String>,
}

impl Reveal {
    /// `{ line, column?, length?, path? }` を読む。行が無ければ `None`
    pub fn read(value: &serde_json::Value) -> Option<Self> {
        let number = |key: &str| {
            value[key]
                .as_f64()
                .filter(|n| *n >= 1.0)
                .map(|n| n as usize)
        };
        Some(Self {
            line: number("line")?,
            column: number("column"),
            length: number("length").unwrap_or(0),
            path: value["path"]
                .as_str()
                .filter(|path| !path.is_empty())
                .map(str::to_owned),
        })
    }
}

/// スクリプトが頼んだ変更
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// 選んでいる所を置き換え、**置き換えた所を選んだままにする**（選んでいなければキャレットの所に入れる）
    ReplaceSelection(String),
    /// キャレットの所に入れる（選んでいればそこを置き換える）。**入れた後は選ばない**（打ったのと同じ）
    Insert(String),
    /// 文書全体を置き換える
    SetText(String),
    /// 知らせに出す
    Notify(String),
    /// パネルを出す（中身は JSON。画面の糸で読む）
    Panel(String),
    /// 入力フォームを出す（同上）
    Form(String),
    /// その行へ移る
    Reveal(Reveal),
}

/// 動かした結果
#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub effects: Vec<Effect>,
    pub logs: Vec<String>,
    /// 失敗したら理由
    pub error: Option<String>,
    /// 返した値（コードブロックを描いたときの SVG）
    pub value: Option<String>,
}

/// すること
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Work {
    /// 操作を動かす（`mdview.commands.register` の id）
    Command(String),
    /// コードブロックを描く（`mdview.preview.registerCodeBlock` の言語）
    Render { language: String, code: String },
}

/// 結果の返し先（画面の糸は Promise で待ち、描画のワーカーは糸を止めて待つ）
pub type Reply = Box<dyn FnOnce(Outcome) + Send>;

/// 動かす頼み
pub struct Job {
    /// 処理系を使い回す鍵（`<id>@<指紋>`。中身が変われば別の鍵）
    pub key: String,
    /// `main` の中身（許可を聞いたときに読んだもの。**後から差し替えられても、許したものを動かす**）
    pub source: String,
    /// エラーに出す名前
    pub file_name: String,
    pub permissions: Vec<String>,
    pub work: Work,
    pub snapshot: Snapshot,
    /// 操作に渡す値（フォームの値・ボタンの `args`。JSON の字）
    pub args: Option<String>,
    /// プラグインの設定（JSON の字）
    pub settings: String,
    /// 別のプロセスで動かすなら起こし方（段 4。`source` は使わない）
    pub process: Option<super::plugin_process::ProcessSpec>,
    pub reply: Reply,
}

/// スクリプトを動かす糸への口（写して渡せる。描画のワーカーにも渡す）
#[derive(Debug, Clone)]
pub struct Host {
    jobs: mpsc::Sender<Job>,
}

impl Host {
    /// 糸を起こす
    pub fn start() -> std::io::Result<Self> {
        let (jobs, inbox) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("plugin-script".to_owned())
            // 処理系は深い再帰を使う（既定の 2 MB では足りないことがある）
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let mut contexts: HashMap<String, Context> = HashMap::new();
                let mut processes = HashMap::new();
                for job in inbox {
                    let outcome = match &job.process {
                        Some(spec) => super::plugin_process::run(&mut processes, &job, spec),
                        None => run(&mut contexts, &job),
                    };
                    (job.reply)(outcome);
                }
            })?;
        Ok(Self { jobs })
    }

    /// 頼む。**糸が止まっていたら失敗の結果を返す**
    pub fn submit(&self, job: Job) -> Result<(), String> {
        self.jobs
            .send(job)
            .map_err(|_| "スクリプトを実行するスレッドが停止しています".to_owned())
    }
}

/// 動かしている最中の状態（処理系の口から見る）
#[derive(Default)]
struct Call {
    permissions: Vec<String>,
    settings: String,
    /// 操作の中か（読み込み中は文書を触らせない）
    snapshot: Option<Snapshot>,
    effects: Vec<Effect>,
    logs: Vec<String>,
    /// 終わったか（`Ok` / 失敗の理由）
    finished: Option<Result<(), String>>,
    /// 返した値
    value: Option<String>,
}

thread_local! {
    static CALL: RefCell<Call> = RefCell::new(Call::default());
}

/// 処理系の前置き。API の入口（アプリの名前）と `console` を作る（**許可の検査は Rust の側で行う**ので、書き換えられても破れない）
const PRELUDE: &str = r#"
(() => {
  const host = globalThis.__plugin_host;
  delete globalThis.__plugin_host;
  const __API__ = __API_KEY__;
  const handlers = new Map();
  const renderers = new Map();
  const text = (value) => (typeof value === "string" ? value : String(value));
  const describe = (error) => {
    if (error && typeof error === "object" && "message" in error) {
      return (error.name ? error.name + ": " : "") + error.message;
    }
    return text(error);
  };
  const line = (args) => args.map((a) => (typeof a === "string" ? a : (() => {
    try { return JSON.stringify(a); } catch (_) { return String(a); }
  })())).join(" ");
  globalThis.console = Object.freeze({
    log: (...args) => { host("log", line(args)); },
    info: (...args) => { host("log", line(args)); },
    warn: (...args) => { host("log", "[warn] " + line(args)); },
    error: (...args) => { host("log", "[error] " + line(args)); },
  });
  const api = Object.freeze({
    app: Object.freeze({ name: __APP_NAME__, version: __APP_VERSION__, apiVersion: __API_VERSION__ }),
    commands: Object.freeze({
      register(id, fn) {
        if (typeof fn !== "function") throw new TypeError(__API__ + ".commands.register の 2 つ目は関数です");
        handlers.set(text(id), fn);
      },
    }),
    document: Object.freeze({
      getText: () => host("getText", ""),
      getSelection: () => host("getSelection", ""),
      getPath: () => host("getPath", ""),
      getCaret: () => JSON.parse(host("getCaret", "")),
      replaceSelection: (value) => { host("replaceSelection", text(value)); },
      insert: (value) => { host("insert", text(value)); },
      setText: (value) => { host("setText", text(value)); },
    }),
    ui: Object.freeze({
      notify: (value) => { host("notify", text(value)); },
      showPanel: (spec) => { host("panel", JSON.stringify(spec === undefined ? null : spec)); },
      showForm: (spec) => { host("form", JSON.stringify(spec === undefined ? null : spec)); },
    }),
    editor: Object.freeze({
      revealLine: (line, column, length) => { host("reveal", JSON.stringify({ line, column, length })); },
    }),
    settings: Object.freeze({
      get: (key) => JSON.parse(host("settings", ""))[text(key)],
      all: () => JSON.parse(host("settings", "")),
    }),
    preview: Object.freeze({
      registerCodeBlock(language, fn) {
        if (typeof fn !== "function") throw new TypeError(__API__ + ".preview.registerCodeBlock の 2 つ目は関数です");
        renderers.set(text(language).trim().toLowerCase(), fn);
      },
    }),
  });
  globalThis[__API_KEY__] = api;
  globalThis.host = api;
  const settle = (result, keep) => {
    if (result && typeof result.then === "function") {
      result.then((value) => { if (keep) host("value", text(value)); host("done", ""); },
                  (error) => host("fail", describe(error)));
    } else {
      if (keep) host("value", text(result));
      host("done", "");
    }
  };
  globalThis.__plugin_render = (language, code) => {
    const fn = renderers.get(language);
    if (!fn) {
      host("fail", "言語 " + language + " を描く関数がありません（" + __API__ + ".preview.registerCodeBlock で登録します）");
      return;
    }
    let result;
    try {
      result = fn(code);
    } catch (error) {
      host("fail", describe(error));
      return;
    }
    settle(result, true);
  };
  globalThis.__plugin_run = (id, args) => {
    const fn = handlers.get(id);
    if (!fn) {
      host("fail", "操作 " + id + " を受け持つ関数がありません（" + __API__ + ".commands.register で登録します）");
      return;
    }
    let result;
    try {
      result = fn(args);
    } catch (error) {
      host("fail", describe(error));
      return;
    }
    settle(result, false);
  };
})();
"#;

/// 処理系の口（`__plugin_host(op, arg)`）
fn host_call(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let arg = |index: usize, context: &mut Context| -> JsResult<String> {
        Ok(args
            .get(index)
            .cloned()
            .unwrap_or_default()
            .to_string(context)?
            .to_std_string_escaped())
    };
    let op = arg(0, context)?;
    let value = arg(1, context)?;
    let refuse = |message: String| -> JsResult<JsValue> {
        Err(JsNativeError::typ().with_message(message).into())
    };
    CALL.with(|call| {
        let mut call = call.borrow_mut();
        let need = |call: &Call, permission: &str| -> Result<(), String> {
            if call.snapshot.is_none() {
                return Err("文書は操作の中でだけ使えます（読み込みの最中は使えません）".to_owned());
            }
            if !call.permissions.iter().any(|p| p == permission) {
                return Err(format!(
                    "許可がありません（plugin.json の permissions に \"{permission}\" を書きます）"
                ));
            }
            Ok(())
        };
        match op.as_str() {
            "log" => {
                if call.logs.len() < LOG_MAX {
                    call.logs.push(value.chars().take(LOG_LINE_MAX).collect());
                }
                Ok(JsValue::undefined())
            }
            "notify" => {
                call.effects.push(Effect::Notify(value));
                Ok(JsValue::undefined())
            }
            "panel" => {
                if call.snapshot.is_none() {
                    return refuse("パネルは操作の中でだけ表示できます".to_owned());
                }
                call.effects.push(Effect::Panel(value));
                Ok(JsValue::undefined())
            }
            "form" => {
                if call.snapshot.is_none() {
                    return refuse("フォームは操作の中でだけ表示できます".to_owned());
                }
                call.effects.push(Effect::Form(value));
                Ok(JsValue::undefined())
            }
            "reveal" => {
                let reveal = serde_json::from_str(&value)
                    .ok()
                    .and_then(|value| Reveal::read(&value));
                let Some(reveal) = reveal else {
                    return refuse("revealLine には 1 以上の行番号を渡します".to_owned());
                };
                call.effects.push(Effect::Reveal(reveal));
                Ok(JsValue::undefined())
            }
            "settings" => Ok(JsValue::from(js_string!(if call.settings.is_empty() {
                "{}"
            } else {
                call.settings.as_str()
            }))),
            "getText" | "getSelection" | "getPath" | "getCaret" => {
                if let Err(message) = need(&call, READ) {
                    return refuse(message);
                }
                let snapshot = call.snapshot.as_ref().expect("上で見た");
                Ok(match op.as_str() {
                    "getText" => JsValue::from(js_string!(snapshot.text.as_str())),
                    "getSelection" => JsValue::from(js_string!(snapshot.selection.as_str())),
                    "getCaret" => JsValue::from(js_string!(format!(
                        r#"{{"line":{},"column":{}}}"#,
                        snapshot.line, snapshot.column
                    )
                    .as_str())),
                    _ => snapshot
                        .path
                        .as_deref()
                        .map_or(JsValue::null(), |path| JsValue::from(js_string!(path))),
                })
            }
            "replaceSelection" | "insert" | "setText" => {
                if let Err(message) = need(&call, WRITE) {
                    return refuse(message);
                }
                call.effects.push(match op.as_str() {
                    "setText" => Effect::SetText(value),
                    "insert" => Effect::Insert(value),
                    _ => Effect::ReplaceSelection(value),
                });
                Ok(JsValue::undefined())
            }
            "value" => {
                call.value = Some(value);
                Ok(JsValue::undefined())
            }
            "done" => {
                call.finished.get_or_insert(Ok(()));
                Ok(JsValue::undefined())
            }
            "fail" => {
                call.finished.get_or_insert(Err(value));
                Ok(JsValue::undefined())
            }
            other => refuse(format!("知らない操作です: {other}")),
        }
    })
}

/// 処理系を作って `main` を読む
fn load(job: &Job) -> Result<Context, String> {
    let mut context = Context::default();
    context
        .runtime_limits_mut()
        .set_loop_iteration_limit(LOOP_LIMIT);
    context
        .runtime_limits_mut()
        .set_recursion_limit(RECURSION_LIMIT);
    let fail = |error: boa_engine::JsError| error.to_string();
    context
        .register_global_callable(
            js_string!("__plugin_host"),
            2,
            NativeFunction::from_fn_ptr(host_call),
        )
        .map_err(fail)?;
    let prelude = PRELUDE
        .replace(
            "__API_KEY__",
            &serde_json::to_string(mdview_core::APP_NAME).unwrap_or_default(),
        )
        .replace(
            "__APP_NAME__",
            &serde_json::to_string(mdview_core::APP_NAME).unwrap_or_default(),
        )
        .replace(
            "__API_VERSION__",
            &mdview_core::plugin::API_VERSION.to_string(),
        )
        .replace(
            "__APP_VERSION__",
            &serde_json::to_string(mdview_core::DISPLAY_VERSION).unwrap_or_default(),
        );
    context.eval(Source::from_bytes(&prelude)).map_err(fail)?;
    context
        .eval(Source::from_bytes(&job.source).with_path(std::path::Path::new(&job.file_name)))
        .map_err(|error| format!("{} を読み込めません: {error}", job.file_name))?;
    context.run_jobs().map_err(fail)?;
    Ok(context)
}

/// 頼みを 1 つ動かす
fn run(contexts: &mut HashMap<String, Context>, job: &Job) -> Outcome {
    // 読み込み（文書は触らせない）。ログは結果に入れる
    CALL.with(|call| {
        *call.borrow_mut() = Call {
            permissions: job.permissions.clone(),
            settings: job.settings.clone(),
            ..Call::default()
        }
    });
    if !contexts.contains_key(&job.key) {
        // 同じプラグインの古い版の処理系は捨てる
        let prefix = job.key.split('@').next().unwrap_or_default().to_owned();
        contexts.retain(|key, _| key.split('@').next() != Some(prefix.as_str()));
        match load(job) {
            Ok(context) => {
                contexts.insert(job.key.clone(), context);
            }
            Err(error) => {
                let logs = CALL.with(|call| std::mem::take(&mut call.borrow_mut().logs));
                return Outcome {
                    logs,
                    error: Some(error),
                    ..Outcome::default()
                };
            }
        }
    }
    let context = contexts.get_mut(&job.key).expect("上で入れた");
    let json = |value: &str| serde_json::to_string(value).unwrap_or_default();
    let invoke = match &job.work {
        Work::Command(id) => format!(
            "__plugin_run({}, {})",
            json(id),
            // **JSON の字をそのまま式にする**（画面の側が作ったもの。無ければ undefined）
            job.args.as_deref().unwrap_or("undefined")
        ),
        Work::Render { language, code } => {
            format!("__plugin_render({}, {})", json(language), json(code))
        }
    };
    CALL.with(|call| {
        let mut call = call.borrow_mut();
        // **描くときは文書を触らせない**（描く関数は本文だけから描く）
        call.snapshot = match job.work {
            Work::Command(_) => Some(job.snapshot.clone()),
            Work::Render { .. } => None,
        };
        call.effects.clear();
        call.finished = None;
        call.value = None;
    });
    let evaluated = context
        .eval(Source::from_bytes(&invoke))
        .and_then(|_| context.run_jobs());
    let call = CALL.with(|call| std::mem::take(&mut *call.borrow_mut()));
    let error = match (evaluated, call.finished) {
        (Err(error), _) => Some(error.to_string()),
        (Ok(()), Some(Err(reason))) => Some(reason),
        (Ok(()), Some(Ok(()))) => None,
        (Ok(()), None) => {
            Some("非同期の処理が終わりませんでした（待っている Promise が解決しません）".to_owned())
        }
    };
    // **失敗したら変更は当てない**（途中まで当てると、どこまで変わったか分からない。知らせだけは出す）
    let effects = if error.is_some() {
        call.effects
            .into_iter()
            .filter(|effect| matches!(effect, Effect::Notify(_)))
            .collect()
    } else {
        call.effects
    };
    Outcome {
        value: if error.is_none() { call.value } else { None },
        effects,
        logs: call.logs,
        error,
    }
}

/// スクリプトと許可の指紋（FNV-1a 64 ビット。中身が変わったかを見分けるためのもの）
/// 試験のスクリプトに書いた API の入口 `mdview.` を、このアプリの名前に読み替える（別名で組んだ版でも同じ試験を流す）
#[cfg(test)]
pub(crate) fn for_this_app(source: &str) -> String {
    source.replace("mdview.", &format!("{}.", mdview_core::APP_NAME))
}

pub fn fingerprint(source: &[u8], permissions: &[String]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    feed(source);
    let mut sorted: Vec<&String> = permissions.iter().collect();
    sorted.sort();
    for permission in sorted {
        feed(b"\0");
        feed(permission.as_bytes());
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::channel::oneshot;

    fn job(source: &str, command: &str, permissions: &[&str], snapshot: Snapshot) -> Outcome {
        submit(
            source,
            Work::Command(command.to_owned()),
            permissions,
            snapshot,
        )
    }

    fn submit(source: &str, work: Work, permissions: &[&str], snapshot: Snapshot) -> Outcome {
        let source = &for_this_app(source);
        let host = Host::start().unwrap();
        let (reply, answer) = oneshot::channel();
        host.submit(Job {
            key: format!("t@{}", fingerprint(source.as_bytes(), &[])),
            source: source.to_owned(),
            file_name: "main.js".to_owned(),
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            work,
            snapshot,
            args: Some(r#"{"n":2}"#.to_owned()),
            settings: r#"{"max":80}"#.to_owned(),
            process: None,
            reply: Box::new(move |outcome| {
                let _ = reply.send(outcome);
            }),
        })
        .unwrap();
        iced::futures::executor::block_on(answer).unwrap()
    }

    /// コードブロックを描く関数は SVG を返し、文書には触れない
    #[test]
    fn code_blocks_return_svg() {
        let source = r#"
            mdview.preview.registerCodeBlock("ABC", (code) => "<svg>" + code + "</svg>");
            mdview.preview.registerCodeBlock("later", async (code) => "<svg/>");
            mdview.preview.registerCodeBlock("peek", () => mdview.document.getText());
        "#;
        let render = |language: &str| {
            submit(
                source,
                Work::Render {
                    language: language.to_owned(),
                    code: "x".to_owned(),
                },
                &[READ],
                Snapshot::default(),
            )
        };
        assert_eq!(render("abc").value.as_deref(), Some("<svg>x</svg>"));
        assert_eq!(render("later").value.as_deref(), Some("<svg/>"));
        let peek = render("peek");
        assert!(peek.value.is_none() && peek.error.unwrap().contains("操作の中"));
        assert!(render("none").error.unwrap().contains("registerCodeBlock"));
    }

    fn snapshot(text: &str, selection: &str) -> Snapshot {
        Snapshot {
            text: text.to_owned(),
            selection: selection.to_owned(),
            line: 3,
            column: 5,
            ..Snapshot::default()
        }
    }

    /// 読んで変えた分が、変更として並んで返る
    #[test]
    fn a_command_reads_and_writes() {
        let source = r#"
            console.log("loaded");
            mdview.commands.register("up", () => {
              const sel = mdview.document.getSelection();
              mdview.document.replaceSelection(sel.toUpperCase());
              mdview.ui.notify(mdview.document.getText().length + " 字");
            });
        "#;
        let out = job(source, "up", &[READ, WRITE], snapshot("abc def", "abc"));
        assert_eq!(out.error, None);
        assert_eq!(
            out.effects,
            vec![
                Effect::ReplaceSelection("ABC".to_owned()),
                Effect::Notify("7 字".to_owned())
            ]
        );
        assert_eq!(out.logs, vec!["loaded".to_owned()]);
    }

    /// API 2: 値・設定・キャレットが読め、行への移動とフォームが頼める。`host` はアプリの名前の入口と同じもの
    #[test]
    fn api_2_is_available() {
        let source = r#"
            mdview.commands.register("a", (args) => {
              const at = host.document.getCaret();
              host.editor.revealLine(at.line + args.n, 1, 4);
              host.ui.showForm({ command: "a", fields: [] });
              host.ui.notify(`${host.settings.get("max")} ${globalThis[host.app.name] === host} ${host.app.apiVersion}`);
            });
            mdview.commands.register("bad", () => host.editor.revealLine(0));
        "#;
        let out = job(source, "a", &[READ], snapshot("", ""));
        assert_eq!(out.error, None);
        assert_eq!(
            out.effects,
            vec![
                Effect::Reveal(Reveal {
                    line: 5,
                    column: Some(1),
                    length: 4,
                    path: None
                }),
                Effect::Form(r#"{"command":"a","fields":[]}"#.to_owned()),
                Effect::Notify("80 true 2".to_owned()),
            ]
        );
        assert!(job(source, "bad", &[], Snapshot::default())
            .error
            .unwrap()
            .contains("行番号"));
    }

    /// 許可の無い読み書きは例外になり、変更は当てない
    #[test]
    fn permissions_are_enforced() {
        let source = r#"
            mdview.commands.register("w", () => { mdview.ui.notify("x"); mdview.document.setText("y"); });
            mdview.commands.register("r", () => mdview.document.getText());
        "#;
        let out = job(source, "w", &[READ], Snapshot::default());
        assert!(out.error.as_deref().unwrap().contains("document.write"));
        assert_eq!(
            out.effects,
            vec![Effect::Notify("x".to_owned())],
            "知らせだけ残す"
        );
        let out = job(source, "r", &[], Snapshot::default());
        assert!(out.error.as_deref().unwrap().contains("document.read"));
    }

    /// async の関数も待つ。投げた例外・登録の無い操作・書き損じは理由になる
    #[test]
    fn async_and_errors() {
        let source = r#"
            mdview.commands.register("a", async () => { await Promise.resolve(); mdview.document.insert("!"); });
            mdview.commands.register("t", () => { throw new Error("だめ"); });
            mdview.commands.register("p", () => new Promise(() => {}));
        "#;
        let out = job(source, "a", &[WRITE], Snapshot::default());
        assert_eq!(out.error, None);
        assert_eq!(out.effects, vec![Effect::Insert("!".to_owned())]);
        assert_eq!(
            job(source, "t", &[], Snapshot::default()).error.as_deref(),
            Some("Error: だめ")
        );
        assert!(job(source, "none", &[], Snapshot::default())
            .error
            .unwrap()
            .contains("register"));
        assert!(job(source, "p", &[], Snapshot::default())
            .error
            .unwrap()
            .contains("Promise"));
        assert!(job("this is not js", "x", &[], Snapshot::default())
            .error
            .unwrap()
            .contains("main.js"));
    }

    /// 止まらない繰り返しは上限で止まる（糸は塞がない）
    #[test]
    fn endless_loops_stop() {
        let source = r#"mdview.commands.register("loop", () => { for (;;) {} });"#;
        let out = job(source, "loop", &[], Snapshot::default());
        assert!(out.error.is_some());
    }

    /// 読み込みの最中は文書を触れない。指紋は許可でも変わる
    #[test]
    fn the_document_is_only_for_commands() {
        let out = job(
            "mdview.document.getText();",
            "x",
            &[READ],
            Snapshot::default(),
        );
        assert!(out.error.unwrap().contains("操作の中"));
        assert_ne!(
            fingerprint(b"a", &[READ.to_owned()]),
            fingerprint(b"a", &[WRITE.to_owned()])
        );
        assert_eq!(
            fingerprint(b"a", &[READ.to_owned(), WRITE.to_owned()]),
            fingerprint(b"a", &[WRITE.to_owned(), READ.to_owned()])
        );
    }
}

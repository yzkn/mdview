//! 別のプロセスで動くプラグイン（段 4）。C#・Python など、好きな言語で書いたプログラムを起こす。
//!
//! # やりとり（1 行 1 件の JSON。標準入出力。文字は UTF-8）
//!
//! アプリ → プラグイン（頼み）:
//!
//! ```json
//! {"id":1,"method":"run","params":{"command":"example.upper","document":{"text":"…","selection":"…","path":null,"caret":{"line":1,"column":1}},"args":null,"settings":{}}}
//! {"id":2,"method":"render","params":{"language":"abc","code":"…","settings":{}}}
//! ```
//!
//! `document` は許可 `document.read` があるときだけ付く（無ければ `null`）。
//!
//! プラグイン → アプリ（答え。`id` を合わせる。答える前に `log` を何件出してもよい）:
//!
//! ```json
//! {"method":"log","params":{"text":"…"}}
//! {"id":1,"result":{"effects":[{"type":"replaceSelection","text":"…"},{"type":"notify","text":"…"}]}}
//! {"id":2,"result":{"svg":"<svg …>"}}
//! {"id":1,"error":"理由"}
//! ```
//!
//! `effects` の種類は `replaceSelection`・`setText`（許可 `document.write`）・`notify`・`panel`（`{"type":"panel","panel":{…}}`）・
//! `form`（`{"type":"form","form":{…}}`）・`reveal`（`{"type":"reveal","line":1}`）。
//!
//! # 動かし方
//!
//! - **初めて頼むときに起こし、起こしたまま使い回す**（C# の `dotnet run` は起こすのに数秒かかる）。作業フォルダはプラグインのフォルダ
//! - 答えが来なければ打ち切り、プロセスを終わらせる（次に頼むときに起こし直す）
//! - 標準エラー出力はログに入れる
//! - Windows ではコンソールの窓を出さない

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::plugin_script::{Effect, Job, Outcome, Reveal, Work, LOG_MAX, READ, WRITE};

/// 操作の答えを待つ長さ
const RUN_TIMEOUT: Duration = Duration::from_secs(30);
/// 描く答えを待つ長さ（描画のワーカーは 10 秒で諦めるので、その前に）
const RENDER_TIMEOUT: Duration = Duration::from_secs(9);

/// 起こし方
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessSpec {
    /// 起こすプログラム（フォルダの中のファイルの道筋か、PATH の名前）
    pub program: String,
    pub args: Vec<String>,
    /// 作業フォルダ（プラグインのフォルダ）
    pub dir: PathBuf,
}

impl ProcessSpec {
    /// 画面に出す形（`dotnet run main.cs`）
    pub fn label(&self) -> String {
        std::iter::once(self.program.as_str())
            .chain(self.args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// 起こしてあるプロセス
pub struct Running {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    errors: Arc<Mutex<Vec<String>>>,
    next_id: u64,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// プログラムを 1 つ起こす
fn launch(program: &str, spec: &ProcessSpec) -> std::io::Result<std::process::Child> {
    let mut command = Command::new(program);
    command
        .args(&spec.args)
        .current_dir(&spec.dir)
        .env(
            mdview_core::env_name("PLUGIN_API"),
            mdview_core::plugin::API_VERSION.to_string(),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW（コンソールの窓を出さない）
        command.creation_flags(0x0800_0000);
    }
    command.spawn()
}

/// 起こす
fn spawn(spec: &ProcessSpec) -> Result<Running, String> {
    // **Windows のほかでは `python` が無く `python3` だけのことが多い**ので、無ければそちらで起こす
    let names: &[&str] = match spec.program.as_str() {
        "python" if !cfg!(windows) => &["python", "python3"],
        name => &[name],
    };
    let mut found = Err(format!("「{}」を起動できません", spec.label()));
    for name in names {
        match launch(name, spec) {
            Ok(child) => {
                found = Ok(child);
                break;
            }
            Err(error) => {
                found = Err(format!("「{}」を起動できません（{error}）", spec.label()));
                if error.kind() != std::io::ErrorKind::NotFound {
                    break;
                }
            }
        }
    }
    let mut child = found?;
    let stdin = child.stdin.take().ok_or("標準入力を開けません")?;
    let stdout = child.stdout.take().ok_or("標準出力を開けません")?;
    let stderr = child.stderr.take().ok_or("標準エラー出力を開けません")?;
    let (sender, lines) = mpsc::channel();
    std::thread::Builder::new()
        .name("plugin-process-out".to_owned())
        .spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if sender.send(line).is_err() {
                    break;
                }
            }
        })
        .map_err(|error| error.to_string())?;
    let errors = Arc::new(Mutex::new(Vec::new()));
    let sink = errors.clone();
    std::thread::Builder::new()
        .name("plugin-process-err".to_owned())
        .spawn(move || {
            for line in BufReader::new(stderr).lines() {
                let Ok(line) = line else { break };
                if let Ok(mut sink) = sink.lock() {
                    if sink.len() < LOG_MAX {
                        sink.push(format!("[stderr] {line}"));
                    }
                }
            }
        })
        .map_err(|error| error.to_string())?;
    Ok(Running {
        child,
        stdin,
        lines,
        errors,
        next_id: 1,
    })
}

/// 頼みを 1 つ動かす（プロセスは `processes` に置いたまま使い回す）
pub fn run(processes: &mut HashMap<String, Running>, job: &Job, spec: &ProcessSpec) -> Outcome {
    if !processes.contains_key(&job.key) {
        // 同じプラグインの古い起こし方のものは終わらせる
        let prefix = job.key.split('@').next().unwrap_or_default().to_owned();
        processes.retain(|key, _| key.split('@').next() != Some(prefix.as_str()));
        match spawn(spec) {
            Ok(running) => {
                processes.insert(job.key.clone(), running);
            }
            Err(error) => {
                return Outcome {
                    error: Some(error),
                    ..Outcome::default()
                }
            }
        }
    }
    let running = processes.get_mut(&job.key).expect("上で入れた");
    let mut logs = Vec::new();
    let result = exchange(running, job, &mut logs);
    if let Ok(mut errors) = running.errors.lock() {
        logs.append(&mut errors);
    }
    match result {
        Ok(value) => interpret(job, value, logs),
        Err(error) => {
            // **答えが来なかったものは終わらせる**（次に頼むときに起こし直す）
            processes.remove(&job.key);
            Outcome {
                logs,
                error: Some(error),
                ..Outcome::default()
            }
        }
    }
}

/// 頼みを書き、答えを待つ。`Ok` は `result`（`error` なら `Err` ではなく `Ok(Err)` 相当で返す）
fn exchange(
    running: &mut Running,
    job: &Job,
    logs: &mut Vec<String>,
) -> Result<Result<Value, String>, String> {
    let id = running.next_id;
    running.next_id += 1;
    let settings: Value = serde_json::from_str(&job.settings).unwrap_or_else(|_| json!({}));
    let args: Value = job
        .args
        .as_deref()
        .and_then(|args| serde_json::from_str(args).ok())
        .unwrap_or(Value::Null);
    let (request, timeout) = match &job.work {
        Work::Command(command) => {
            let document = if job.permissions.iter().any(|p| p == READ) {
                json!({
                    "text": job.snapshot.text,
                    "selection": job.snapshot.selection,
                    "path": job.snapshot.path,
                    "caret": {"line": job.snapshot.line, "column": job.snapshot.column},
                })
            } else {
                Value::Null
            };
            (
                json!({"id": id, "method": "run", "params": {"command": command, "document": document, "args": args, "settings": settings}}),
                RUN_TIMEOUT,
            )
        }
        Work::Render { language, code } => (
            json!({"id": id, "method": "render", "params": {"language": language, "code": code, "settings": settings}}),
            RENDER_TIMEOUT,
        ),
    };
    writeln!(running.stdin, "{request}")
        .and_then(|_| running.stdin.flush())
        .map_err(|error| format!("プログラムへ要求を送れません（{error}）"))?;
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let line = match running.lines.recv_timeout(left) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => {
                return Err(format!(
                    "{} 秒待っても答えがありませんでした",
                    timeout.as_secs()
                ))
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err("プログラムが終わりました（答えの前に標準出力が閉じました）".to_owned())
            }
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            // JSON でない行はログに入れる（Console.WriteLine の書き損じなど）
            if logs.len() < LOG_MAX {
                logs.push(format!("[stdout] {line}"));
            }
            continue;
        };
        if message["method"] == "log" {
            if logs.len() < LOG_MAX {
                logs.push(message["params"]["text"].as_str().unwrap_or("").to_owned());
            }
            continue;
        }
        if message["id"].as_u64() != Some(id) {
            continue;
        }
        if let Some(error) = message.get("error").filter(|e| !e.is_null()) {
            return Ok(Err(error
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| error.to_string())));
        }
        return Ok(Ok(message.get("result").cloned().unwrap_or(Value::Null)));
    }
}

/// 答えを結果にする。**許可の無い変更は当てない**
fn interpret(job: &Job, result: Result<Value, String>, logs: Vec<String>) -> Outcome {
    let value = match result {
        Ok(value) => value,
        Err(error) => {
            return Outcome {
                logs,
                error: Some(error),
                ..Outcome::default()
            }
        }
    };
    if let Work::Render { .. } = job.work {
        return match value["svg"].as_str() {
            Some(svg) => Outcome {
                logs,
                value: Some(svg.to_owned()),
                ..Outcome::default()
            },
            None => Outcome {
                logs,
                error: Some("render の答えに svg がありません".to_owned()),
                ..Outcome::default()
            },
        };
    }
    let writable = job.permissions.iter().any(|p| p == WRITE);
    let mut effects = Vec::new();
    let mut error = None;
    let text_of = |effect: &Value| effect["text"].as_str().unwrap_or("").to_owned();
    for effect in value["effects"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        match effect["type"].as_str().unwrap_or("") {
            "notify" => effects.push(Effect::Notify(text_of(effect))),
            "panel" => effects.push(Effect::Panel(effect["panel"].to_string())),
            "form" => effects.push(Effect::Form(effect["form"].to_string())),
            "reveal" => match Reveal::read(effect) {
                Some(reveal) => effects.push(Effect::Reveal(reveal)),
                None => {
                    error.get_or_insert("reveal には 1 以上の line を渡します".to_owned());
                }
            },
            kind @ ("replaceSelection" | "insert" | "setText") => {
                if !writable {
                    error.get_or_insert(format!(
                        "許可がありません（plugin.json の permissions に \"{WRITE}\" を書きます）"
                    ));
                    continue;
                }
                effects.push(match kind {
                    "setText" => Effect::SetText(text_of(effect)),
                    "insert" => Effect::Insert(text_of(effect)),
                    _ => Effect::ReplaceSelection(text_of(effect)),
                });
            }
            other => {
                error.get_or_insert(format!("知らない変更です: {other}"));
            }
        }
    }
    // **失敗したら変更は当てない**（スクリプトと同じ。知らせとパネルは残す）
    if error.is_some() {
        effects.retain(|effect| matches!(effect, Effect::Notify(_) | Effect::Panel(_)));
    }
    Outcome {
        effects,
        logs,
        error,
        value: None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::plugin_script::Snapshot;
    use super::*;

    fn job(work: Work, permissions: &[&str]) -> Job {
        Job {
            key: "t@1".to_owned(),
            source: String::new(),
            file_name: String::new(),
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            work,
            snapshot: Snapshot::default(),
            args: None,
            settings: String::new(),
            process: None,
            reply: Box::new(|_| {}),
        }
    }

    /// 変更は許可があるものだけ当て、許可の無い変更があれば理由を返す
    #[test]
    fn effects_follow_the_permissions() {
        let result = json!({"effects":[
            {"type":"replaceSelection","text":"A"},
            {"type":"notify","text":"n"},
            {"type":"panel","panel":{"title":"T","items":[]}},
            {"type":"reveal","line":4},
            {"type":"form","form":{}}
        ]});
        let run = Work::Command("c".to_owned());
        let out = interpret(&job(run.clone(), &[WRITE]), Ok(result.clone()), Vec::new());
        assert_eq!(out.error, None);
        assert_eq!(out.effects.len(), 5);
        assert_eq!(out.effects[0], Effect::ReplaceSelection("A".to_owned()));
        let out = interpret(&job(run, &[]), Ok(result), Vec::new());
        assert!(out.error.unwrap().contains("document.write"));
        assert_eq!(out.effects.len(), 2, "知らせとパネルは残す");
    }

    /// 描く答えは svg を取り出す
    #[test]
    fn render_returns_the_svg() {
        let render = Work::Render {
            language: "abc".to_owned(),
            code: String::new(),
        };
        let out = interpret(
            &job(render.clone(), &[]),
            Ok(json!({"svg":"<svg/>"})),
            Vec::new(),
        );
        assert_eq!(out.value.as_deref(), Some("<svg/>"));
        assert!(interpret(&job(render, &[]), Ok(json!({})), Vec::new())
            .error
            .is_some());
    }

    /// 本物のプロセスとやりとりする（Windows の cmd で答えを返す。**行の読み書き・打ち切り・起こし直し**を見る）
    #[cfg(windows)]
    #[test]
    fn a_real_process_answers() {
        let dir = std::env::temp_dir().join(format!(
            "{}-plugin-process-{}",
            mdview_core::APP_NAME,
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        // 答えを書いてから待つだけの台本（cmd の echo は JSON の括弧と引用符をそのまま出す）
        let lines = [
            "@echo off",
            "echo log line 1>&2",
            "echo not json",
            "echo {\"method\":\"log\",\"params\":{\"text\":\"hi\"}}",
            "echo {\"id\":1,\"result\":{\"effects\":[{\"type\":\"notify\",\"text\":\"ok\"}]}}",
            "ping -n 30 127.0.0.1 >nul",
        ];
        std::fs::write(dir.join("answer.cmd"), lines.join("\r\n")).unwrap();
        let spec = ProcessSpec {
            program: "cmd".to_owned(),
            // **台本は絶対の道筋で渡す**（`NoDefaultCurrentDirectoryInExePath` があると、cmd は作業フォルダの台本を探さない）
            args: vec![
                "/q".to_owned(),
                "/c".to_owned(),
                dir.join("answer.cmd").display().to_string(),
            ],
            dir: dir.clone(),
        };
        let mut processes = HashMap::new();
        let out = run(
            &mut processes,
            &job(Work::Command("c".to_owned()), &[]),
            &spec,
        );
        assert_eq!(out.error, None, "{:?}", out.logs);
        assert_eq!(out.effects, vec![Effect::Notify("ok".to_owned())]);
        assert!(out.logs.iter().any(|l| l == "hi"));
        assert!(out.logs.iter().any(|l| l == "[stdout] not json"));
        assert_eq!(processes.len(), 1, "使い回す");
        // 起こせないもの
        let missing = ProcessSpec {
            program: "no-such-program-for-test".to_owned(),
            args: Vec::new(),
            dir: std::env::temp_dir(),
        };
        let out = run(
            &mut HashMap::new(),
            &job(Work::Command("c".to_owned()), &[]),
            &missing,
        );
        assert!(out.error.unwrap().contains("起動できません"));
        drop(processes);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! CLI の子プロセス（R-02・R-10）。`std::process` とスレッドで回す（`plugin_process.rs` と同じ形）。
//!
//! - 標準出力は 1 行ずつ [`Output::Line`] にして流す。終わったら [`Output::Exited`]（終了コードと標準エラーの末尾）
//! - Windows ではコンソールの窓を出させない。`npm` で入れた CLI は `.cmd` なので、`PATH` は `PATHEXT` の順で探す
//! - **止めるときは孫プロセスも止める**（`.cmd` の下の `node` など）。Windows は `taskkill /T`、ほかはプロセスグループ

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};

use iced::futures::channel::mpsc;

/// 標準エラーを残す行数
const STDERR_LINES: usize = 40;

/// 子プロセスから届くもの
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    Line(String),
    /// 標準出力が閉じた（終了コードは [`Running::exit_code`] で読む）
    Exited {
        stderr: Vec<String>,
    },
}

/// `PATH` から実行ファイルを探す（Windows は `PATHEXT` の順。`.exe` を先に）
pub fn find_program(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    find_in(name, &path)
}

fn find_in(name: &str, path: &OsString) -> Option<PathBuf> {
    let extensions: Vec<String> = if cfg!(windows) {
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT".into());
        let mut list: Vec<String> = pathext
            .split(';')
            .filter(|e| !e.is_empty())
            .map(|e| e.to_lowercase())
            .collect();
        // `.exe` を先に（`.cmd` は引数の扱いに制約があるため）
        list.sort_by_key(|e| e != ".exe");
        list
    } else {
        vec![String::new()]
    };
    std::env::split_paths(path).find_map(|dir| {
        extensions.iter().find_map(|ext| {
            let candidate = dir.join(format!("{name}{ext}"));
            candidate.is_file().then_some(candidate)
        })
    })
}

/// 実行ファイルの場所を決める（設定の場所があればそれ、無ければ `PATH`）
pub fn resolve(configured: &str, program: &str) -> Option<PathBuf> {
    let configured = configured.trim();
    if configured.is_empty() {
        return find_program(program);
    }
    let path = PathBuf::from(configured);
    path.is_file().then_some(path)
}

fn command(program: &Path, args: &[String], cwd: &Path) -> Command {
    let mut command = Command::new(program);
    command.args(args).current_dir(cwd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW
        command.creation_flags(0x0800_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // 孫プロセスまでまとめて止められるよう、自分のグループにする
        command.process_group(0);
    }
    command
}

/// 動いている子プロセス。**落とすと止まる**（孫プロセスも）
#[derive(Debug)]
pub struct Running {
    child: Child,
    stdin: Option<ChildStdin>,
}

impl Running {
    /// 1 行送る（改行は足す）
    pub fn send(&mut self, line: &str) -> std::io::Result<()> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| std::io::Error::other("stdin closed"))?;
        stdin.write_all(line.as_bytes())?;
        stdin.write_all(b"\n")?;
        stdin.flush()
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// 終わっていれば終了コード（標準出力が閉じた後に呼ぶ。少しだけ待つ）
    pub fn exit_code(&mut self) -> Option<i32> {
        for _ in 0..20 {
            if let Ok(Some(status)) = self.child.try_wait() {
                return status.code();
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        None
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // 入力を閉じる（ACP はこれで終わる）
        self.stdin = None;
        kill_tree(&mut self.child);
    }
}

fn kill_tree(child: &mut Child) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-TERM", &format!("-{}", child.id())])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// 子プロセスを起こし、出力の流れを返す
pub fn spawn(
    program: &Path,
    args: &[String],
    cwd: &Path,
) -> std::io::Result<(Running, mpsc::UnboundedReceiver<Output>)> {
    spawn_with_env(program, args, cwd, &[])
}

/// 環境変数を足して起こす（v4.1.0 R-12。`COPILOT_OFFLINE=true`）。**資格情報は渡さない**
pub fn spawn_with_env(
    program: &Path,
    args: &[String],
    cwd: &Path,
    env: &[(&str, &str)],
) -> std::io::Result<(Running, mpsc::UnboundedReceiver<Output>)> {
    let mut command = command(program, args, cwd);
    for (key, value) in env {
        command.env(key, value);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdin = child.stdin.take();
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| std::io::Error::other("no stdout"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| std::io::Error::other("no stderr"))?;
    let (sender, receiver) = mpsc::unbounded();
    let tail = Arc::new(Mutex::new(VecDeque::new()));
    let err_tail = Arc::clone(&tail);
    let err_thread = std::thread::Builder::new()
        .name("ai-agent-err".into())
        .spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let mut tail = err_tail.lock().unwrap_or_else(|e| e.into_inner());
                if tail.len() == STDERR_LINES {
                    tail.pop_front();
                }
                tail.push_back(line);
            }
        })?;
    // 終わりを知るため、待つのは読み手のスレッド（子プロセスの持ち主は `Running`）
    std::thread::Builder::new()
        .name("ai-agent-out".into())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut buffer = Vec::new();
            loop {
                buffer.clear();
                match reader.read_until(b'\n', &mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&buffer);
                        let line = line.trim_end_matches(['\r', '\n']);
                        if sender
                            .unbounded_send(Output::Line(line.to_owned()))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
            let _ = err_thread.join();
            let stderr: Vec<String> = tail
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .cloned()
                .collect();
            let _ = sender.unbounded_send(Output::Exited { stderr });
        })?;
    Ok((Running { child, stdin }, receiver))
}

/// 最後まで動かして、標準出力と終了コードを返す（状態の確認・版・ログイン）。
/// **標準出力の全文を返すので、資格情報を出すコマンドには使わない**
pub fn run_to_end(
    program: &Path,
    args: &[String],
    cwd: &Path,
) -> std::io::Result<(i32, String, String)> {
    let mut child = command(program, args, cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stderr = child.stderr.take();
    let err_thread = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(stderr) = stderr.as_mut() {
            let _ = stderr.read_to_string(&mut text);
        }
        text
    });
    let mut stdout = String::new();
    if let Some(mut out) = child.stdout.take() {
        let mut bytes = Vec::new();
        let _ = out.read_to_end(&mut bytes);
        stdout = String::from_utf8_lossy(&bytes).into_owned();
    }
    let status = child.wait()?;
    let stderr = err_thread.join().unwrap_or_default();
    Ok((status.code().unwrap_or(-1), stdout, stderr))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_program_in_path() {
        let dir = std::env::temp_dir().join(format!("mdview-ai-find-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let name = if cfg!(windows) {
            "fake-agent.cmd"
        } else {
            "fake-agent"
        };
        std::fs::write(dir.join(name), "").unwrap();
        let path = std::env::join_paths([dir.clone()]).unwrap();
        assert_eq!(find_in("fake-agent", &path), Some(dir.join(name)));
        assert_eq!(find_in("missing-agent", &path), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn configured_path_must_exist() {
        assert_eq!(resolve("C:/no/such/agent.exe", "claude"), None);
    }

    #[test]
    fn streams_lines_and_exit() {
        let (program, args): (&str, Vec<String>) = if cfg!(windows) {
            (
                "cmd",
                vec!["/C".into(), "echo one& echo two& echo err 1>&2".into()],
            )
        } else {
            (
                "sh",
                vec!["-c".into(), "echo one; echo two; echo err 1>&2".into()],
            )
        };
        let program = find_program(program).unwrap();
        let (mut running, mut receiver) = spawn(&program, &args, &std::env::temp_dir()).unwrap();
        let mut got = Vec::new();
        loop {
            let item =
                iced::futures::executor::block_on(iced::futures::StreamExt::next(&mut receiver));
            match item {
                Some(Output::Line(line)) => got.push(line.trim().to_owned()),
                Some(Output::Exited { stderr, .. }) => {
                    assert_eq!(stderr.iter().map(|s| s.trim()).collect::<Vec<_>>(), ["err"]);
                    break;
                }
                None => panic!("closed early"),
            }
        }
        assert_eq!(got, ["one", "two"]);
        assert_eq!(running.exit_code(), Some(0));
    }
}

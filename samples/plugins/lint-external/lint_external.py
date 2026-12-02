"""見本のプラグイン（外部の linter を呼ぶ。別のプロセス・Python）。

文書のコードブロック（```python など）を言語ごとに一時ファイルへ書き出し、パソコンに入っている linter
（ruff・shellcheck・yamllint など）で検査して、結果をパネルに出す。入っていない linter の言語は飛ばす。
.py などの Markdown でないファイルを開いているときは、文書全体をその言語として検査する。

やりとりは doc/プラグインの作り方.md の 5 章（1 行 1 件の JSON。UTF-8）。標準ライブラリだけで動く。

linter を足すには、TOOLS に 1 つ足す:
    "言語": Tool(名前, ブロックの言語の別名, ファイルの拡張子, 起こし方, 出力の読み方)
起こし方の {files} は一時ファイルの並びに置き換わる。出力の読み方は、file・line・message（任意で col・rule）
の名前付きの組を持つ正規表現。
"""

from __future__ import annotations

import json
import locale
import os
import re
import shutil
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field

# 標準入出力は UTF-8・改行は LF（Windows の既定の cp932 にしない）
sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8", newline="\n")

# 子のプロセスにコンソールの窓を出させない（Windows。アプリはこのプロセスを窓なしで起こす）
CREATE_NO_WINDOW = 0x08000000 if os.name == "nt" else 0
TIMEOUT = 20  # 1 つの linter の打ち切り（秒）。アプリの打ち切りは 30 秒
PANEL_LIMIT = 90

# file:line:col: message のような、よくある形（col は省いてよい）
GNU = r"^(?P<file>.+?):(?P<line>\d+):(?:(?P<col>\d+):)?\s*(?P<message>.+)$"


@dataclass
class Tool:
    name: str
    aliases: list[str]
    extension: str
    command: list[str]
    pattern: str = GNU
    # 起こすプログラム（command[0] と違うときだけ。見つかるかの確認に使う）
    program: str | None = None
    notes: list[str] = field(default_factory=list)


TOOLS: dict[str, Tool] = {
    "python": Tool("ruff", ["python", "py", "python3"], ".py",
                   ["ruff", "check", "--output-format=concise", "--no-cache", "--quiet", "{files}"]),
    "shell": Tool("shellcheck", ["sh", "bash", "shell", "zsh"], ".sh",
                  ["shellcheck", "-f", "gcc", "{files}"]),
    "yaml": Tool("yamllint", ["yaml", "yml"], ".yaml",
                 ["yamllint", "-f", "parsable", "{files}"]),
    "markdown": Tool("markdownlint", ["markdown", "md"], ".md",
                     ["markdownlint", "{files}"],
                     pattern=r"^(?P<file>.+?):(?P<line>\d+)(?::(?P<col>\d+))?\s+(?P<rule>MD\d+\S*)\s+(?P<message>.+)$"),
    "dockerfile": Tool("hadolint", ["dockerfile", "docker", "containerfile"], ".Dockerfile",
                       ["hadolint", "--no-color", "{files}"],
                       pattern=r"^(?P<file>.+?):(?P<line>\d+)\s+(?P<rule>\S+)\s+(?P<message>.+)$"),
    "javascript": Tool("node --check", ["javascript", "js", "mjs", "cjs"], ".js",
                       ["node", "--check", "{file}"],
                       pattern=r"^(?P<file>.+?):(?P<line>\d+)\s*$(?P<message>)",
                       notes=["構文の誤りだけ（1 ファイルずつ）"]),
    "sql": Tool("sqlfluff", ["sql"], ".sql",
                ["sqlfluff", "lint", "--dialect", "ansi", "--nocolor", "{files}"],
                pattern=r"^L:\s*(?P<line>\d+)\s*\|\s*P:\s*(?P<col>\d+)\s*\|\s*(?P<rule>\w+)\s*\|\s*(?P<message>.+)$"),
    "powershell": Tool("PSScriptAnalyzer", ["powershell", "ps1", "pwsh"], ".ps1",
                       ["pwsh", "-NoProfile", "-NonInteractive", "-Command",
                        "Invoke-ScriptAnalyzer -Path '{file}' | ForEach-Object "
                        "{ '{0}:{1}:{2}: {3} [{4}]' -f $_.ScriptPath, $_.Line, $_.Column, $_.Message, $_.RuleName }"],
                       program="pwsh", notes=["pwsh と PSScriptAnalyzer モジュール"]),
    "go": Tool("gofmt -e", ["go", "golang"], ".go",
               ["gofmt", "-e", "-l", "{files}"],
               pattern=r"^(?P<file>.+?):(?P<line>\d+):(?P<col>\d+):\s*(?P<message>.+)$",
               notes=["構文の誤りだけ"]),
    "json": Tool("json.tool", ["json"], ".json",
                 [sys.executable, "-m", "json.tool", "{file}"],
                 pattern=r"^(?P<message>.+): line (?P<line>\d+) column (?P<col>\d+)",
                 program=sys.executable, notes=["Python に付いている検査（いつでも使える）"]),
}

EXTENSIONS = {
    ".py": "python", ".sh": "shell", ".bash": "shell", ".yaml": "yaml", ".yml": "yaml", ".md": "markdown",
    ".js": "javascript", ".mjs": "javascript", ".cjs": "javascript", ".sql": "sql", ".ps1": "powershell",
    ".psm1": "powershell", ".json": "json", ".go": "go",
}

FENCE = re.compile(r"^( {0,3})(`{3,}|~{3,})\s*([^\s`]*)")


def log(text: str) -> None:
    """アプリの「スクリプトのログ」に出す"""
    print(json.dumps({"method": "log", "params": {"text": text}}, ensure_ascii=False), flush=True)


def language_of(info: str) -> str | None:
    key = info.strip().lower()
    for language, tool in TOOLS.items():
        if key in tool.aliases:
            return language
    return None


def language_of_path(path: str | None) -> str | None:
    if not path:
        return None
    name = os.path.basename(path).lower()
    if name in ("dockerfile", "containerfile") or name.startswith("dockerfile."):
        return "dockerfile"
    return EXTENSIONS.get(os.path.splitext(name)[1])


def code_blocks(text: str) -> list[tuple[str, int, str]]:
    """(言語の名前, 中身の 1 行目の文書での行, 中身)"""
    lines = text.split("\n")
    blocks = []
    index = 0
    while index < len(lines):
        match = FENCE.match(lines[index])
        if not match:
            index += 1
            continue
        indent, fence, info = match.groups()
        body = []
        end = index + 1
        while end < len(lines):
            close = re.match(r"^ {0,3}(`{3,}|~{3,})\s*$", lines[end])
            if close and close.group(1)[0] == fence[0] and len(close.group(1)) >= len(fence):
                break
            line = lines[end]
            body.append(line[len(indent):] if line.startswith(indent) else line)
            end += 1
        blocks.append((info, index + 2, "\n".join(body)))
        index = end + 1
    return blocks


def available(tool: Tool) -> str | None:
    """プログラムの在りか（無ければ None）"""
    program = tool.program or tool.command[0]
    if os.path.isabs(program):
        return program if os.path.exists(program) else None
    return shutil.which(program)


def run_tool(tool: Tool, files: list[str]) -> tuple[str, bool]:
    """linter を起こして、標準出力と標準エラー出力をまとめたものと、終了コードが 0 以外だったかを返す"""
    commands = []
    if "{files}" in tool.command:
        at = tool.command.index("{files}")
        commands.append(tool.command[:at] + files + tool.command[at + 1:])
    else:
        for file in files:
            commands.append([part.replace("{file}", file) for part in tool.command])
    output = []
    failed = False
    for command in commands:
        command = [available(tool) or command[0]] + command[1:] if tool.program is None else command
        try:
            done = subprocess.run(command, capture_output=True, timeout=TIMEOUT, creationflags=CREATE_NO_WINDOW,
                                  stdin=subprocess.DEVNULL)
        except subprocess.TimeoutExpired:
            raise RuntimeError(f"{tool.name} が {TIMEOUT} 秒で終わりませんでした")
        failed = failed or done.returncode != 0
        for stream in (done.stdout, done.stderr):
            output.append(decode(stream))
    return "\n".join(output), failed


def decode(data: bytes) -> str:
    """UTF-8 で読み、読めなければ OS の既定の文字コード（日本語の Windows なら cp932）で読む。色の印は消す"""
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        text = data.decode(locale.getpreferredencoding(False) or "utf-8", errors="replace")
    return re.sub(r"\x1b\[[0-9;]*m", "", text)


def parse(tool: Tool, output: str, files: dict[str, int]) -> list[dict]:
    """出力を問題の並びにする。files は一時ファイルの道筋 → 文書での行のずれ"""
    pattern = re.compile(tool.pattern, re.MULTILINE)
    by_name = {os.path.basename(path).lower(): offset for path, offset in files.items()}
    single = next(iter(files.values())) if len(files) == 1 else None
    found = []
    lines = output.splitlines()
    for index, line in enumerate(lines):
        match = pattern.match(line.strip())
        if not match:
            continue
        groups = match.groupdict()
        name = os.path.basename(groups.get("file") or "").lower()
        offset = by_name.get(name, single)
        if offset is None:
            continue
        message = (groups.get("message") or "").strip()
        if not message:
            # node --check は、次の行以降に SyntaxError: … を出す
            message = next((later.strip() for later in lines[index + 1:] if "Error" in later), "構文の誤り")
        rule = groups.get("rule")
        found.append({
            "line": int(groups["line"]) + offset,
            "text": f"{message}" + (f"（{rule}）" if rule else ""),
        })
    return found


def lint(document: dict) -> dict:
    text: str = document.get("text") or ""
    path_language = language_of_path(document.get("path"))
    # 言語 → [(中身, 文書での行のずれ, 名前)]
    work: dict[str, list[tuple[str, int, str]]] = {}
    skipped: set[str] = set()
    if path_language is not None and path_language != "markdown":
        work[path_language] = [(text, 0, "文書全体")]
    else:
        if path_language == "markdown" and available(TOOLS["markdown"]):
            work["markdown"] = [(text, 0, "文書全体")]
        for info, line, code in code_blocks(text):
            language = language_of(info)
            if language is None:
                if info:
                    skipped.add(info)
                continue
            work.setdefault(language, []).append((code, line - 1, f"{line - 1} 行目のブロック"))

    found: list[dict] = []
    checked: list[str] = []
    missing: list[str] = []
    with tempfile.TemporaryDirectory(prefix="plugin-lint-") as folder:
        for language, items in work.items():
            tool = TOOLS[language]
            if available(tool) is None:
                missing.append(f"{tool.name}（{language}・{len(items)} 個）")
                continue
            files: dict[str, int] = {}
            for number, (code, offset, _) in enumerate(items, start=1):
                path = os.path.join(folder, f"block{number:03d}{tool.extension}")
                with open(path, "w", encoding="utf-8", newline="\n") as file:
                    file.write(code if code.endswith("\n") else code + "\n")
                files[path] = offset
            try:
                output, failed = run_tool(tool, list(files))
            except (OSError, RuntimeError) as error:
                found.append({"line": items[0][1] + 1, "text": f"{tool.name} を動かせません（{error}）"})
                continue
            parsed = parse(tool, output, files)
            if failed and not parsed:
                # 問題を 1 件も読めないのに失敗した（linter の設定・モジュールが無いなど）。黙って「問題なし」にしない
                first = next((line.strip() for line in output.splitlines() if line.strip()), "理由は出力されませんでした")
                log(f"{tool.name} の出力:\n{output.strip()}")
                missing.append(f"{tool.name}（失敗: {first[:120]}）")
                continue
            for item in parsed:
                item["text"] = f"{tool.name}: {item['text']}"
                found.append(item)
            checked.append(f"{tool.name} {len(items)} 個")

    found.sort(key=lambda item: item["line"])
    summary = "・".join(checked) or "検査したものなし"
    if not found and not missing:
        return {"effects": [{"type": "notify", "text": f"問題は見つかりませんでした（{summary}）"}]}
    items = [{"type": "text", "text": f"検査したもの: {summary}"}]
    if missing:
        items.append({"type": "text", "text": f"見つからない・動かない linter: {'・'.join(missing)}"})
    if skipped:
        items.append({"type": "text", "text": f"対応する linter の無い言語: {'・'.join(sorted(skipped))}"})
    items.append({"type": "separator"})
    for item in found[:PANEL_LIMIT]:
        items.append({"type": "text", "text": f"{item['line']} 行目  {item['text']}"})
    if len(found) > PANEL_LIMIT:
        items.append({"type": "text", "text": f"ほか {len(found) - PANEL_LIMIT} 件"})
    if not found:
        items.append({"type": "text", "text": "問題は見つかりませんでした"})
    items += [{"type": "separator"},
              {"type": "button", "label": "使える linter を見る", "command": "sample.lint-external.tools"}]
    return {"effects": [{"type": "panel", "panel": {"title": f"外部の linter の結果（{len(found)} 件）", "items": items}}]}


def tools_panel() -> dict:
    items = []
    for language, tool in TOOLS.items():
        where = available(tool)
        state = "使える" if where else "見つからない"
        note = f"・{'・'.join(tool.notes)}" if tool.notes else ""
        items.append({"type": "text",
                      "text": f"{language}（```{'・'.join(tool.aliases)}）: {tool.name} … {state}{note}"})
    items += [{"type": "separator"},
              {"type": "text", "text": "PATH にあるものを使います。入れたら、もう一度押すと反映します"},
              {"type": "button", "label": "文書を検査する", "command": "sample.lint-external.document"}]
    return {"effects": [{"type": "panel", "panel": {"title": "使える外部の linter", "items": items}}]}


def handle(request: dict) -> dict:
    method = request.get("method")
    params = request.get("params") or {}
    if method != "run":
        raise ValueError(f"知らない頼み {method}")
    command = params.get("command")
    if command == "sample.lint-external.tools":
        return tools_panel()
    if command == "sample.lint-external.document":
        document = params.get("document")
        if document is None:
            raise ValueError("文書を読む許可（document.read）がありません")
        return lint(document)
    raise ValueError(f"知らない操作 {command}")


def main() -> None:
    for line in sys.stdin:
        if not line.strip():
            continue
        request_id = None
        try:
            request = json.loads(line)
            request_id = request.get("id")
            reply = {"id": request_id, "result": handle(request)}
        except Exception as error:  # 1 件の失敗でプロセスを落とさない
            log(f"失敗: {error!r}")
            reply = {"id": request_id, "error": str(error)}
        print(json.dumps(reply, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()

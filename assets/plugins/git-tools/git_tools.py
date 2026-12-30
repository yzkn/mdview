"""Git 連携。履歴を読むだけで、リポジトリは変えない（コミット・チェックアウト・通信はしない）。"""

from __future__ import annotations

import datetime
import difflib
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8", newline="\n")

NO_WINDOW = 0x08000000 if os.name == "nt" else 0
TIMEOUT = 12
MAX_COMMITS = 1000


def git(folder: Path, *args: str) -> str:
    program = shutil.which("git")
    if not program:
        raise ValueError("Git が見つかりません。Git を入れて、PATH に追加してください")
    env = {**os.environ, "GIT_TERMINAL_PROMPT": "0", "GIT_OPTIONAL_LOCKS": "0", "LC_ALL": "C.UTF-8"}
    try:
        result = subprocess.run([program, "-c", "core.quotepath=false", "-c", "i18n.logOutputEncoding=UTF-8",
                                 "--no-pager", "-C", str(folder), *args],
                                capture_output=True, stdin=subprocess.DEVNULL, timeout=TIMEOUT,
                                creationflags=NO_WINDOW, env=env, check=False)
    except subprocess.TimeoutExpired:
        raise ValueError(f"Git の処理が {TIMEOUT} 秒以内に終わりませんでした") from None
    if result.returncode != 0:
        reason = result.stderr.decode("utf-8", "replace").strip().splitlines()
        raise ValueError(f"Git のエラー: {reason[0] if reason else '理由は出力されませんでした'}")
    return result.stdout.decode("utf-8", "replace")


def place(document: dict) -> tuple[Path, Path]:
    """文書の道筋と、そのフォルダー。Git の管理下かも確かめる"""
    if not document.get("path"):
        raise ValueError("文書を保存してから実行してください")
    path = Path(document["path"])
    try:
        git(path.parent, "rev-parse", "--show-toplevel")
    except ValueError as error:
        if "not a git repository" in str(error):
            raise ValueError("この文書は Git のリポジトリの中にありません") from None
        raise
    return path, path.parent


def revision(value: str, fallback: str) -> str:
    value = value.strip() or fallback
    # 頭が - のものは Git の指定とみなされるので断る
    if not re.fullmatch(r"[0-9A-Za-z_][^\s:*?\[\\]*", value) or ".." in value:
        raise ValueError(f"版の指定「{value}」は使えません（タグ・ブランチ・コミットのハッシュ・HEAD~1 など）")
    return value


def check_revision(folder: Path, value: str) -> str:
    try:
        git(folder, "rev-parse", "--verify", "--quiet", f"{value}^{{commit}}")
    except ValueError:
        raise ValueError(f"版「{value}」がリポジトリにありません") from None
    return value


# ---- 変更履歴

SECTIONS = [
    ("Added", "追加", {"feat"}),
    ("Changed", "変更", {"refactor", "perf", "change", "revert"}),
    ("Fixed", "修正", {"fix", "hotfix", "bugfix", "security"}),
    ("Docs", "文書", {"docs", "doc"}),
    ("Other", "その他", set()),
]
MINOR = {"chore", "test", "tests", "ci", "style", "build", "wip"}


def changelog(document: dict, args: dict | None, settings: dict) -> list[dict]:
    _, folder = place(document)
    if args is None:
        try:
            latest = git(folder, "describe", "--tags", "--abbrev=0").strip()
        except ValueError:
            latest = ""
        return [{"type": "form", "form": {
            "title": "変更履歴の下書きを挿入", "submit": "挿入", "command": "tools.git-tools.changelog",
            "description": "feat・fix などの接頭辞で分類します。下書きなので、利用者に伝わる言葉に直してください",
            "fields": [
                {"key": "start", "title": "ここより後（タグ・コミット。空にすると初めから）", "default": latest},
                {"key": "end", "title": "ここまで", "default": "HEAD"},
                {"key": "version", "title": "見出しに書く版", "default": "Unreleased"},
                {"key": "language", "title": "分類の見出し", "type": "select", "options": ["日本語", "英語（Keep a Changelog）"]},
            ]}}]
    end = check_revision(folder, revision(args["end"], "HEAD"))
    span = end
    if args["start"].strip():
        span = f"{check_revision(folder, revision(args['start'], ''))}..{end}"
    log = git(folder, "log", "--no-merges", f"--max-count={MAX_COMMITS}", "--format=%h%x1f%s%x1f%b%x1e", span, "--")
    groups: dict[str, list[str]] = {}
    breaking, count = [], 0
    for entry in log.split("\x1e"):
        if not entry.strip():
            continue
        short, subject, body = (entry.strip("\n").split("\x1f") + ["", ""])[:3]
        match = re.match(r"([A-Za-z]+)(?:\(([^)]*)\))?(!)?[:：]\s*(.+)", subject)
        kind, scope, mark, text = (match[1].lower(), match[2], match[3], match[4]) if match else ("", None, None, subject)
        if kind in MINOR and not mark and not settings.get("chores"):
            continue
        count += 1
        section = next((name for name, _, kinds in SECTIONS if kind in kinds), "Other")
        if match and section == "Other" and kind not in MINOR:
            text = subject  # 知らない接頭辞は、題名の一部として残す
        line = f"- {f'**{scope}**: ' if scope else ''}{text}{f'（{short}）' if settings.get('hashes') else ''}"
        bucket = breaking if mark or "BREAKING CHANGE" in body else groups.setdefault(section, [])
        if line not in bucket:
            bucket.append(line)
    if count == 0:
        return [{"type": "notify", "text": "その範囲に、変更履歴に載せるコミットはありません"}]
    japanese = args["language"] == "日本語"
    version = args["version"].strip() or "Unreleased"
    date = "" if version.lower() == "unreleased" else f" - {datetime.date.today():%Y-%m-%d}"
    parts = [f"## [{version}]{date}"]
    if breaking:
        parts.append("\n".join([f"### {'互換性のない変更' if japanese else 'Breaking Changes'}", "", *breaking]))
    for name, label, _ in SECTIONS:
        if groups.get(name):
            parts.append("\n".join([f"### {label if japanese else name}", "", *groups[name]]))
    return [{"type": "insert", "text": "\n\n".join(parts) + "\n"},
            {"type": "notify", "text": f"{count} 件のコミットから下書きを作りました"}]


# ---- frontmatter

def quote(value: str) -> str:
    """YAML の値にする（記号を含むものは引用符で囲む）"""
    if re.fullmatch(r"\d{4}-\d{2}-\d{2}", value):
        return value
    if re.search(r"[:#\[\]{}&*!|>'\"%@`,]|^[-?\s]|\s$|^$", value) or re.fullmatch(r"(?i)true|false|null|yes|no|on|off|~|[\d.]+", value):
        return json.dumps(value, ensure_ascii=False)
    return value


def frontmatter(document: dict, settings: dict) -> list[dict]:
    path, folder = place(document)
    log = git(folder, "log", "-1", "--format=%as%x1f%an", "--", path.name).strip()
    if not log:
        raise ValueError("この文書はまだコミットされていません")
    date, author = log.split("\x1f")
    values = {(settings.get("dateKey") or "").strip(): date, (settings.get("authorKey") or "").strip(): author}
    values.pop("", None)
    for key in values:
        if not re.fullmatch(r"[\w-]+", key):
            raise ValueError(f"frontmatter の項目の名前「{key}」は使えません")
    if not values:
        raise ValueError("書く項目がありません（このプラグインの「設定…」で項目の名前を指定してください）")
    text = document["text"]
    eol = "\r\n" if "\r\n" in text else "\n"
    lines = text.split(eol)
    if lines[0].strip() == "+++":
        raise ValueError("TOML の frontmatter（+++）には対応していません")
    end = next((at for at in range(1, len(lines)) if lines[at].strip() in ("---", "...")), None) if lines[0].rstrip() == "---" else None
    if end is None:
        lines[:0] = ["---", *(f"{key}: {quote(value)}" for key, value in values.items()), "---", ""]
    else:
        for key, value in values.items():
            at = next((at for at in range(1, end) if re.match(rf"{re.escape(key)}\s*:", lines[at])), None)
            if at is None:
                lines.insert(end, f"{key}: {quote(value)}")
                end += 1
            elif at + 1 < end and re.match(r"\s+\S|-\s", lines[at + 1]):
                raise ValueError(f"frontmatter の「{key}」は複数行の値なので、書き換えませんでした")
            else:
                lines[at] = f"{key}: {quote(value)}"
    changed = eol.join(lines)
    shown = "・".join(f"{key}: {value}" for key, value in values.items())
    if changed == text:
        return [{"type": "notify", "text": f"frontmatter は最新です（{shown}）"}]
    return [{"type": "setText", "text": changed}, {"type": "notify", "text": f"最後のコミットの情報を記入しました（{shown}）"}]


# ---- 見出しの比較

def read_headings(text: str) -> list[tuple[int, str, int, str]]:
    """（深さ・題名・行・その章の本文）"""
    out, fence, front = [], None, False
    lines = text.splitlines()
    for number, line in enumerate(lines, 1):
        if number == 1 and line.strip() == "---":
            front = True
            continue
        if front:
            front = line.strip() not in ("---", "...")
            continue
        mark = re.match(r"\s*(`{3,}|~{3,})", line)
        if fence:
            if mark and mark[1][0] == fence[0] and len(mark[1]) >= len(fence):
                fence = None
            continue
        if mark:
            fence = mark[1]
            continue
        match = re.match(r"(#{1,6})\s+(.*?)\s*#*\s*$", line)
        if match:
            out.append((len(match[1]), match[2], number))
    ends = [item[2] - 1 for item in out[1:]] + [len(lines)]
    return [(level, title, number, "\n".join(lines[number:end]).strip())
            for (level, title, number), end in zip(out, ends)]


def headings(document: dict, args: dict | None) -> list[dict]:
    path, folder = place(document)
    if args is None:
        return [{"type": "form", "form": {
            "title": "前の版から変わった見出し", "submit": "比較", "command": "tools.git-tools.headings",
            "fields": [{"key": "revision", "title": "比較する版（タグ・ブランチ・コミット）", "default": "HEAD"}]}}]
    base = check_revision(folder, revision(args["revision"], "HEAD"))
    try:
        before = git(folder, "show", f"{base}:./{path.name}")
    except ValueError:
        raise ValueError(f"版「{base}」に、この文書はありません") from None
    old, new = read_headings(before), read_headings(document["text"])
    items = []

    def link(kind: str, level: int, title: str, line: int, note: str = "") -> None:
        items.append({"type": "link", "text": f"{kind}  {'#' * level} {title}{note}", "line": line})

    matcher = difflib.SequenceMatcher(None, [item[:2] for item in old], [item[:2] for item in new], autojunk=False)
    counts = {"追加": 0, "削除": 0, "変更": 0, "本文": 0, "移動": 0}
    removed, added = [], []
    for tag, a, b, c, d in matcher.get_opcodes():
        if tag == "equal":
            for left, right in zip(old[a:b], new[c:d]):
                if left[3] != right[3]:
                    counts["本文"] += 1
                    link("本文の変更", right[0], right[1], right[2])
        else:
            removed += old[a:b]
            added += new[c:d]
    for right in added:
        same = next((left for left in removed if left[1] == right[1]), None)
        # 題名か本文がよく似ていれば、名前の変更とみなす
        near = same or next((left for left in removed
                             if difflib.SequenceMatcher(None, left[1], right[1]).ratio() >= 0.6
                             or (len(left[3]) > 40 and left[3] == right[3])), None)
        if near is None:
            counts["追加"] += 1
            link("追加", right[0], right[1], right[2])
            continue
        removed.remove(near)
        if same and near[0] == right[0]:
            counts["移動"] += 1
            link("移動", right[0], right[1], right[2])
        else:
            counts["変更"] += 1
            link("見出しの変更", right[0], right[1], right[2], f"（前: {'#' * near[0]} {near[1]}）")
    items.sort(key=lambda item: item["line"])
    for left in removed:
        counts["削除"] += 1
        items.append({"type": "text", "text": f"削除  {'#' * left[0]} {left[1]}（前の版の {left[2]} 行目）"})
    total = "・".join(f"{name} {count}" for name, count in counts.items() if count) or "変わった見出しはありません"
    return [{"type": "panel", "panel": {"title": f"{base} から変わった見出し",
                                        "items": [{"type": "text", "text": total}, *items[:290]]}}]


def history(document: dict) -> list[dict]:
    path, folder = place(document)
    log = git(folder, "log", "--follow", "--max-count=50", "--format=%h%x1f%as%x1f%an%x1f%s", "--", path.name).strip()
    if not log:
        raise ValueError("この文書はまだコミットされていません")
    rows = [line.split("\x1f") for line in log.splitlines()]
    state = git(folder, "status", "--porcelain", "--", path.name).strip()
    items = [{"type": "text", "text": "コミットしていない変更があります"}] if state else []
    for short, date, author, subject in rows:
        items.append({"type": "text", "text": f"{date}  {short}  {author}  {subject}"})
        items.append({"type": "button", "label": f"{short} から変わった見出し", "command": "tools.git-tools.headings",
                      "args": {"revision": short}})
    return [{"type": "panel", "panel": {"title": f"{path.name} の変更履歴（新しい {len(rows)} 件）", "items": items}}]


def handle(request: dict) -> dict:
    params = request.get("params") or {}
    command, args, settings = params.get("command"), params.get("args"), params.get("settings") or {}
    document = params.get("document") or {"text": "", "path": None}
    if command == "tools.git-tools.changelog":
        return {"effects": changelog(document, args, settings)}
    if command == "tools.git-tools.frontmatter":
        return {"effects": frontmatter(document, settings)}
    if command == "tools.git-tools.headings":
        return {"effects": headings(document, args)}
    if command == "tools.git-tools.history":
        return {"effects": history(document)}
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
            reply = {"id": request_id, "error": str(error) or repr(error)}
        print(json.dumps(reply, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()

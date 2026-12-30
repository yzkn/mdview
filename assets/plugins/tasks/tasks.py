"""タスクの集約。チェックリスト（- [ ]）と TODO を、文書かフォルダーから集める。ファイルは読むだけで、書き換えない。

担当と期限の書き方（順は問わない）:
    - [ ] 見積もりを送る @総務 due:2026-12-20
    - [ ] 見積もりを送る（担当: 総務、期限: 12/20）
"""

from __future__ import annotations

import datetime
import json
import os
import re
import sys
import time
from dataclasses import dataclass
from pathlib import Path

sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8", newline="\n")

SUFFIXES = {".md", ".markdown", ".mdown", ".mkd"}
MAX_FILES = 3000
MAX_BYTES = 2 * 1024 * 1024
TIME_LIMIT = 20  # アプリは 30 秒で打ち切る
LIST_MAX = 250

DATE = r"(?:(\d{4})[-/.年])?(\d{1,2})[-/.月](\d{1,2})日?"
DUE = re.compile(rf"(?:due\s*[:：]\s*|期限\s*[:：]?\s*|〆切?\s*[:：]?\s*|締切\s*[:：]?\s*|📅\s*){DATE}(?:\s*まで)?", re.IGNORECASE)
UNTIL = re.compile(rf"{DATE}\s*(?:まで|締切|〆切?)")
OWNER = re.compile(r"(?:^|(?<=[\s（(、]))@([^\s@、。，,）)(（:：]+)|担当\s*[:：]\s*([^\s、。，,）)]+)")


@dataclass
class Task:
    text: str
    line: int
    done: bool
    owner: str
    due: datetime.date | None
    path: str | None
    name: str


def read_date(match: re.Match, today: datetime.date) -> datetime.date | None:
    year, month, day = match[1], int(match[2]), int(match[3])
    try:
        if year:
            return datetime.date(int(year), month, day)
        date = datetime.date(today.year, month, day)
        # 年の無い日付は、半年より前なら来年とみなす（12 月に書いた「1/15」など）
        return date.replace(year=today.year + 1) if (today - date).days > 183 else date
    except ValueError:
        return None


def parse(text: str, path: str | None, name: str, today: datetime.date, todo: bool) -> list[Task]:
    tasks, fence = [], None
    for number, line in enumerate(text.splitlines(), 1):
        mark = re.match(r"\s*(?:>\s*)*(`{3,}|~{3,})", line)
        if fence:
            if mark and mark[1][0] == fence[0] and len(mark[1]) >= len(fence):
                fence = None
            continue
        if mark:
            fence = mark[1]
            continue
        item = re.match(r"\s*(?:>\s*)*(?:[-*+]|\d+[.)])\s+\[([ xX])\]\s+(.*\S)", line)
        if item:
            body, done = item[2], item[1] != " "
        else:
            found = re.search(r"\b(?:TODO|FIXME)\b\s*[:：]?\s*(.*)", line) if todo else None
            if not found:
                continue
            body, done = re.sub(r"\s*-->\s*$", "", found[1]).strip() or "（内容なし）", False
        due = DUE.search(body) or UNTIL.search(body)
        owner = OWNER.search(body)
        shown = body
        for match in (due, OWNER.search(body)):
            if match:
                shown = shown.replace(match[0], "", 1)
        # 取り出した後に残る、空のかっこと区切りを片付ける
        shown = re.sub(r"[（(][\s、,，:：]*[)）]", "", shown)
        shown = re.sub(r"([（(])[\s、,，]+|[\s、,，]+([)）])", lambda m: m[1] or m[2], shown)
        shown = re.sub(r"\s{2,}", " ", re.sub(r"<!--.*?-->|\*\*|`", "", shown)).strip(" 、,，")
        tasks.append(Task(shown or body, number, done, (owner[1] or owner[2]) if owner else "",
                          read_date(due, today) if due else None, path, name))
    return tasks


def read_text(path: Path) -> str | None:
    try:
        if path.stat().st_size > MAX_BYTES:
            return None
        data = path.read_bytes()
    except OSError:
        return None
    for encoding in ("utf-8-sig", "cp932"):
        try:
            return data.decode(encoding)
        except UnicodeDecodeError:
            continue
    return None


def scan(document: dict, settings: dict, today: datetime.date) -> tuple[list[Task], str]:
    chosen = (settings.get("folder") or "").strip()
    here = document.get("path")
    if not chosen and not here:
        raise ValueError("調べるフォルダーが決まりません。文書を保存するか、このプラグインの「設定…」でフォルダーを指定してください")
    root = Path(chosen) if chosen else Path(here).parent
    if not root.is_dir():
        raise ValueError(f"フォルダー {root} がありません")
    excluded = {name.strip().lower() for name in (settings.get("exclude") or "").splitlines() if name.strip()}
    tasks, count, notes, started = [], 0, [], time.monotonic()
    for folder, folders, files in os.walk(root):
        folders[:] = sorted(name for name in folders if not name.startswith(".") and name.lower() not in excluded)
        for name in sorted(files):
            path = Path(folder) / name
            if path.suffix.lower() not in SUFFIXES:
                continue
            if count >= MAX_FILES or time.monotonic() - started > TIME_LIMIT:
                notes.append(f"ファイルが多いため、{count} 個で打ち切りました")
                folders.clear()
                return tasks, f"{root}（{count} 個のファイル。{notes[0]}）"
            # 開いている文書は、保存していない変更も含めて見る
            same = here and os.path.normcase(str(path)) == os.path.normcase(here)
            text = document["text"] if same else read_text(path)
            count += 1
            if text is not None:
                tasks += parse(text, here if same else str(path), path.relative_to(root).as_posix(), today,
                               bool(settings.get("todo", True)))
    return tasks, f"{root}（{count} 個のファイル）"


def due_group(task: Task, today: datetime.date, soon: int) -> tuple[int, str]:
    if task.due is None:
        return 3, "期限なし"
    if task.due < today:
        return 0, "期限切れ"
    if (task.due - today).days <= soon:
        return 1, f"まもなく（{soon} 日以内）"
    return 2, "それより後"


def describe(task: Task, today: datetime.date, with_file: bool) -> str:
    parts = []
    if task.due:
        late = (today - task.due).days
        parts.append(f"{task.due:%Y-%m-%d}" + (f"（{late} 日超過）" if late > 0 else "（今日）" if late == 0 else ""))
    if task.owner:
        parts.append(f"@{task.owner}")
    tail = f"  — {task.name}:{task.line}" if with_file else f"  — {task.line} 行目"
    return "  ".join([*parts, task.text]) + tail


def panel(tasks: list[Task], where: str, settings: dict, today: datetime.date, again: str, with_file: bool) -> dict:
    soon = max(0, int(settings.get("soon", 7)))
    group = settings.get("group") or "期限"
    rest = [task for task in tasks if not task.done]
    late = sum(1 for task in rest if task.due and task.due < today)
    items = [{"type": "text", "text": f"{where}: 残り {len(rest)} 件・完了 {len(tasks) - len(rest)} 件・期限切れ {late} 件"}]
    groups: dict[tuple, list[Task]] = {}
    for task in rest:
        if group == "担当者":
            key = (task.owner == "", task.owner or "担当なし")
        elif group == "ファイル":
            key = (0, task.name)
        else:
            key = due_group(task, today, soon)
        groups.setdefault(key, []).append(task)
    shown = 0
    for key in sorted(groups):
        members = sorted(groups[key], key=lambda task: (task.due or datetime.date.max, task.name, task.line))
        items += [{"type": "separator"}, {"type": "text", "text": f"■ {key[1]}（{len(members)} 件）"}]
        for task in members:
            if shown >= LIST_MAX:
                break
            shown += 1
            link = {"type": "link", "text": describe(task, today, with_file), "line": task.line}
            if task.path:
                link["path"] = task.path
            items.append(link)
    if len(rest) > shown:
        items.append({"type": "text", "text": f"ほか {len(rest) - shown} 件"})
    items += [{"type": "separator"}, {"type": "button", "label": "更新", "command": again}]
    # アプリが並べる部品は 300 個まで。多すぎるときも「更新」は残す
    if len(items) > 300:
        items = items[:297] + [{"type": "text", "text": "多すぎるため、ここまでを表示しました"}] + items[-2:]
    return {"type": "panel", "panel": {"title": "タスクの一覧", "items": items}}


SCOPES = ["この文書", "フォルダー"]


def insert(document: dict, args: dict | None, settings: dict, today: datetime.date) -> list[dict]:
    if args is None:
        return [{"type": "form", "form": {
            "title": "タスクの一覧表を挿入", "submit": "挿入", "command": "tools.tasks.insert",
            "fields": [
                {"key": "scope", "title": "集める範囲", "type": "select", "options": SCOPES},
                {"key": "done", "title": "完了したものも含める", "type": "boolean"},
            ]}}]
    if args["scope"] == SCOPES[1]:
        tasks, _ = scan(document, settings, today)
    else:
        tasks = parse(document["text"], None, "", today, bool(settings.get("todo", True)))
    tasks = [task for task in tasks if args.get("done") or not task.done]
    if not tasks:
        return [{"type": "notify", "text": "タスクはありません"}]
    tasks.sort(key=lambda task: (task.done, task.due or datetime.date.max, task.name, task.line))
    folder = args["scope"] == SCOPES[1]

    def cell(text: str) -> str:
        return text.replace("|", "\\|")

    head = ["期限", "担当", "内容", "状態", *(["ファイル"] if folder else [])]
    rows = [head, ["---"] * len(head)]
    for task in tasks:
        state = "完了" if task.done else "期限切れ" if task.due and task.due < today else "未完了"
        rows.append([f"{task.due:%Y-%m-%d}" if task.due else "", task.owner, task.text, state,
                     *([task.name] if folder else [])])
    table = "\n".join("| " + " | ".join(cell(value) for value in row) + " |" for row in rows)
    return [{"type": "insert", "text": table + "\n"}]


def handle(request: dict) -> dict:
    params = request.get("params") or {}
    command, settings = params.get("command"), params.get("settings") or {}
    document = params.get("document") or {"text": "", "path": None}
    today = datetime.date.today()
    if command == "tools.tasks.document":
        tasks = parse(document["text"], None, "", today, bool(settings.get("todo", True)))
        group = {**settings, "group": "期限"} if settings.get("group") == "ファイル" else settings
        return {"effects": [panel(tasks, "この文書", group, today, command, False)]}
    if command == "tools.tasks.folder":
        tasks, where = scan(document, settings, today)
        return {"effects": [panel(tasks, where, settings, today, command, True)]}
    if command == "tools.tasks.insert":
        return {"effects": insert(document, params.get("args"), settings, today)}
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

"""PlantUML・Graphviz のブロックを、パソコンに入っているプログラムで SVG にする。

外部のサーバーには送らない。PlantUML の !include などで URL を読む書き方は、描く前に断る。
標準ライブラリだけで動く。やりとりは 1 行 1 件の JSON（プラグインの作り方の 5 章）。
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8", newline="\n")

# 子のプロセスにコンソールの窓を出させない（Windows）
NO_WINDOW = 0x08000000 if os.name == "nt" else 0
TIMEOUT = 8  # アプリは 9 秒で打ち切る

DOT_PLACES = [
    r"C:\Program Files\Graphviz\bin\dot.exe",
    r"C:\Program Files (x86)\Graphviz\bin\dot.exe",
    "/opt/homebrew/bin/dot",
    "/usr/local/bin/dot",
]


def find_dot(settings: dict) -> str | None:
    chosen = (settings.get("dot") or "").strip()
    if chosen:
        return chosen if Path(chosen).is_file() else None
    return shutil.which("dot") or next((place for place in DOT_PLACES if Path(place).is_file()), None)


def find_plantuml(settings: dict) -> tuple[list[str] | None, str]:
    """起こし方と、見つからないときの理由"""
    chosen = (settings.get("plantuml") or "").strip()
    if chosen and not Path(chosen).is_file():
        return None, f"設定の PlantUML「{chosen}」が見つかりません"
    target = chosen or shutil.which("plantuml")
    if not target:
        return None, "PlantUML が見つかりません。plantuml.jar を入手し、このプラグインの「設定…」で場所を指定してください"
    if not target.lower().endswith(".jar"):
        return [target], ""
    java = (settings.get("java") or "").strip() or shutil.which("java")
    if not java or not (Path(java).is_file() or shutil.which(java)):
        return None, "Java が見つかりません。Java を入れるか、このプラグインの「設定…」で場所を指定してください"
    return [java, "-Djava.awt.headless=true", "-Dfile.encoding=UTF-8", "-jar", target], ""


def run(command: list[str], source: str, env: dict | None = None) -> subprocess.CompletedProcess:
    try:
        return subprocess.run(command, input=source.encode("utf-8"), capture_output=True, timeout=TIMEOUT,
                              creationflags=NO_WINDOW, env=env, check=False)
    except subprocess.TimeoutExpired:
        raise ValueError(f"{TIMEOUT} 秒以内に描画が終わりませんでした") from None
    except OSError as error:
        raise ValueError(f"{command[0]} を起動できません（{error}）") from None


def only_svg(output: bytes) -> str:
    text = output.decode("utf-8", "replace")
    start, end = text.find("<svg"), text.rfind("</svg>")
    if start < 0 or end < 0:
        raise ValueError("SVG が出力されませんでした")
    return text[start:end + len("</svg>")]


def first_lines(output: bytes) -> str:
    lines = [line.strip() for line in output.decode("utf-8", "replace").splitlines() if line.strip()]
    return "／".join(lines[:3])


def draw_dot(code: str, settings: dict) -> str:
    dot = find_dot(settings)
    if not dot:
        raise ValueError("Graphviz が見つかりません。Graphviz を入れるか、このプラグインの「設定…」で dot の場所を指定してください")
    font = (settings.get("font") or "").strip()
    fonts = [f"-{part}fontname={font}" for part in "GNE"] if font else []
    result = run([dot, "-Tsvg", *fonts], code)
    if result.returncode != 0:
        raise ValueError(f"Graphviz のエラー: {first_lines(result.stderr) or '理由は出力されませんでした'}")
    return only_svg(result.stdout)


def draw_plantuml(code: str, settings: dict) -> str:
    for line in code.splitlines():
        if re.match(r"\s*!", line) and re.search(r"https?://|from\s+<?http", line, re.IGNORECASE):
            raise ValueError("外部の URL を読む指定（!include など）は使えません。ファイルを手元に置いてください")
    command, reason = find_plantuml(settings)
    if command is None:
        raise ValueError(reason)
    if not re.search(r"^\s*@start", code, re.MULTILINE):
        code = f"@startuml\n{code}\n@enduml"
    env = dict(os.environ)
    dot = find_dot(settings)
    if dot:
        env["GRAPHVIZ_DOT"] = dot
    result = run([*command, "-tsvg", "-pipe", "-charset", "UTF-8"], code + "\n", env)
    # 書き損じのときも、PlantUML は理由を描いた SVG を出す（行が分かるので、そのまま見せる）
    try:
        return only_svg(result.stdout)
    except ValueError:
        raise ValueError(f"PlantUML のエラー: {first_lines(result.stderr) or '理由は出力されませんでした'}") from None


CACHE: dict[tuple, str] = {}


def render(params: dict) -> dict:
    language, code, settings = params.get("language"), params.get("code") or "", params.get("settings") or {}
    key = (language, code, json.dumps(settings, sort_keys=True))
    if key not in CACHE:
        svg = draw_dot(code, settings) if language in ("dot", "graphviz") else draw_plantuml(code, settings)
        if len(CACHE) >= 64:
            CACHE.pop(next(iter(CACHE)))
        CACHE[key] = svg
    return {"svg": CACHE[key]}


def status(settings: dict) -> dict:
    items = []
    dot = find_dot(settings)
    items.append({"type": "text", "text": f"Graphviz（```dot）: {dot or '見つかりません'}"})
    if dot:
        shown = run([dot, "-V"], "")
        items.append({"type": "text", "text": f"　{first_lines(shown.stderr or shown.stdout)}"})
    command, reason = find_plantuml(settings)
    items.append({"type": "text", "text": f"PlantUML（```plantuml）: {command[-1] if command else reason}"})
    if command:
        shown = run([*command, "-version"], "")
        items.append({"type": "text", "text": f"　{first_lines(shown.stdout or shown.stderr)}"})
        if not dot:
            items.append({"type": "text", "text": "　シーケンス図のほかは、Graphviz も必要です"})
    items.append({"type": "text", "text": "場所は「プラグイン › PlantUML・Graphviz の描画 › 設定…」で変えられます"})
    return {"effects": [{"type": "panel", "panel": {"title": "描画に使うプログラム", "items": items}}]}


def handle(request: dict) -> dict:
    params = request.get("params") or {}
    if request.get("method") == "render":
        return render(params)
    if params.get("command") == "tools.diagrams.status":
        return status(params.get("settings") or {})
    raise ValueError(f"知らない操作 {params.get('command')}")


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

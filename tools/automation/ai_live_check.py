"""AI パネルを本物の CLI につないで通す（v4.0.0。受入確認チェックリスト Y-4〜Y-7・Y-11）。

**手で流す確認。CI では流さない**（入力が CLI の提供元へ送られ、利用者の契約の利用量を使う）。

    python tools/automation/ai_live_check.py <写真の置き場> [claude-code|copilot] [mdview の実行ファイル]

- `MDVIEW_AUTOMATION_AI=1` を付けて mdview を起こす（付けないと試験の口は CLI を起こさない）
- 設定は使い捨てのフォルダ（利用者の設定を汚さない）。CLI のログインは済ませておく
- 通すもの: あいさつ・MCP での書き換え（許可の確認に答える）・1 回の「元に戻す」・止める
"""
import json
import os
import sys
import time

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mdview_driver import Mdview  # noqa: E402

for s in (sys.stdout, sys.stderr):
    s.reconfigure(encoding="utf-8")

shots = sys.argv[1]
agent = sys.argv[2] if len(sys.argv) > 2 else "claude-code"
os.makedirs(shots, exist_ok=True)
doc = os.path.join(shots, "sample.md")
with open(doc, "w", encoding="utf-8", newline="\n") as f:
    f.write("# 見出し\n\n本文の段落です。\n")


def ai(app):
    return app.state()["ai"]


def wait_turn(app, allow=True, timeout=240):
    """答えが終わるまで待つ。許可の確認には答える。"""
    end = time.time() + timeout
    answered = []
    time.sleep(1.0)
    while time.time() < end:
        st = ai(app)
        if st["pending"]:
            req = st["pending"][0]
            options = req["options"]
            pick = next((o for o in options if o.startswith("allow") and "session" not in o and "always" not in o), options[0]) if allow else options[-1]
            print("  許可の確認:", req["tool"], req["summary"][:80], "→", pick)
            answered.append(req["tool"])
            app.request("ai", action="answer", value=pick)
            time.sleep(0.5)
            continue
        if not st["busy"]:
            return st, answered
        time.sleep(0.5)
    raise TimeoutError("答えが終わらない")


def last(st, kind):
    items = [e for e in st["entries"] if e["kind"] == kind]
    return items[-1] if items else None


env = {"MDVIEW_AUTOMATION_AI": "1"}
exe = sys.argv[3] if len(sys.argv) > 3 else os.path.join(
    REPO, "target", "debug", "mdview.exe" if os.name == "nt" else "mdview"
)
results = {}
with Mdview(exe, doc, timeout=60.0, env=env) as app:
    app.set_setting("ai_agent", agent)
    app.set_setting("ai_panel_enabled", "true")
    app.set_setting("ai_consent_at", "2026-12-15 10:00")
    # v4.1.0 から同意は質問先ごと
    app.set_setting("ai_agents", agent)
    app.set_setting("ai_consents", f"{agent}=2026-12-15 10:00")
    app.key("Ctrl+Shift+A")
    app.request("ai", action="probe")
    for _ in range(60):
        st = ai(app)
        if st["auth"] not in ("Checking", "Unknown") or (agent == "copilot" and st["version"]):
            break
        time.sleep(0.5)
    print("版:", st["version"], "/ 認証:", st["auth"])
    results["probe"] = st["auth"]

    # 1. あいさつ
    app.request("ai", action="send", value="「こんにちは」とだけ返してください。")
    st, _ = wait_turn(app)
    a = last(st, "assistant")
    print("1 答え:", a and a["text"][:60], "| 誤り:", [e["text"][:120] for e in st["entries"] if e["kind"] == "error"])
    results["hello"] = bool(a and "こんにちは" in a["text"])

    # 2. MCP で書き換え
    app.request("ai", action="send", value="mdview の MCP の道具（replace_range など）を使って、開いている文書の 3 行目「本文の段落です。」を「書き換えた段落です。」に置き換えてください。ファイルを直接編集する道具は使わないでください。")
    st, answered = wait_turn(app)
    text = app.text()
    print("2 道具:", [(e["name"], e["state"]) for e in st["entries"] if e["kind"] == "tool"][-4:], "| 許可:", answered)
    print("2 本文:", repr(text))
    print("2 誤り:", [e["text"][:160] for e in st["entries"] if e["kind"] == "error"])
    results["edit"] = "書き換えた段落です。" in text
    app.screenshot(os.path.join(shots, "e2e-edit.png"))
    if results["edit"]:
        app.key("Ctrl+Z")
        time.sleep(0.5)
        results["undo_once"] = app.text() == "# 見出し\n\n本文の段落です。\n"
        print("2 元に戻す 1 回:", repr(app.text()))

    # 3. 止める
    app.request("ai", action="send", value="1 から 300 までの数を、1 行に 1 つずつ書いてください。道具は使わないでください。")
    for _ in range(120):
        st = ai(app)
        a = last(st, "assistant")
        if a and a.get("streaming") and len(a["text"]) > 10:
            break
        time.sleep(0.25)
    app.request("ai", action="stop")
    st, _ = wait_turn(app, timeout=60)
    tail = st["entries"][-3:]
    print("3 末尾:", [(e["kind"], e.get("text", "")[:40]) for e in tail])
    results["stop_no_error"] = not any(e["kind"] == "error" for e in tail)
    app.screenshot(os.path.join(shots, "e2e-stop.png"))
    print("走っている:", ai(app)["running"])

print("結果:", json.dumps(results, ensure_ascii=False))
sys.exit(0 if all(v for k, v in results.items() if k != "probe") else 1)

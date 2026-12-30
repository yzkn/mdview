"""AI パネルの質問先とモデルの切り替えを、本物の CLI で通す（v4.1.0。受入確認チェックリスト Z-4〜Z-6）。

**手で流す確認。CI では流さない**（入力が CLI の提供元へ送られ、利用者の契約の利用量を使う）。

    python tools/automation/ai_switch_check.py <写真の置き場> [mdview の実行ファイル]

- Claude Code と GitHub Copilot CLI の両方にログインしておく
- 設定は使い捨てのフォルダ（利用者の設定を汚さない）。`MDVIEW_AUTOMATION_AI=1` を付けて起こす
- 通すもの: Claude Code → Copilot（直近のやりとりを添える・モデルの一覧）→ Copilot のモデルを変える
  → Claude Code に戻してモデルを sonnet にする（起動し直して会話を続ける）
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
os.makedirs(shots, exist_ok=True)
doc = os.path.join(shots, "sample.md")
with open(doc, "w", encoding="utf-8", newline="\n") as f:
    f.write("# 見出し\n\n本文の段落です。\n")


def ai(app):
    return app.state()["ai"]


def wait_turn(app, timeout=240):
    """答えが終わるまで待つ。許可の確認には「拒否」で答える（この確認では道具を使わせない）。"""
    end = time.time() + timeout
    time.sleep(1.0)
    while time.time() < end:
        st = ai(app)
        if st["pending"]:
            req = st["pending"][0]
            print("  許可の確認（拒否する）:", req["tool"], req["summary"][:80])
            app.request("ai", action="answer", value=req["options"][-1])
            time.sleep(0.5)
            continue
        if not st["busy"]:
            return st
        time.sleep(0.5)
    raise TimeoutError("答えが終わらない")


def since(st, start):
    return st["entries"][start:]


def show(label, entries):
    for e in entries:
        if e["kind"] in ("speaker", "notice", "error", "assistant"):
            print(f"  {label} {e['kind']}: {e.get('text', '')[:160]!r}")


def kinds(entries, kind):
    return [e["text"] for e in entries if e["kind"] == kind]


def send(app, text):
    start = len(ai(app)["entries"])
    app.request("ai", action="send", value=text)
    st = wait_turn(app)
    return st, since(st, start)


env = {"MDVIEW_AUTOMATION_AI": "1"}
exe = sys.argv[2] if len(sys.argv) > 2 else os.path.join(
    REPO, "target", "debug", "mdview.exe" if os.name == "nt" else "mdview"
)
results = {}
with Mdview(exe, doc, timeout=60.0, env=env) as app:
    app.set_setting("ai_panel_enabled", "true")
    app.set_setting("ai_agent", "claude-code")
    app.set_setting("ai_agents", "claude-code,copilot")
    app.set_setting("ai_consents", "claude-code=2026-12-17 10:00|copilot=2026-12-17 10:00")
    app.key("Ctrl+Shift+A")
    time.sleep(1.0)
    print("質問先:", [(a["key"], a["consented"]) for a in ai(app)["agents"]])

    # 1. Claude Code に合言葉を伝える
    st, new = send(app, "合言葉は「りんご」です。「了解」とだけ返してください。道具は使わないでください。")
    show("1", new)
    speaker = kinds(new, "speaker")
    results["claude_answer"] = bool(kinds(new, "assistant")) and not kinds(new, "error")
    results["claude_speaker"] = any("Claude" in s for s in speaker)

    # 2. Copilot に切り替えて合言葉を聞く（直近のやりとりが添えられる）
    app.request("ai", action="target", value="copilot")
    time.sleep(0.5)
    st = ai(app)
    print("2 質問先:", st["target"])
    st, new = send(app, "直前の会話で伝えた合言葉を、その語だけで答えてください。道具は使わないでください。")
    show("2", new)
    results["copilot_shared"] = any("直近のやりとりを添えました" in n for n in kinds(new, "notice"))
    results["copilot_recalls"] = any("りんご" in a for a in kinds(new, "assistant"))
    results["copilot_no_error"] = not kinds(new, "error")
    models = st["models"]
    print("2 モデル:", st["model"], "/ 一覧:", models)
    results["copilot_models"] = bool(models)
    app.screenshot(os.path.join(shots, "switch-copilot.png"))

    # 3. Copilot のモデルを変える。Copilot CLI 1.0.128 は ACP でモデルの一覧を返さないので、
    #    起動の引数 `--model` で渡す（一覧は既定・auto・設定の正式名）。契約で使えるモデルは
    #    組織ごとに違うため、3a は使えないモデルで誤りから戻れること、3b は auto で切り替わることを見る
    acp_listed = "auto" not in models
    print("3 ACP でモデルの一覧が届いた:", acp_listed)
    unavailable = os.environ.get("AI_CHECK_UNAVAILABLE_MODEL", "claude-haiku-4.5")
    app.request("ai", action="model", value=unavailable)
    time.sleep(1.0)
    st, new = send(app, "「はい」とだけ返してください。道具は使わないでください。")
    show("3a", new)
    results["copilot_bad_model_reported"] = any("not available" in e or unavailable in e for e in kinds(new, "error")) or bool(kinds(new, "assistant"))
    results["copilot_bad_model_not_stuck"] = not ai(app)["busy"]
    pick = os.environ.get("AI_CHECK_MODEL", "auto")
    app.request("ai", action="model", value=pick)
    time.sleep(1.0)
    print("3b 選んだモデル:", pick, "→ 状態:", ai(app)["model"])
    st, new = send(app, "合言葉を、その語だけで答えてください。道具は使わないでください。")
    show("3b", new)
    results["copilot_model_switched"] = ai(app)["model"] == pick and not kinds(new, "error")
    results["copilot_model_in_speaker"] = any(pick in s for s in kinds(new, "speaker"))
    results["copilot_recalls_after_switch"] = any("りんご" in a for a in kinds(new, "assistant"))
    app.screenshot(os.path.join(shots, "switch-copilot-model.png"))

    # 4. Claude Code に戻し、モデルを sonnet にする
    app.request("ai", action="target", value="claude-code")
    app.request("ai", action="model", value="sonnet")
    time.sleep(0.5)
    print("4 質問先:", ai(app)["target"], "/ モデル:", ai(app)["model"])
    st, new = send(app, "最初に伝えた合言葉と、そのあと Copilot に頼んだことを、1 行で答えてください。道具は使わないでください。")
    show("4", new)
    results["claude_resumed"] = any("りんご" in a for a in kinds(new, "assistant"))
    results["claude_shared"] = any("直近のやりとりを添えました" in n for n in kinds(new, "notice"))
    results["claude_sonnet_in_speaker"] = any("sonnet" in s.lower() for s in kinds(new, "speaker"))
    results["claude_no_error"] = not kinds(new, "error")
    app.screenshot(os.path.join(shots, "switch-claude-sonnet.png"))

    app.request("ai", action="status")
    time.sleep(0.5)
    app.screenshot(os.path.join(shots, "switch-status.png"))
    print("状態の一覧:", [(a["key"], a["auth"], a["version"], a["running"]) for a in ai(app)["agents"]])

print("結果:", json.dumps(results, ensure_ascii=False))
sys.exit(0 if all(results.values()) else 1)

# プラグインの見本

使い方は [プラグインの作り方](../../doc/プラグインの作り方.md)。フォルダごと設定のフォルダの `plugins` へ写し、
「プラグイン › プラグインを読み込み直す」を押す。

**「既定で無効」の見本は、写しただけでは読み込まない。** 「プラグイン」メニューの「有効にするプラグイン」で名前を押すと有効になる
（`plugin.json` の `"enabledByDefault": false`。切り替えた結果は設定に残る）。

## 書き方の見本（既定で有効）

| フォルダ | 書き方 | 足すもの |
|---|---|---|
| `declarative` | 宣言だけ | 注意の枠・今日の見出し（打鍵 `Ctrl + Alt + N`）・配色「砂浜（見本）」・スニペット `todo` |
| `javascript` | JavaScript | 文字数を数える（`Ctrl + Alt + C`）・大文字にする・パネル・` ```bar ` の横棒グラフ |
| `csharp` | 別のプロセス（C#） | 頭を大文字にする・見出しを数える・` ```csbox ` の枠。先に `dotnet build -c Release` |

## 機能の見本（既定で無効）

| フォルダ | 分類 | 書き方 | 足すもの |
|---|---|---|---|
| `theme-app` | 外観 | 宣言だけ | アプリ全体（画面・編集画面の記法・プレビュー）の配色 6 つ: 夜の海・桜・深い森・セピア・高コントラスト（暗い・明るい） |
| `theme-text` | 外観 | 宣言だけ | 文字の配色 6 つ。画面の地と部品は元の配色（明るい・暗い）のまま、編集画面の記法とプレビューの文字・コードの色だけを変える（落ち着き・鮮やか・色の見分けに配慮 × 明るい地・暗い地） |
| `color-tools` | 外観 | JavaScript | ` ```colors ` の色見本（白・黒の地に対するコントラスト比つき）・選んだ 2 色のコントラスト比・文書の色の一覧・配色の定義の雛形 |
| `lint` | linter | JavaScript | Markdown と、コードブロックの JSON・YAML・TOML・JavaScript・TypeScript・Python・シェル・PowerShell・SQL・CSS/SCSS・HTML・XML・Rust・Go・C#・Dockerfile を検査してパネルに出す（`Ctrl + Alt + L`）。外部のプログラムは使わない簡易版 |
| `lint-external` | linter | 別のプロセス（Python） | パソコンに入っている linter（ruff・shellcheck・yamllint・markdownlint・hadolint・sqlfluff・PSScriptAnalyzer・gofmt・node）でコードブロックを検査する。入っていないものは飛ばす。Python 3.9 以降が要る |
| `text-tools` | 文字列加工 | JavaScript | 全角・半角／半角カナ／ひらがな・カタカナ／英字の大小と camelCase・snake_case・Train-Case・空白区切りなど／行の並べ替え・ランダムな並べ替え・重複の削除・空白の整理／箇条書き・引用・チェックリスト／CSV・TSV と表の変換・表の列そろえ／URL・Base64・HTML のエスケープ／JSON・Unicode のエスケープ／JSON の整形／漢数字と算用数字・ヘボン式ローマ字／桁区切り／括弧で囲む／太字・リンクなどの記法／特殊な空白の挿入／文字の情報。一覧のパネルは `Ctrl + Alt + T`。よく使うものは右クリックのメニューにも出す |

- 配色は、有効にした後で設定の「外観 › 配色」から選ぶ。配色の文字は、地に対するコントラスト比 4.5 以上（コメント・印は 3 以上）にしてある
- `text-tools` は、選んでいる所を変える。選んでいなければ文書全体を変える（表・符号化・Markdown の記法の操作は、選んだ所だけ）
- 右クリックのメニューに足す見本: `text-tools`（URL エンコード・JSON・Unicode のエスケープ・漢数字・ローマ字・表など。選んでいるときだけ押せる）、
  `lint`（選んだ所を検査する・文書を検査する。プレビューの右クリックにも）、`color-tools`（2 色のコントラスト比）
- URL・Base64・HTML のエスケープ、半角カナ、行の並べ替え・重複の削除は、組み込みの「選んだ範囲を変換」にもある。`text-tools` のものは書き方の見本
- `lint` に言語を足すには、`main.js` の `LINTERS` に 1 つ足す。`lint-external` に linter を足すには、`lint_external.py` の `TOOLS` に 1 つ足す

`mdview-plugin.d.ts` は JavaScript の API の型定義（VS Code の補完用）。

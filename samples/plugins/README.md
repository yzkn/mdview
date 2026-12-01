# プラグインの見本

使い方は [プラグインの作り方](../../doc/プラグインの作り方.md)。フォルダごと設定のフォルダの `plugins` へ写し、
「プラグイン › プラグインを読み込み直す」を押す。

| フォルダ | 書き方 | 足すもの |
|---|---|---|
| `declarative` | 宣言だけ | 注意の枠・今日の見出し（打鍵 `Ctrl + Alt + N`）・配色「砂浜（見本）」・スニペット `todo` |
| `javascript` | JavaScript | 文字数を数える（`Ctrl + Alt + C`）・大文字にする・パネル・` ```bar ` の横棒グラフ |
| `csharp` | 別のプロセス（C#） | 頭を大文字にする・見出しを数える・` ```csbox ` の枠。先に `dotnet build -c Release` |

`mdview-plugin.d.ts` は JavaScript の API の型定義（VS Code の補完用）。

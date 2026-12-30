// 文書テンプレートと必須項目の検査。
//
// 入れた文書には目印 <!-- template: 名前 --> を残し、検査のときに、どのテンプレートの文書かを見分ける。
// 見出し 2 が必須の章。「（任意）」の付いた章は、検査では無くてもよい。「（…）」だけの行は、書き方の案内（残っていれば書き残し）。

const BUILTIN = {
  議事録: `# {{title}}

| 項目 | 内容 |
| --- | --- |
| 日時 | {{date}} |
| 場所 | |
| 出席者 | |
| 記録 | {{author}} |

## 議題

1. （議題を記入）

## 決定事項

- （決まったことを、理由とともに記入）

## 議論の内容

（議題ごとに、出た意見と結論を記入）

## アクションアイテム

- [ ] （作業内容） @担当 due:YYYY-MM-DD

## 次回の予定（任意）

（日時と議題を記入）
`,
  設計書: `# {{title}}

| 項目 | 内容 |
| --- | --- |
| 作成日 | {{date}} |
| 作成者 | {{author}} |
| 版 | 0.1 |

## 目的

（この設計で解決する課題を記入）

## 対象範囲

（含むもの・含まないものを記入）

## 前提と制約

- （前提を記入）

## 構成

（全体の構成と、部品の役割を記入）

## 詳細設計

（処理の流れ・データ・インターフェースを記入）

## 検討した代替案

（採用しなかった案と、その理由を記入）

## 非機能要件

（性能・可用性・セキュリティ・運用を記入）

## テスト方針

（確認する観点と方法を記入）

## 未解決の課題（任意）

- （課題と、決める期限を記入）

## 変更履歴

| 版 | 日付 | 変更者 | 内容 |
| --- | --- | --- | --- |
| 0.1 | {{date}} | {{author}} | 初版 |
`,
  障害報告: `# {{title}}

| 項目 | 内容 |
| --- | --- |
| 報告日 | {{date}} |
| 報告者 | {{author}} |
| 発生日時 | |
| 復旧日時 | |
| 影響度 | |

## 概要

（何が起きたかを 2〜3 文で記入）

## 影響範囲

（影響した利用者・機能・件数を記入）

## 経緯

| 日時 | 出来事 |
| --- | --- |
| | |

## 原因

（直接の原因と、それを招いた背景を記入）

## 対応

（復旧のために行ったことを記入）

## 再発防止策

- [ ] （対策） @担当 due:YYYY-MM-DD

## 学んだこと（任意）

（うまくいったこと・改善できることを記入）
`,
  "ADR（設計判断の記録）": `# {{title}}

- 日付: {{date}}
- 記録者: {{author}}
- 状態: 提案

## 背景

（判断が必要になった状況と制約を記入）

## 決定

（何をするかを、言い切る形で記入）

## 検討した選択肢

### 案 A

（長所と短所を記入）

### 案 B

（長所と短所を記入）

## 影響

（良い影響・悪い影響・必要になる作業を記入）

## 関連資料（任意）

- （リンクを記入）
`,
  手順書: `# {{title}}

| 項目 | 内容 |
| --- | --- |
| 作成日 | {{date}} |
| 作成者 | {{author}} |
| 所要時間 | |

## 目的

（この手順で何ができるかを記入）

## 前提条件

- （必要な権限・ツール・事前の作業を記入）

## 手順

1. （操作を記入）

   （結果の確認方法を記入）

## 完了の確認

- [ ] （確認する項目を記入）

## 元に戻す手順

1. （失敗したときの戻し方を記入）

## トラブルシューティング（任意）

（よくある失敗と対処を記入）
`,
  週報: `# {{title}}

- 報告日: {{date}}
- 報告者: {{author}}

## 今週の成果

- （完了したことを記入）

## 進行中の作業

- （作業と進み具合を記入）

## 課題とリスク

- （困っていること・必要な支援を記入）

## 来週の予定

- （予定を記入）
`,
};

const marker = (name) => `<!-- template: ${name} -->`;

function customTemplates(source) {
  const out = {};
  let name = null;
  for (const line of String(source || "").split("\n")) {
    const head = line.match(/^===\s*(.+?)\s*$/);
    if (head) {
      name = head[1];
      out[name] = "";
    } else if (name !== null) {
      out[name] += line + "\n";
    }
  }
  return out;
}

const templates = () => ({ ...BUILTIN, ...customTemplates(host.settings.get("custom")) });

function today() {
  const now = new Date();
  const two = (n) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
}

/** 見出しを読む（コードブロックの中は見ない）。{ level, title, optional, line } */
function readHeadings(lines) {
  const out = [];
  let fence = null;
  lines.forEach((line, index) => {
    const mark = line.match(/^\s*(`{3,}|~{3,})/);
    if (fence) {
      if (mark && mark[1][0] === fence[0] && mark[1].length >= fence.length) fence = null;
      return;
    }
    if (mark) {
      fence = mark[1];
      return;
    }
    const match = line.match(/^(#{1,6})\s+(.*?)\s*#*\s*$/);
    if (match) out.push({ level: match[1].length, title: normalize(match[2]), optional: /（任意）/.test(match[2]), line: index + 1 });
  });
  return out;
}

/** 章の番号・（任意）・装飾を外して比べる */
const normalize = (title) =>
  title.replace(/（任意）/g, "").replace(/\*\*|__|`/g, "").replace(/^\s*(?:第?\s*\d+(?:[.\-]\d+)*\s*[章節.．、:：]?)\s*/, "").trim();

host.commands.register("tools.doc-template.insert", (values) => {
  const all = templates();
  if (!values) {
    host.ui.showForm({
      title: "テンプレートを挿入",
      submit: "挿入",
      command: "tools.doc-template.insert",
      fields: [
        { key: "name", title: "テンプレート", type: "select", options: Object.keys(all) },
        { key: "title", title: "文書の題名（省略するとテンプレートの名前）" },
        { key: "author", title: "作成者", default: host.settings.get("author") || "" },
        { key: "date", title: "日付", default: today() },
      ],
    });
    return;
  }
  const template = all[values.name];
  if (template === undefined) throw new Error(`テンプレート「${values.name}」がありません`);
  const fill = { title: values.title.trim() || values.name, author: values.author.trim(), date: values.date.trim() };
  const body = `${marker(values.name)}\n\n${template.replace(/\{\{(title|author|date)\}\}/g, (_, key) => fill[key])}`;
  // 空の文書ならそのまま置き、書いてある文書ならキャレットの所に入れる
  if (host.document.getText().trim() === "") host.document.setText(body);
  else host.document.insert(body);
});

host.commands.register("tools.doc-template.check", (values) => {
  const all = templates();
  const text = host.document.getText();
  const lines = text.split("\n").map((line) => line.replace(/\r$/, ""));
  const marked = text.match(/<!--\s*template:\s*(.+?)\s*-->/);
  const name = values ? values.name : marked && marked[1];
  if (!name || all[name] === undefined) {
    host.ui.showForm({
      title: "必須項目を検査",
      description: name ? `テンプレート「${name}」がありません。比べるものを選んでください` : "どのテンプレートの文書として検査するかを選んでください",
      submit: "検査",
      command: "tools.doc-template.check",
      fields: [{ key: "name", title: "テンプレート", type: "select", options: Object.keys(all) }],
    });
    return;
  }

  const issues = [];
  const headings = readHeadings(lines);
  const wanted = readHeadings(all[name].split("\n")).filter((heading) => heading.level === 2);
  for (const heading of wanted) {
    if (!heading.optional && !headings.some((found) => found.title === heading.title)) {
      issues.push({ line: 1, text: `必須の章「${heading.title}」がありません` });
    }
  }
  // 中身の無い章（下の階層の見出しがあれば、そちらで見る）
  headings.forEach((heading, index) => {
    if (heading.level === 1 || heading.optional) return;
    const next = headings[index + 1];
    if (next && next.level > heading.level) return;
    const body = lines.slice(heading.line, next ? next.line - 1 : lines.length).join("\n").replace(/<!--[\s\S]*?-->/g, "");
    if (body.trim() === "") issues.push({ line: heading.line, text: `章「${heading.title}」が空です` });
  });

  const words = String(host.settings.get("placeholders") || "").split("\n").map((word) => word.trim()).filter(Boolean);
  const guides = new Set((all[name].match(/（[^（）]*(?:記入|作業内容|対策)[^（）]*）/g) || []));
  let fence = null;
  lines.forEach((line, index) => {
    const mark = line.match(/^\s*(`{3,}|~{3,})/);
    if (fence) {
      if (mark && mark[1][0] === fence[0] && mark[1].length >= fence.length) fence = null;
      return;
    }
    if (mark) {
      fence = mark[1];
      return;
    }
    const at = index + 1;
    for (const guide of guides) {
      const column = line.indexOf(guide);
      if (column >= 0) issues.push({ line: at, column: column + 1, length: guide.length, text: `書いていない項目: ${guide}` });
    }
    if (line.includes("YYYY-MM-DD")) issues.push({ line: at, column: line.indexOf("YYYY-MM-DD") + 1, length: 10, text: "期限が書かれていません" });
    for (const word of words) {
      // 英字の語は、ほかの語の一部（TODOS など）を拾わない
      const pattern = new RegExp(/^\w+$/.test(word) ? `\\b${word}\\b` : word.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "g");
      for (const match of line.matchAll(pattern)) {
        issues.push({ line: at, column: match.index + 1, length: word.length, text: `「${word}」が残っています` });
      }
    }
    // 「項目 | 内容」の表で、内容が空の行
    const row = line.match(/^\s*\|\s*([^|]+?)\s*\|\s*\|\s*$/);
    if (row) issues.push({ line: at, text: `表の「${row[1]}」が空です` });
  });

  issues.sort((a, b) => a.line - b.line);
  const items = [{ type: "text", text: issues.length ? `${issues.length} 件の書き残しがあります` : "必須の章はそろっていて、書き残しもありません" }];
  for (const issue of issues.slice(0, 250)) items.push({ type: "link", ...issue, text: `${issue.line} 行目  ${issue.text}` });
  if (issues.length > 250) items.push({ type: "text", text: `ほか ${issues.length - 250} 件` });
  items.push({ type: "separator" }, { type: "button", label: "もう一度検査する", command: "tools.doc-template.check", args: { name } });
  host.ui.showPanel({ title: `必須項目の検査（${name}）`, items });
});

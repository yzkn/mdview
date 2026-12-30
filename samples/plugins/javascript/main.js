// 見本のプラグイン（JavaScript）。使える API は ../mdview-plugin.d.ts と doc/プラグインの作り方.md を参照。
// @ts-check
/// <reference path="../mdview-plugin.d.ts" />

// 文字数を数える（許可: document.read）
mdview.commands.register("sample.javascript.count", () => {
  const text = mdview.document.getText();
  const lines = text.length === 0 ? 0 : text.split("\n").length;
  // 空白と改行を除いた字数（サロゲートペアは 1 字として数える）
  const chars = [...text.replace(/\s/g, "")].length;
  mdview.ui.notify(`${chars} 字（空白を除く）・${lines} 行`);
});

// 選んだ英字を大文字にする（許可: document.read・document.write）
mdview.commands.register("sample.javascript.upper", () => {
  const selection = mdview.document.getSelection();
  if (selection === "") {
    mdview.ui.notify("大文字にする所を選んでください");
    return;
  }
  mdview.document.replaceSelection(selection.toUpperCase());
});

// パネルを出す（ボタンは同じプラグインの操作を動かす）
mdview.commands.register("sample.javascript.panel", () => {
  mdview.ui.showPanel({
    title: "見本のパネル",
    items: [
      { type: "text", text: `${mdview.app.name} ${mdview.app.version}（API ${mdview.app.apiVersion}）` },
      { type: "separator" },
      { type: "button", label: "文字数を数える", command: "sample.javascript.count" },
      { type: "button", label: "大文字にする", command: "sample.javascript.upper" },
    ],
  });
});

// ```bar のブロックを横棒のグラフにする。1 行に「名前: 数」
mdview.preview.registerCodeBlock("bar", (code) => {
  const rows = code
    .split("\n")
    .map((line) => line.match(/^\s*(.+?)\s*[:：]\s*(-?\d+(?:\.\d+)?)\s*$/))
    .filter((match) => match !== null)
    .map((match) => ({ label: match[1], value: Number(match[2]) }));
  if (rows.length === 0) {
    throw new Error("「名前: 数」の行がありません");
  }
  const max = Math.max(...rows.map((row) => row.value), 1);
  const escape = (text) =>
    text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  const rowHeight = 28;
  const labelWidth = 120;
  const barWidth = 360;
  const height = rows.length * rowHeight + 16;
  const bars = rows
    .map((row, index) => {
      const y = 8 + index * rowHeight;
      const width = Math.max(0, (row.value / max) * barWidth);
      return [
        `<text x="${labelWidth - 8}" y="${y + 18}" text-anchor="end" font-size="14" fill="#333">${escape(row.label)}</text>`,
        `<rect x="${labelWidth}" y="${y + 4}" width="${width}" height="${rowHeight - 10}" rx="3" fill="#4a7fd6"/>`,
        `<text x="${labelWidth + width + 6}" y="${y + 18}" font-size="13" fill="#555">${row.value}</text>`,
      ].join("");
    })
    .join("");
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${labelWidth + barWidth + 60}" height="${height}">` +
    `<rect width="100%" height="100%" fill="#ffffff"/>${bars}</svg>`;
});

console.log("見本（JavaScript）を読み込みました");

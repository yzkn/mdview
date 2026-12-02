// プラグインのスクリプト（main.js）から使える API（apiVersion 1）の型定義。
// main.js の先頭に `/// <reference path="../mdview-plugin.d.ts" />` と書くと、VS Code で補完と型の確認が効く。
// 説明は doc/プラグインの作り方.md。

declare namespace mdview {
  /** アプリの名前・版数 */
  const app: {
    readonly name: string;
    readonly version: string;
    readonly apiVersion: 1;
  };

  namespace commands {
    /**
     * 操作を受け持つ関数を登録する。id は plugin.json の contributes.commands の id。
     * 関数は async でもよい（待てるのは Promise だけ。タイマー・ネットワークは無い）。
     */
    function register(id: string, handler: () => void | Promise<void>): void;
  }

  namespace document {
    /** 文書全体（許可: document.read） */
    function getText(): string;
    /** 選んでいる文字（選んでいなければ空。許可: document.read） */
    function getSelection(): string;
    /** 開いているファイルの道筋（無題なら null。許可: document.read） */
    function getPath(): string | null;
    /**
     * 選んでいる所を置き換え、置き換えた所を選んだままにする（組み込みの「選んだ範囲を変換」と同じ）。
     * 選んでいなければキャレットの所に入れる。許可: document.write
     */
    function replaceSelection(text: string): void;
    /** キャレットの所に入れる（選んでいればそこを置き換える）。入れた後は選ばない。許可: document.write */
    function insert(text: string): void;
    /** 文書全体を置き換える（許可: document.write） */
    function setText(text: string): void;
  }

  type PanelItem =
    | { type: "text"; text: string }
    | { type: "separator" }
    | { type: "button"; label: string; command: string };

  namespace ui {
    /** 知らせに出す */
    function notify(text: string): void;
    /** 本文の上にパネルを出す。ボタンの command は同じプラグインの操作の id */
    function showPanel(panel: { title?: string; items: PanelItem[] }): void;
  }

  namespace preview {
    /**
     * ```<language> のブロックを描く関数を登録する。SVG の文字列を返す（Promise でもよい）。
     * language は plugin.json の contributes.codeBlocks に書いたもの。描く関数は文書に触れられない。
     */
    function registerCodeBlock(
      language: string,
      render: (code: string) => string | Promise<string>
    ): void;
  }
}

/** ログ（プラグイン › スクリプトのログを見る） */
declare const console: {
  log(...values: unknown[]): void;
  info(...values: unknown[]): void;
  warn(...values: unknown[]): void;
  error(...values: unknown[]): void;
};

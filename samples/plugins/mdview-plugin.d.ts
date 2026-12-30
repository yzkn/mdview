// プラグインのスクリプト（main.js）から使える API（apiVersion 2 まで。「API 2」のものは plugin.json に "apiVersion": 2 と書く）の型定義。
// main.js の先頭に `/// <reference path="../mdview-plugin.d.ts" />` と書くと、VS Code で補完と型の確認が効く。
// 説明は doc/プラグインの作り方.md。

/** アプリの名前によらない入口（API 2）。中身は mdview と同じ */
declare const host: typeof mdview;

declare namespace mdview {
  /** アプリの名前・版数 */
  const app: {
    readonly name: string;
    readonly version: string;
    readonly apiVersion: number;
  };

  namespace commands {
    /**
     * 操作を受け持つ関数を登録する。id は plugin.json の contributes.commands の id。
     * 関数は async でもよい（待てるのは Promise だけ。タイマー・ネットワークは無い）。
     * 引数は、フォームの値かボタンの args（メニュー・打鍵から動かしたときは undefined。API 2）。
     */
    function register(id: string, handler: (args?: any) => void | Promise<void>): void;
  }

  namespace document {
    /** 文書全体（許可: document.read） */
    function getText(): string;
    /** 選んでいる文字（選んでいなければ空。許可: document.read） */
    function getSelection(): string;
    /** 開いているファイルの道筋（無題なら null。許可: document.read） */
    function getPath(): string | null;
    /** キャレットの位置（1 始まり。column は文字列の位置 + 1。許可: document.read。API 2） */
    function getCaret(): { line: number; column: number };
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
    /** args は操作の関数の引数になる（API 2） */
    | { type: "button"; label: string; command: string; args?: unknown }
    /** 押すとその行へ移る。path があれば、そのファイルを別のウィンドウで開く（API 2） */
    | { type: "link"; text: string; line: number; column?: number; length?: number; path?: string };

  /** 入力フォームと contributes.settings の欄（API 2） */
  interface Field {
    key: string;
    title: string;
    /** 省略すると string。file・saveFile・folder の値はパスの文字列 */
    type?: "string" | "multiline" | "number" | "boolean" | "select" | "file" | "saveFile" | "folder";
    default?: string | number | boolean;
    description?: string;
    /** select の選択肢 */
    options?: string[];
    /** file・saveFile の拡張子（点は付けない） */
    extensions?: string[];
  }

  namespace ui {
    /** 知らせに出す */
    function notify(text: string): void;
    /** 本文の上にパネルを出す。ボタンの command は同じプラグインの操作の id */
    function showPanel(panel: { title?: string; items: PanelItem[] }): void;
    /** 入力フォームを出す。決定すると、同じプラグインの操作 command を、値を引数にして動かす（API 2） */
    function showForm(form: {
      title?: string;
      description?: string;
      fields: Field[];
      submit?: string;
      command: string;
    }): void;
  }

  namespace editor {
    /** その行へ移る。length があれば選ぶ。変更を当てた後に移る（API 2） */
    function revealLine(line: number, column?: number, length?: number): void;
  }

  namespace settings {
    /** contributes.settings の値。変えていない欄は既定値（API 2） */
    function get(key: string): any;
    function all(): Record<string, any>;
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

# 手を入れた外部クレート

`Cargo.toml` の `[patch.crates-io]` で、crates.io の版の代わりに使う。

## iced_wgpu 0.14.0（MIT）

Windows でウィンドウを透過させる Acrylic（「ウィンドウの背景」の設定）のために、`src/window/compositor.rs` だけを変えた。変えた所には `PATCH(acrylic)` の印がある。

- DX12 の描画先を、環境変数 `WGPU_DX12_PRESENTATION_SYSTEM` で選べるようにした。上流は既定値（不透明）しか wgpu に渡さない
- 透過できる描画先では、アルファの形式に `PreMultiplied` を選ぶ。上流の優先順では `PostMultiplied` が選ばれ、スワップチェーンを作れずに異常終了する

環境変数が無ければ、動作は上流と同じ。

iced を上げるときは、上流が描画先を選べるようになっていればこのフォルダーと `[patch.crates-io]` を消す。なっていなければ、新しい版のソースに同じ変更を当て直す。

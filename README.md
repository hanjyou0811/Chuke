## GameBoy Emulator written in Rust.  
  
Bootrom → [here.](https://github.com/take44444/Gameboy-free_bootrom.git)

## ブラウザ版

`web/` に、wasmでブラウザから遊べるパッケージがあります。`wasm-bindgen` のCLIは、`web/Cargo.toml` と同じ版を使います。

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.129

cargo build -p chuke-web --release --target wasm32-unknown-unknown
wasm-bindgen --target web --out-name gb_web --out-dir web/pkg \
    target/wasm32-unknown-unknown/release/chuke_web.wasm

python3 -m http.server 8080 --directory web
```

http://localhost:8080 を開いて、ROMを選ぶと遊べます。セーブデータはブラウザに保存されます。

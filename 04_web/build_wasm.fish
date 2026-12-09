#!/usr/bin/env -S fish --no-config
# builds the analysis wasm module into 04_web/output/web/pkg
# usage from the workspace root: 04_web/build_wasm.fish
set root (path dirname (path dirname (path resolve (status filename))))
if not set -q IN_NIX_SHELL
    exec nix develop $root -c fish --no-config $root/04_web/build_wasm.fish $argv
end
set pkg $root/04_web/output/web/pkg
cd $root/01_analyze/beat_model
cargo build --quiet --release --target wasm32-unknown-unknown --lib; or exit 1
rm -rf $pkg
wasm-bindgen --target web --out-dir $pkg target/wasm32-unknown-unknown/release/beat_model.wasm; or exit 1
wasm-opt -O3 --strip-debug --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals --enable-reference-types --enable-simd $pkg/beat_model_bg.wasm -o $pkg/beat_model_bg.wasm; or exit 1
printf 'beat_model_bg.wasm %.1f MB\n' (math (stat -c %s $pkg/beat_model_bg.wasm) / 1000000)

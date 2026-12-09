#!/usr/bin/env -S fish --no-config
# assembles the whole website into 04_web/output/web, ready to copy into ~/website/rhyme-game
# usage from the workspace root: 04_web/build_site.fish
set root (path dirname (path dirname (path resolve (status filename))))
if not set -q IN_NIX_SHELL
    exec nix develop $root -c fish --no-config $root/04_web/build_site.fish $argv
end
cd $root
set web 04_web/output/web
for need in 02_corpus/output/rhymes.json 04_web/output/beat_this_final0.safetensors
    test -e $need; or begin; echo "missing $need, run its stage first"; exit 1; end
end

# the analysis module, into $web/pkg
04_web/build_wasm.fish; or exit 1

# the game, plus the gl.js loader from the exact miniquad version it was built against
cargo build --quiet --release --target wasm32-unknown-unknown --manifest-path 03_game/Cargo.toml; or exit 1
wasm-opt -O3 --strip-debug --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals 03_game/target/wasm32-unknown-unknown/release/rhyme_game.wasm -o $web/rhyme_game.wasm; or exit 1
set miniquad (cargo metadata --format-version 1 --manifest-path 03_game/Cargo.toml | python3 -I -c 'import json,sys,os; print(next(os.path.dirname(p["manifest_path"]) for p in json.load(sys.stdin)["packages"] if p["name"] == "miniquad"))')
cp $miniquad/js/gl.js $web/gl.js

cp 04_web/site/index.html 04_web/site/style.css 04_web/site/worker.js 04_web/site/licenses.txt $web/
# stored analyses are tagged with this, so any change to the analysis code or the model invalidates them
set analysis_version (cat $web/pkg/beat_model_bg.wasm 04_web/output/beat_this_final0.safetensors | sha256sum | string sub -l 12)
string replace __ANALYSIS_VERSION__ $analysis_version < 04_web/site/game.js > $web/game.js
cp 02_corpus/output/rhymes.json $web/rhymes.json
cp _shared/schemes.txt $web/schemes.txt
cp 04_web/output/beat_this_final0.safetensors $web/beat_this_final0.safetensors
for f in $web/*.* $web/pkg/*.wasm
    printf '%8.1f KB  %s\n' (math (stat -c %s $f) / 1000) (path basename $f)
end

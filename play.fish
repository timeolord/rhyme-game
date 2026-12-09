#!/usr/bin/env -S fish --no-config
# exports the beat tracker's weights and builds the rhyme corpus if either is missing, then starts the game, which
# finds, analyzes and plays the beats in beats/ itself
# usage: ./play.fish [beat name] [--cpu]
set root (path dirname (path resolve (status filename)))
cd $root

# hop into the dev shell if we aren't already in it
if not set -q IN_NIX_SHELL
    exec nix develop $root -c fish --no-config $root/play.fish $argv
end

# true when the output is missing or older than the script that makes it
function stale -a script output
    not test -e $output; or test (path mtime $script) -gt (path mtime $output)
end

# the weights come from pytorch once; the fixture export needs some beat to cut a spectrogram from
if not test -e 01_analyze/output/beat_this_final0.safetensors
    set audio (string match -rie '\.(?:mp3|wav|flac|ogg)$' -- beats/*)
    if test (count $audio) -eq 0
        echo "no beats found, drop audio files into beats/ first, the weights export needs one"
        exit 1
    end
    python 01_analyze/export_weights.py final0 $audio[1]; or exit 1
end

if stale 02_corpus/build_rhymes.py 02_corpus/output/rhymes.json
    python 02_corpus/build_rhymes.py; or exit 1
end

cargo run --quiet --release --manifest-path 03_game/Cargo.toml -- $argv

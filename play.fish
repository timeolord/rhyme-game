#!/usr/bin/env -S fish --no-config
# analyzes any beats that don't have a grid yet, builds the rhyme corpus if missing, then plays one
# usage: ./play.fish [beat name]
set root (path dirname (path resolve (status filename)))
cd $root

# hop into the dev shell if we aren't already in it
if not set -q IN_NIX_SHELL
    exec nix develop $root -c fish --no-config $root/play.fish $argv
end

set all beats/*
set audio (string match -rie '\.(?:mp3|wav|flac|ogg|m4a|aac|opus)$' -- $all)
if test (count $audio) -eq 0
    echo "no beats found, drop audio files into beats/"
    exit 1
end

# true when the output is missing or older than the script that makes it
function stale -a script output
    not test -e $output; or test (path mtime $script) -gt (path mtime $output)
end

# only analyze beats with no analysis, or one older than analyze.py; delete a beat's output folder to force a redo
set new (for f in $audio; stale 01_analyze/analyze.py 01_analyze/output/(path basename --no-extension $f)/analysis.json; and echo $f; end)
if test (count $new) -gt 0
    python 01_analyze/analyze.py $new; or exit 1
end

if stale 02_corpus/build_rhymes.py 02_corpus/output/rhymes.json
    python 02_corpus/build_rhymes.py; or exit 1
end

set names (path basename --no-extension $audio)
if set -q argv[1]
    set pick $argv[1]
else if test (count $names) -eq 1
    set pick $names[1]
else
    for i in (seq (count $names))
        printf '%2d  %s\n' $i $names[$i]
    end
    read -P "beat number: " n
    if not string match -qr '^\d+$' -- $n; or test $n -lt 1 -o $n -gt (count $names)
        echo "not a beat number: $n"
        exit 1
    end
    set pick $names[$n]
end

set verdict (head -n1 01_analyze/output/$pick/check.md 2>/dev/null)
test "$verdict" = pass; or echo "warning: analysis check for $pick says '$verdict', fix the grid in game with t and the arrows"

cargo run --quiet --release --manifest-path 03_game/Cargo.toml -- $pick

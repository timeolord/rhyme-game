#!/usr/bin/env -S fish --no-config
# renders game frames at exact song times on a headless x server, nothing opens on screen and no audio plays
# usage from the workspace root: _tools/snap.fish <beat name> <out dir> <seconds>...
set root (path dirname (path dirname (path resolve (status filename))))
cd $root
if not set -q IN_NIX_SHELL
    exec nix develop $root -c fish --no-config $root/_tools/snap.fish $argv
end
if test (count $argv) -lt 3
    echo "usage: _tools/snap.fish <beat name> <out dir> <seconds>..."
    exit 1
end
mkdir -p $argv[2]
cargo build --quiet --release --manifest-path 03_game/Cargo.toml; or exit 1
# wayland vars cleared so the game can only reach the virtual x server
env -u WAYLAND_DISPLAY xvfb-run -a -s "-screen 0 1280x800x24" ./03_game/target/release/rhyme_game $argv[1] --snap (path resolve $argv[2]) $argv[3..]
and ls $argv[2]

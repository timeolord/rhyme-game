#!/usr/bin/env -S fish --no-config
# serves 04_web/output/web locally and runs it in chromium on a virtual display with a test beat, then screenshots the game.
# headless chromium is no good here: by default its webgpu is swiftshader on the cpu, and with vulkan forced on
# its workers see no adapter and webgl breaks
# usage from the workspace root: 04_web/check_site.fish <beat file> <screenshot.png>
set root (path dirname (path dirname (path resolve (status filename))))
if not set -q IN_NIX_SHELL
    exec nix develop $root -c fish --no-config $root/04_web/check_site.fish $argv
end
cd $root
set web 04_web/output/web
set beat (path basename $argv[1])
cp $argv[1] $web/$beat; or exit 1
set profile (mktemp -d)
python3 -I -m http.server 8123 --bind 127.0.0.1 --directory $web >/dev/null 2>&1 &
set server $last_pid
# a normal (not headless) chromium on a virtual x display, the closest thing to a real browser that never shows
# up on screen: webgl renders in software there while webgpu gets the real gpu through vulkan. pixel density 2, like a
# high dpi screen, so a blurry canvas shows up in the screenshots
env -u WAYLAND_DISPLAY xvfb-run -a -s "-screen 0 1280x800x24" (nix build --no-link --print-out-paths nixpkgs#chromium)/bin/chromium \
    --remote-debugging-port=9333 --user-data-dir=$profile --no-first-run --no-default-browser-check \
    --enable-unsafe-webgpu --ignore-gpu-blocklist --enable-features=Vulkan --use-vulkan=native \
    --autoplay-policy=no-user-gesture-required --window-size=1000,700 --force-device-scale-factor=2 about:blank >/dev/null 2>&1 &
set browser $last_pid
deno run --allow-net --allow-write 04_web/check_site.js 9333 "http://127.0.0.1:8123/?beat="(string escape --style=url $beat) $argv[2]
set result $status
# killing xvfb-run leaves chromium and xvfb running, so chromium goes by its own profile dir and xvfb-run is left
# to shut its x server down itself once chromium is gone
# (xvfb-run's own command line holds chromium's arguments too, so it is skipped)
for pid in (pgrep -f -- "--user-data-dir=$profile")
    test $pid = $browser; or kill $pid
end
kill $server 2>/dev/null
wait $browser
# chromium takes a moment to let go of its profile
sleep 2
rm -rf $profile $web/$beat
exit $result

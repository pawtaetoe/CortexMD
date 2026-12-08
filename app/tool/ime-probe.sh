#!/usr/bin/env bash
# Types Chinese through a real fcitx5 pinyin engine into the app's editor
# (integration_test/ime_probe_test.dart), inside a private Xvfb + D-Bus session, so the
# desktop's input method, windows and keyring are untouched. Needs Xvfb, xdotool,
# fcitx5 with the pinyin addon and fcitx5-gtk. Prints the probe's IME_ lines.
# Usage: app/tool/ime-probe.sh [log file]
set -euo pipefail
app=$(cd "$(dirname "$0")/.." && pwd)
log=${1:-$(mktemp)}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/fcitx5"
cat >"$work/fcitx5/profile" <<'PROFILE'
[Groups/0]
Name=Default
Default Layout=us
DefaultIM=pinyin

[Groups/0/Items/0]
Name=keyboard-us
Layout=

[Groups/0/Items/1]
Name=pinyin
Layout=

[GroupOrder]
0=Default
PROFILE

unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
# Services the private bus starts (desktop portals, a wallet) keep their data here.
mkdir -p "$work/data"
export XDG_DATA_HOME=$work/data
dbus-run-session -- bash -s "$app" "$work" "$log" <<'SESSION'
set -u
app=$1
work=$2
log=$3
cd "$app"
display=:$((RANDOM % 400 + 100))
Xvfb "$display" -screen 0 1440x900x24 >/dev/null 2>&1 &
xvfb=$!
export DISPLAY=$display
sleep 1
XDG_CONFIG_HOME=$work fcitx5 -d >/dev/null 2>&1
sleep 2
GDK_BACKEND=x11 GTK_IM_MODULE=fcitx IME_PROBE=1 flutter drive --profile -d linux \
  --driver=test_driver/integration_test.dart --target=integration_test/ime_probe_test.dart \
  >"$log" 2>&1 &
drive=$!
# The first run builds the app and its Rust in release.
for _ in $(seq 3000); do grep -q IME_READY "$log" 2>/dev/null && break; sleep 0.2; done
XDG_CONFIG_HOME=$work fcitx5-remote -o
echo "fcitx5 input method: $(XDG_CONFIG_HOME=$work fcitx5-remote -n)"
xdotool search --sync --onlyvisible --class cortexmd windowactivate --sync 2>/dev/null || true
sleep 0.5
xdotool type --delay 120 nihao
sleep 0.5
xdotool key space
sleep 0.5
xdotool type --delay 120 zhongwen
sleep 0.5
xdotool key space
sleep 0.5
xdotool key Return
sleep 0.5
xdotool type --delay 120 ceshi
sleep 0.5
xdotool key space
wait $drive || true
grep -E 'IME_' "$log" | sed 's/^.*\(IME_\)/\1/'
fcitx5-remote -e 2>/dev/null || true
kill $xvfb
SESSION

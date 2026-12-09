#!/usr/bin/env bash
# Types into the app's editor with real X key events (integration_test/input_probe_test.dart):
# Markdown shortcuts, menus, page links and embeds (`[[`, `@`, `![[`), Enter and Backspace
# in to-dos and a paste, each checked in the
# Markdown saved to disk. Runs in a private Xvfb and D-Bus session over a throwaway home,
# so the desktop's display, input method, windows and vault are untouched. With --ime every
# key goes through a real fcitx5 there (GTK's fcitx module, as on a desktop using it), and
# pinyin cases run too. Needs Xvfb and xdotool; --ime needs fcitx5
# with the pinyin addon and fcitx5-gtk. Prints the INPUT_ lines; exits non-zero on a failure.
# Usage: app/tool/input-probe.sh [--ime] [log file]
set -euo pipefail
ime=0
if [[ ${1:-} == --ime ]]; then
  ime=1
  shift
fi
app=$(cd "$(dirname "$0")/.." && pwd)
log=${1:-$(mktemp)}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/fcitx5" "$work/data"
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
export XDG_DATA_HOME=$work/data
dbus-run-session -- bash -s "$app" "$work" "$log" "$ime" <<'SESSION'
set -u
app=$1
work=$2
log=$3
ime=$4
cd "$app"
display=:$((RANDOM % 400 + 100))
while [[ -e /tmp/.X11-unix/X${display#:} ]]; do display=:$((RANDOM % 400 + 100)); done
Xvfb "$display" -screen 0 1440x900x24 >/dev/null 2>&1 &
xvfb=$!
export DISPLAY=$display
sleep 1
if [[ $ime == 1 ]]; then
  XDG_CONFIG_HOME=$work fcitx5 -d >/dev/null 2>&1
  sleep 2
  im=fcitx
else
  im=gtk-im-context-simple
fi
# The probe turns pinyin on and off itself (fcitx5-remote over this private bus).
GDK_BACKEND=x11 GTK_IM_MODULE=$im INPUT_PROBE=1 INPUT_PROBE_DISPLAY=$display \
  INPUT_PROBE_IME=$ime flutter drive --profile -d linux \
  --driver=test_driver/integration_test.dart --target=integration_test/input_probe_test.dart \
  >"$log" 2>&1
status=$?
grep -E 'INPUT_' "$log" | sed 's/^.*\(INPUT_\)/\1/'
[[ $ime == 1 ]] && XDG_CONFIG_HOME=$work fcitx5-remote -e 2>/dev/null
kill $xvfb
exit $status
SESSION

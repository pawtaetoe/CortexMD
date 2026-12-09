#!/usr/bin/env bash
# Types into the app's editor with real X key events (integration_test/input_probe_test.dart):
# Markdown shortcuts, menus, page links and embeds (`[[`, `@`, `![[`), Enter and Backspace
# in to-dos and a paste, each checked in the Markdown saved to disk. Runs in a private Xvfb
# and D-Bus session over a throwaway home, so the desktop's display, input method, windows
# and vault are untouched. With --ime every key goes through a real fcitx5 there (GTK's
# fcitx module, as on a desktop using it), and pinyin cases run too. Needs Xvfb and xdotool;
# --ime needs fcitx5 with the pinyin addon and fcitx5-gtk. Prints the INPUT_ lines; exits
# non-zero on a failure, or after 15 minutes. INPUT_PROBE_TARGET runs another probe in
# integration_test/ the same way (status_tap_probe_test.dart clicks the status chip).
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

# Stops every process left on the private bus (its address read from each process's
# environment, never by name: the desktop's own portals and wallet run on another bus).
stop_bus_processes() {
  local address pid
  [[ -s $work/bus ]] || return 0
  address=$(<"$work/bus")
  for environ in /proc/[0-9]*/environ; do
    pid=${environ#/proc/}
    pid=${pid%/environ}
    [[ $pid == "$$" || $pid == "${BASHPID:-$$}" || ! -r $environ ]] && continue
    if tr '\0' '\n' 2>/dev/null <"$environ" | grep -qxF "DBUS_SESSION_BUS_ADDRESS=$address"; then
      kill "$pid" 2>/dev/null || true
    fi
  done
}
trap 'stop_bus_processes; rm -rf "$work"' EXIT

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
# A session bus with no service directories: nothing (portals, a wallet) starts on demand.
cat >"$work/bus.conf" <<'BUS'
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
BUS

unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
export XDG_DATA_HOME=$work/data
status=0
# The session's own output goes to a file: anything outliving it never holds the caller's
# stdout open.
dbus-run-session --config-file="$work/bus.conf" -- bash -s "$app" "$work" "$log" "$ime" \
  >"$work/session.log" 2>&1 <<'SESSION' || status=$?
set -u
app=$1
work=$2
log=$3
ime=$4
echo "$DBUS_SESSION_BUS_ADDRESS" >"$work/bus"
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
GDK_BACKEND=x11 GTK_IM_MODULE=$im GTK_USE_PORTAL=0 GDK_DEBUG=no-portals INPUT_PROBE=1 \
  INPUT_PROBE_DISPLAY=$display INPUT_PROBE_IME=$ime \
  timeout --kill-after=30s 15m flutter drive --profile -d linux \
  --driver=test_driver/integration_test.dart \
  --target="integration_test/${INPUT_PROBE_TARGET:-input_probe_test.dart}" \
  >"$log" 2>&1
status=$?
[[ $ime == 1 ]] && XDG_CONFIG_HOME=$work fcitx5-remote -e 2>/dev/null
kill $xvfb
# Whatever is still on this bus (by its address, as stop_bus_processes), this shell aside.
for environ in /proc/[0-9]*/environ; do
  pid=${environ#/proc/}
  pid=${pid%/environ}
  [[ $pid == "$$" || $pid == "$BASHPID" || ! -r $environ ]] && continue
  if tr '\0' '\n' 2>/dev/null <"$environ" |
    grep -qxF "DBUS_SESSION_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS"; then
    kill "$pid" 2>/dev/null
  fi
done
exit $status
SESSION
stop_bus_processes
grep -E 'INPUT_' "$log" | sed 's/^.*\(INPUT_\)/\1/' || true
exit "$status"

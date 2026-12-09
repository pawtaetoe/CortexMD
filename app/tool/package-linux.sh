#!/usr/bin/env bash
# Packs the Linux release build with its cortex-extract helper (docs/agent/05-operations.md
# §1) as CortexMD_<version>_linux_x86_64.tar.gz, and as an AppImage too when APPIMAGETOOL
# names appimagetool.
# Needs: `flutter build linux --release` in app/ and
# `cargo build --release -p vault-core --bin cortex-extract` at the root.
# Usage: app/tool/package-linux.sh <version> <out folder>
set -euo pipefail

if [ $# -ne 2 ]; then
  echo "Usage: $0 <version> <out folder>" >&2
  exit 2
fi
version=$1
out=$(mkdir -p "$2" && cd "$2" && pwd)
app=$(cd "$(dirname "$0")/.." && pwd)
bundle=$app/build/linux/x64/release/bundle
helper=$app/../target/release/cortex-extract
name=CortexMD_${version}_linux_x86_64

if [ ! -x "$bundle/cortexmd" ]; then
  echo "No release build in $bundle: run flutter build linux --release first." >&2
  exit 1
fi
if [ ! -x "$helper" ]; then
  echo "No $helper: run cargo build --release -p vault-core --bin cortex-extract first." >&2
  exit 1
fi

# vault-core looks for the helper beside the app; without it attachments are found by name only.
cp "$helper" "$bundle/"
tar -C "$bundle/.." --transform "s,^bundle,CortexMD," -czf "$out/$name.tar.gz" bundle
echo "Wrote $out/$name.tar.gz"

if [ -n "${APPIMAGETOOL:-}" ]; then
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  appdir=$work/CortexMD.AppDir
  cp -r "$bundle" "$appdir"
  ln -s cortexmd "$appdir/AppRun"
  cp "$app/linux/packaging/md.cortex.app.desktop" "$app/linux/packaging/cortexmd.png" "$appdir/"
  # Runs without FUSE, which CI runners lack.
  APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 "$APPIMAGETOOL" --no-appstream "$appdir" "$out/$name.AppImage"
  echo "Wrote $out/$name.AppImage"
fi

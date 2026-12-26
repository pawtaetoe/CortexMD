#!/usr/bin/env bash
# Writes latest.json and latest.json.sig for a release's desktop packages, signed, and attaches
# both to the release. The CI workflow's release-manifest job runs it.
# Needs: VERSION, TAG, SIGNING_KEY, GH_TOKEN, GITHUB_REPOSITORY and RUNNER_TEMP set.
# Usage: app/tool/release-manifest.sh, from the repository root.
set -e

setup="CortexMD_${VERSION}_windows_x64_setup.exe"
appimage="CortexMD_${VERSION}_linux_x86_64.AppImage"
assets="$RUNNER_TEMP/assets"
gh release download "$TAG" --dir "$assets" --pattern "$setup" --pattern "$appimage"
base="https://github.com/$GITHUB_REPOSITORY/releases/download/$TAG"
asset() {
  jq -n --arg url "$base/$1" \
    --arg sha256 "$(sha256sum "$assets/$1" | cut -d' ' -f1)" \
    --argjson size "$(stat -c %s "$assets/$1")" \
    '{url: $url, sha256: $sha256, size: $size}'
}
jq -n --arg version "$VERSION" \
  --arg page "https://github.com/$GITHUB_REPOSITORY/releases/tag/$TAG" \
  --argjson linux "$(asset "$appimage")" --argjson windows "$(asset "$setup")" \
  '{version: $version, release_page: $page,
    platforms: {"linux-x86_64": $linux, "windows-x86_64": $windows}}' > latest.json
key="$RUNNER_TEMP/updater-key.pem"
trap 'rm -f "$key"' EXIT
(umask 077 && printf '%s\n' "$SIGNING_KEY" > "$key")
# A key whose public half isn't the app's would sign manifests no app accepts.
public=$(openssl pkey -in "$key" -pubout -outform DER | base64 -w0)
if ! grep -qF "\"$public\"" crates/app-core/src/updater.rs; then
  echo "::error::UPDATER_SIGNING_KEY isn't the key whose public half is in crates/app-core/src/updater.rs."
  exit 1
fi
openssl pkeyutl -sign -rawin -inkey "$key" -in latest.json -out "$RUNNER_TEMP/latest.sig"
openssl pkey -in "$key" -pubout -out "$RUNNER_TEMP/public.pem"
openssl pkeyutl -verify -rawin -pubin -inkey "$RUNNER_TEMP/public.pem" \
  -in latest.json -sigfile "$RUNNER_TEMP/latest.sig"
base64 -w0 "$RUNNER_TEMP/latest.sig" > latest.json.sig
gh release upload "$TAG" latest.json latest.json.sig

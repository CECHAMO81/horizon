#!/usr/bin/env bash
# Packages the macOS launcher: Horizon.app (the binary, Info.plist, the icon, and this fork's
# bundled patched game folder), signed, then the two release assets,
# horizon-launcher-macos-ARCH.zip and horizon-launcher-macos-ARCH.dmg (the installer: the app and an
# Applications link over a background, to drag one onto the other). ARCH is the binary's: arm64
# (Apple Silicon, the default) or x64 (Intel).
#
#   packaging/macos/package.sh BINARY VERSION OUTDIR [arm64|x64] [BUNDLE]
#
# BUNDLE is this fork's complete bundled patched game folder (HORIZON_CLIENT_BUNDLE overrides it).
# By default it is the `horizon-client` folder beside BINARY. It is required: a packaged launcher
# without its matching patched client refuses to start the game. It sits beside the launcher in
# Horizon.app/Contents/MacOS/horizon-client, with a nested signed Horizon.app for the game.
#
# Needs macOS (ditto, codesign, hdiutil) and dmgbuild (pip install dmgbuild==1.6.5; $DMGBUILD
# names it if it isn't on PATH). Signing: ad hoc by default, which needs no Apple account. With
# MACOS_SIGN_IDENTITY set to a "Developer ID Application: …" identity (in $MACOS_SIGN_KEYCHAIN
# when set), the nested game bundle and the outer app are signed with the hardened runtime and a
# timestamp, and with MACOS_NOTARY_PROFILE too, both are notarized and stapled (keychain.sh unlock
# sets the two; see packaging/macos/README.md).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
binary=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
version=$2
out=$(mkdir -p "$3" && cd "$3" && pwd)
arch=${4:-arm64}
case "$arch" in
  arm64) cpu=arm64 ;;
  x64) cpu=x86_64 ;;
  *) echo "unknown architecture $arch (arm64 or x64)" >&2; exit 1 ;;
esac
if [[ -n "${5:-}" ]]; then
  bundle=$5
elif [[ -n "${HORIZON_CLIENT_BUNDLE:-}" ]]; then
  bundle=$HORIZON_CLIENT_BUNDLE
else
  bundle=$(dirname "$binary")/horizon-client
fi
[[ -d "$bundle" ]] || {
  echo "error: the bundled patched game folder $bundle is missing (pass BUNDLE or set HORIZON_CLIENT_BUNDLE)" >&2
  exit 1
}
bundle=$(cd "$bundle" && pwd)
for name in horizon-client horizon-ctl horizon-prepare horizon-server horizon-wasm-std.wasm .installed; do
  [[ -f "$bundle/$name" ]] || {
    echo "error: incomplete bundled game folder $bundle: $name is missing" >&2
    exit 1
  }
done
# The asset names say which Macs the programs run on: every program must be built for that processor.
[[ "$(lipo -archs "$binary")" == "$cpu" ]] || { echo "$binary is $(lipo -archs "$binary"), not $cpu" >&2; exit 1; }
for name in horizon-client horizon-ctl horizon-prepare horizon-server; do
  [[ "$(lipo -archs "$bundle/$name")" == "$cpu" ]] ||
    { echo "$bundle/$name is $(lipo -archs "$bundle/$name"), not $cpu" >&2; exit 1; }
done
zip=horizon-launcher-macos-$arch.zip
dmg=$out/horizon-launcher-macos-$arch.dmg
app=$out/Horizon.app
bundle_dir=$app/Contents/MacOS/horizon-client
nested=$bundle_dir/Horizon.app

identity=${MACOS_SIGN_IDENTITY:--}
keychain=()
[[ -n "${MACOS_SIGN_KEYCHAIN:-}" ]] && keychain=(--keychain "$MACOS_SIGN_KEYCHAIN")
sign_code() {
  if [[ "$identity" == "-" ]]; then
    codesign --force --sign - "$@"
  else
    codesign --force --options runtime --timestamp ${keychain[@]+"${keychain[@]}"} --sign "$identity" "$@"
  fi
}

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/horizon-launcher"
chmod 755 "$app/Contents/MacOS/horizon-launcher"
cp "$here/../icons/horizon.icns" "$app/Contents/Resources/horizon.icns"
# The licence, notices and playing notes travel inside the app as well.
cp "$here/../../LICENSE" "$here/../../THIRD_PARTY_NOTICES.md" "$app/Contents/Resources/"
cp "$here/../../packaging/PLAY.txt" "$app/Contents/Resources/PLAY.txt"
cp -a "$here/../../LICENSES" "$app/Contents/Resources/LICENSES"
sed "s/@VERSION@/$version/g" "$here/Info.plist" > "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"
plutil -lint "$app/Contents/Info.plist"

# The bundled patched game folder, beside the launcher where backend.rs finds it.
cp -a "$bundle" "$bundle_dir"
rm -rf "$bundle_dir/.last-used" "$bundle_dir/.local"
chmod 755 "$bundle_dir/horizon-client" "$bundle_dir/horizon-ctl" \
  "$bundle_dir/horizon-prepare" "$bundle_dir/horizon-server"

# Sign the loose programs with the game release's identifiers, before the nested app is built.
for name in horizon-client horizon-ctl horizon-prepare horizon-server; do
  sign_code --identifier "dev.horizon.${name#horizon-}" "$bundle_dir/$name"
  codesign --verify --strict --verbose=2 "$bundle_dir/$name"
done

# The game's own app wrapper, with copies (not links) of the game and its companion programs/data
# beside the executable, matching launcher/src/game_app.rs.
mkdir -p "$nested/Contents/MacOS" "$nested/Contents/Resources"
for name in horizon-client horizon-ctl horizon-wasm-std.wasm; do
  cp "$bundle_dir/$name" "$nested/Contents/MacOS/$name"
done
chmod 755 "$nested/Contents/MacOS/horizon-client" "$nested/Contents/MacOS/horizon-ctl"
cp "$here/../icons/horizon.icns" "$nested/Contents/Resources/horizon.icns"
sed "s/@VERSION@/$version/g" "$here/GameInfo.plist" > "$nested/Contents/Info.plist"
printf 'APPL????' > "$nested/Contents/PkgInfo"
plutil -lint "$nested/Contents/Info.plist"

# Inside-out signing, without --deep: the nested game app first, then the outer launcher app.
sign_code "$nested"
codesign --verify --strict --verbose=2 "$nested"
codesign --verify --strict --verbose=2 "$nested/Contents/MacOS/horizon-client"
codesign --verify --strict --verbose=2 "$nested/Contents/MacOS/horizon-ctl"

sign_code "$app"
codesign --verify --strict --verbose=2 "$app"

# Still starts under the hardened runtime, where this Mac can run it: an Intel Mac can't run an arm64 binary
# (launcher.yml's macos_on_intel). hw.optional.arm64 is the hardware's answer, also under Rosetta.
if [[ "$cpu" == arm64 && "$(sysctl -n hw.optional.arm64 2>/dev/null)" != 1 ]]; then
  echo "an arm64 app on an Intel Mac: not started"
else
  "$app/Contents/MacOS/horizon-launcher" --version
  # The bundled patched game starts and accepts the launcher's resources argument.
  help=$("$nested/Contents/MacOS/horizon-client" --help 2>&1)
  grep -Fq -- '--resources' <<< "$help" || {
    echo "error: the bundled game client does not accept --resources" >&2
    echo "$help" >&2
    exit 1
  }
  "$nested/Contents/MacOS/horizon-ctl" --help > /dev/null
fi
for doc in LICENSE THIRD_PARTY_NOTICES.md PLAY.txt; do
  [[ -s "$app/Contents/Resources/$doc" ]] || {
    echo "error: Horizon.app is missing Contents/Resources/$doc" >&2
    exit 1
  }
done
[[ -d "$app/Contents/Resources/LICENSES" ]] || {
  echo "error: Horizon.app is missing Contents/Resources/LICENSES" >&2
  exit 1
}

notarize=$([[ "$identity" != "-" && -n "${MACOS_NOTARY_PROFILE:-}" ]] && echo yes || true)
# The app first, so the zip and the .dmg both carry it stapled.
[[ -z "$notarize" ]] || "$here/notarize.sh" "$app"

rm -f "$out/$zip" "$dmg"
# No resource forks or extended attributes: they would land as ._ files inside the bundle.
(cd "$out" && ditto -c -k --norsrc --noextattr --noqtn --keepParent Horizon.app "$zip")

cat > "$out/dmg.json" <<JSON
{
  "title": "Horizon",
  "icon-size": 128,
  "background": "$here/background.png",
  "window": { "position": { "x": 200, "y": 160 }, "size": { "width": 660, "height": 420 } },
  "format": "UDZO",
  "contents": [
    { "x": 180, "y": 200, "type": "file", "path": "$app" },
    { "x": 480, "y": 200, "type": "link", "path": "/Applications" }
  ]
}
JSON
"${DMGBUILD:-dmgbuild}" -s "$out/dmg.json" Horizon "$dmg"
rm "$out/dmg.json"
if [[ "$identity" != "-" ]]; then
  codesign --force --timestamp ${keychain[@]+"${keychain[@]}"} --sign "$identity" "$dmg"
  codesign --verify --strict --verbose=2 "$dmg"
fi
hdiutil verify "$dmg" >/dev/null
if [[ -n "$notarize" ]]; then
  "$here/notarize.sh" "$dmg"
  # What Gatekeeper says of a download: both must be "source=Notarized Developer ID".
  spctl --assess --verbose=2 "$app"
  spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg"
fi
echo "Packaged $out/$zip and $dmg"

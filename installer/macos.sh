#!/bin/bash
set -euo pipefail
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-13.0}"
version=$(awk -F '"' '/^version = /{print $2;exit}' Cargo.toml)
if [[ "${PREBUILT:-}" != true ]]; then
    for arch in aarch64 x86_64; do
        cargo build --locked --release --target "$arch-apple-darwin"
    done
fi
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
app="$stage/Pixel Pal.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create target/{aarch64,x86_64}-apple-darwin/release/pixel-pal -output "$app/Contents/MacOS/pixel-pal"
lipo "$app/Contents/MacOS/pixel-pal" -verify_arch arm64 x86_64
icon=target/PixelPal.iconset
mkdir -p "$icon"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" icons/128x128.png --out "$icon/icon_${size}x${size}.png"
    sips -z "$((size*2))" "$((size*2))" icons/128x128.png --out "$icon/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$icon" -o "$app/Contents/Resources/PixelPal.icns"
sips -z 36 36 icons/128x128.png --out "$app/Contents/Resources/TrayIcon.png" >/dev/null
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Pixel Pal</string>
<key>CFBundleIdentifier</key><string>com.vaban.pixel-pal</string>
<key>CFBundleExecutable</key><string>pixel-pal</string>
<key>CFBundleIconFile</key><string>PixelPal</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
<key>LSUIElement</key><true/>
<key>NSHighResolutionCapable</key><true/>
<key>NSLocalNetworkUsageDescription</key><string>Connect Pixel Pal to your Android display over the local network.</string>
<key>NSAppleEventsUsageDescription</key><string>Show track details and control playback in Music, Spotify and VLC.</string>
</dict></plist>
EOF
plutil -lint "$app/Contents/Info.plist"
mkdir -p "$app/Contents/Resources/ru.lproj" "$app/Contents/Resources/en.lproj"
cat > "$app/Contents/Resources/ru.lproj/InfoPlist.strings" <<'EOF'
"NSLocalNetworkUsageDescription" = "Подключение Pixel Pal к экрану Android в локальной сети.";
"NSAppleEventsUsageDescription" = "Показ названия трека и управление воспроизведением в приложениях «Музыка», Spotify и VLC.";
EOF
cat > "$app/Contents/Resources/en.lproj/InfoPlist.strings" <<'EOF'
"NSLocalNetworkUsageDescription" = "Connect Pixel Pal to your Android display over the local network.";
"NSAppleEventsUsageDescription" = "Show track details and control playback in Music, Spotify and VLC.";
EOF
codesign --force --sign - "$app"
codesign --verify --strict --verbose "$app"
if [[ "${GITHUB_ACTIONS:-}" == true ]]; then
    (export HOME="$stage/test-home"
    mkdir -p "$HOME/Library/Application Support/com.vaban.pixel-pal"
    echo '{"remoteDisplayEnabled":false,"autoCheckUpdates":false,"audioReactive":false,"notificationsEnabled":false,"hideInFullscreen":false}' > "$HOME/Library/Application Support/com.vaban.pixel-pal/settings.json"
    python3 -c 'import subprocess,sys; subprocess.run([sys.argv[1],"--smoke-test"],check=True,timeout=45)' "$app/Contents/MacOS/pixel-pal")
    if [[ $(uname -m) == arm64 ]] && arch -x86_64 /usr/bin/true 2>/dev/null; then
        echo "Running Intel slice under Rosetta"
        HOME="$stage/test-home" python3 -c 'import subprocess,sys; subprocess.run(["arch","-x86_64",sys.argv[1],"--smoke-test"],check=True,timeout=60)' "$app/Contents/MacOS/pixel-pal"
    fi
    rm -rf "$stage/test-home"
fi
ln -s /Applications "$stage/Applications"
hdiutil create -ov -format UDZO -volname "Pixel Pal" -srcfolder "$stage" target/Pixel-Pal.dmg
hdiutil verify target/Pixel-Pal.dmg
# Verify the copy inside the finished image, including its resource seal.
mountpoint="$stage/mounted"
mkdir -p "$mountpoint"
hdiutil attach -nobrowse -readonly -mountpoint "$mountpoint" target/Pixel-Pal.dmg
trap 'hdiutil detach "$mountpoint" && rm -rf "$stage"' EXIT
codesign --verify --strict --verbose "$mountpoint/Pixel Pal.app"
test "$(readlink "$mountpoint/Applications")" = /Applications
shasum -a 256 target/Pixel-Pal.dmg

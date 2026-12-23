#!/usr/bin/env bash
# Build test packages from the previously verified x86_64 executable.
set -euo pipefail
version=$(awk -F '"' '/^version = /{print $2;exit}' Cargo.toml)
stage=$(mktemp -d)
app="$stage/AppDir"
mkdir -p dist
install -Dm755 target/release/BaconTask "$app/usr/bin/BaconTask"
install -Dm644 assets/logo.svg "$app/usr/share/icons/hicolor/scalable/apps/bacon-task.svg"
mkdir -p "$app/usr/share/applications"
desktop="$app/usr/share/applications/bacon-task.desktop"
cat > "$desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Bacon Task
Comment=Record and replay mouse and keyboard macros on X11
Exec=BaconTask
Icon=bacon-task
Terminal=false
Categories=Utility;
EOF
desktop-file-validate "$desktop"
mkdir "$app/DEBIAN"
cat > "$app/DEBIAN/control" <<EOF
Package: bacon-task
Version: $version+test.${GITHUB_RUN_NUMBER:-0}
Architecture: amd64
Maintainer: Bacon Task <lubomyrlesko@users.noreply.github.com>
Depends: libc6 (>= 2.39), libgcc-s1, libx11-6, libxi6, libxcursor1, libxrandr2, libxkbcommon-x11-0, libgl1, libegl1, zenity
Description: Bacon Task desktop macro recorder for X11
EOF
dpkg-deb --root-owner-group --build "$app" dist/bacon-task-amd64.deb
dpkg-deb --info dist/bacon-task-amd64.deb
dpkg-deb --extract dist/bacon-task-amd64.deb "$stage/check"
cmp "$stage/check/usr/bin/BaconTask" target/release/BaconTask
mv "$app/DEBIAN" "$stage/control"
cp "$desktop" "$app/bacon-task.desktop"
cp assets/logo.svg "$app/bacon-task.svg"
cp assets/logo.png "$app/.DirIcon"
ln -s usr/bin/BaconTask "$app/AppRun"

# Type 2 runtime plus a SquashFS filesystem. Check the upstream digest before use.
url=https://api.github.com/repos/AppImage/type2-runtime/releases/tags/continuous
curl -fsSL --retry 3 "$url" > "$stage/release.json"
asset=$(jq -er '.assets[] | select(.name=="runtime-x86_64")' "$stage/release.json")
hash=$(jq -er '.digest | select(startswith("sha256:")) | split(":")[1]' <<< "$asset")
curl -fsSL --retry 3 "$(jq -er .browser_download_url <<< "$asset")" -o "$stage/runtime"
echo "$hash  $stage/runtime" | sha256sum -c
mksquashfs "$app" "$stage/payload" -all-root -noappend -comp gzip
image=dist/BaconTask-x86_64.AppImage
cat "$stage/runtime" "$stage/payload" > "$image"
chmod +x "$image"
image=$(realpath "$image")
(cd "$stage" && "$image" --appimage-extract >/dev/null && cmp squashfs-root/AppRun "$app/usr/bin/BaconTask")
(cd dist && sha256sum bacon-task-amd64.deb BaconTask-x86_64.AppImage > SHA256SUMS.txt)

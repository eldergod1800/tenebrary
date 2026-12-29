#!/bin/sh
# Makes the AppImage of the desktop app, on Debian 13 (or in a container of
# it): packaging/appimage/build.sh [output folder]
# It runs on systems with the glibc of Debian 13 or newer.
#
# What it needs: everything packaging/deb/build.sh does, and
#   apt install curl file kf6-breeze-icon-theme patchelf qml6-module-org-kde-desktop \
#     qml6-module-org-kde-kirigami qml6-module-qtcore qml6-module-qtquick-controls \
#     qml6-module-qtquick-dialogs qml6-module-qtquick-layouts qt6-svg-plugins \
#     qt6-wayland qt6-xdgdesktopportal-platformtheme
set -eu

root=$(realpath "$(dirname "$0")/../..")
out=$(realpath "${1:-.}")
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml")
arch=x86_64
[ "$(uname -m)" = "$arch" ] || { echo "only for $arch so far" >&2; exit 1; }
target=${CARGO_TARGET_DIR:-$root/target/deb}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The same program as in the .deb.
CARGO_TARGET_DIR=$target "$root/packaging/deb/build.sh" "$work"

# The tools, at fixed versions.
tools=${TENEBRARY_TOOLS:-$root/target/appimage-tools}
bin=$work/bin
mkdir -p "$tools" "$bin"
get() { # file, checksum, address
  [ -f "$tools/$1" ] || curl -fsSL -o "$tools/$1" "$3"
  echo "$2  $tools/$1" | sha256sum -c --quiet || { rm -f "$tools/$1"; exit 1; }
  cp "$tools/$1" "$bin/$1"
  chmod +x "$bin/$1"
}
gh=https://github.com
get linuxdeploy-x86_64.AppImage c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d \
  $gh/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-x86_64.AppImage
get linuxdeploy-plugin-qt-x86_64.AppImage 15106be885c1c48a021198e7e1e9a48ce9d02a86dd0a1848f00bdbf3c1c92724 \
  $gh/linuxdeploy/linuxdeploy-plugin-qt/releases/download/1-alpha-20250213-1/linuxdeploy-plugin-qt-x86_64.AppImage
get appimagetool-x86_64.AppImage ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 \
  $gh/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
get runtime-x86_64 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d \
  $gh/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
export APPIMAGE_EXTRACT_AND_RUN=1  # needs no FUSE
# Some systems (NixOS) give every AppImage to a helper, also inside a container
# that hasn't got it. Without their mark the tools run as plain programs.
for t in "$bin"/*.AppImage; do
  printf '\0\0\0' | dd of="$t" bs=1 seek=8 conv=notrunc status=none
done

app=$work/AppDir
dpkg-deb -x "$work"/tenebrary_*.deb "$app"
rm -rf "$app/usr/share/doc"
mkdir -p "$app/usr/share/icons"
cp -a /usr/share/icons/breeze /usr/share/icons/breeze-dark "$app/usr/share/icons/"

# The look (org.kde.desktop) is chosen while running, so no page imports it:
# name it here, or it would be left out.
mkdir "$work/qml"
printf 'import QtQuick\nimport org.kde.desktop\nItem {}\n' > "$work/qml/Style.qml"
export QMAKE="${QMAKE:-/usr/bin/qmake6}"
export QML_SOURCES_PATHS="$root/apps/desktop/qml:$work/qml"
export EXTRA_QT_MODULES="svg"
export EXTRA_PLATFORM_PLUGINS="libqwayland-generic.so;libqwayland-egl.so;libqoffscreen.so"
export NO_STRIP=1  # its strip is older than Debian's libraries
# linuxdeploy takes libOpenGL and libcom_err for granted, but not every desktop
# has them.
"$bin/linuxdeploy-x86_64.AppImage" --appdir "$app" --plugin qt \
  --library /usr/lib/x86_64-linux-gnu/libOpenGL.so.0 \
  --library /usr/lib/x86_64-linux-gnu/libcom_err.so.2 \
  --desktop-file "$app/usr/share/applications/tenebrary.desktop" \
  --icon-file "$app/usr/share/icons/hicolor/scalable/apps/tenebrary.svg"

# What the plugin leaves out: Kirigami's link to our colors, and the rest of
# Wayland.
for d in kf6/kirigami/platform wayland-decoration-client wayland-graphics-integration-client wayland-shell-integration; do
  mkdir -p "$app/usr/plugins/$d"
  cp -a "/usr/lib/x86_64-linux-gnu/qt6/plugins/$d/." "$app/usr/plugins/$d/"
  "$bin/linuxdeploy-x86_64.AppImage" --appdir "$app" --deploy-deps-only "$app/usr/plugins/$d"
done
# Its start script picks a GTK theme that isn't in here; main.rs chooses.
echo "# nothing to set" > "$app/apprun-hooks/linuxdeploy-plugin-qt-hook.sh"

ARCH=$arch VERSION=$version "$bin/appimagetool-x86_64.AppImage" --no-appstream \
  --runtime-file "$bin/runtime-x86_64" "$app" "$out/Tenebrary-$version-$arch.AppImage"

#!/bin/sh
# Makes the .deb of the desktop app, on Debian 13 or newer (or in a container
# of it): packaging/deb/build.sh [output folder]
#
# What it needs:
#   apt install build-essential clang cmake dpkg-dev libclang-dev libfido2-dev \
#     lld perl pkgconf qt6-base-dev qt6-declarative-dev qt6-declarative-dev-tools \
#     qt6-svg-dev rustup
#   rustup default stable     (Debian 13's own Rust is too old)
set -eu

root=$(realpath "$(dirname "$0")/../..")
out=$(realpath "${1:-.}")
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml")
arch=$(dpkg --print-architecture)
target=${CARGO_TARGET_DIR:-$root/target/deb}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Keep the builder's folder names out of the program.
cargo_home=${CARGO_HOME:-$HOME/.cargo}
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$root=/tenebrary --remap-path-prefix=$target=/build"
export CXXFLAGS="${CXXFLAGS:-} -ffile-prefix-map=$root=/tenebrary -ffile-prefix-map=$target=/build"
export QMAKE="${QMAKE:-/usr/bin/qmake6}"
export LC_ALL="${LC_ALL:-C.UTF-8}"  # Qt's tools want UTF-8
cargo build --release --locked --manifest-path "$root/Cargo.toml" --target-dir "$target" -p pim-desktop

pkg=$work/tenebrary
install -Dm755 "$target/release/tenebrary" -t "$pkg/usr/bin"
install -Dm644 "$root/packaging/tenebrary.desktop" -t "$pkg/usr/share/applications"
install -Dm644 "$root/packaging/tenebrary.svg" -t "$pkg/usr/share/icons/hicolor/scalable/apps"
mkdir -p "$pkg/usr/share/doc/tenebrary" "$pkg/DEBIAN" "$work/debian"
cat > "$pkg/usr/share/doc/tenebrary/copyright" <<EOF
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: Tenebrary
Source: https://github.com/eldergod1800/tenebrary

Files: *
Copyright: 2026 Tech4Mortals
License: GPL-3.0-or-later
 On Debian systems the full text is in /usr/share/common-licenses/GPL-3.
EOF

{
  echo "tenebrary ($version-1) unstable; urgency=medium"
  printf '\n  * Version %s.\n\n' "$version"
  echo " -- Tech4Mortals <noreply@4mortals.com>  $(date -R -r "$root/Cargo.toml")"
} | gzip -9n > "$pkg/usr/share/doc/tenebrary/changelog.Debian.gz"

# The libraries it links to, found by Debian's own tool; the QML modules it
# loads while running have to be named.
printf 'Source: tenebrary\n\nPackage: tenebrary\nArchitecture: any\n' > "$work/debian/control"
libs=$(cd "$work" && dpkg-shlibdeps -O "$pkg/usr/bin/tenebrary" | sed -n 's/^shlibs:Depends=//p')
cat > "$pkg/DEBIAN/control" <<EOF
Package: tenebrary
Version: $version-1
Architecture: $arch
Maintainer: Tech4Mortals <noreply@4mortals.com>
Installed-Size: $(du -sk "$pkg/usr" | cut -f1)
Section: utils
Priority: optional
Homepage: https://github.com/eldergod1800/tenebrary
Depends: $libs, hicolor-icon-theme, kf6-breeze-icon-theme, qml6-module-org-kde-desktop, qml6-module-org-kde-kirigami, qml6-module-qtcore, qml6-module-qtquick, qml6-module-qtquick-controls, qml6-module-qtquick-dialogs, qml6-module-qtquick-layouts, qml6-module-qtquick-templates, qml6-module-qtquick-window, qt6-svg-plugins
Recommends: fonts-noto-color-emoji, qt6-wayland
Description: private, local-first notes, to-dos, habits, journal and dates
 Tenebrary keeps notes, memos, to-dos, habits, a journal and important dates
 in one encrypted vault on your own computer. It works without an account and
 without the internet; syncing is optional and encrypted before it leaves.
EOF
dpkg-deb --root-owner-group --build "$pkg" "$out/tenebrary_$version-1_$arch.deb"

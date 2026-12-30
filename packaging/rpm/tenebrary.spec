# Built by build.sh here, from the source this file came with.
# The program is stripped by cargo already.
%global debug_package %{nil}

Name:           tenebrary
Version:        %{app_version}
Release:        1
Summary:        Private, local-first notes, to-dos, habits, journal and dates
License:        GPL-3.0-or-later
URL:            https://github.com/eldergod1800/tenebrary

# The libraries it links to are found by rpm. These are loaded while running;
# where two names are given, they are Fedora's and openSUSE's.
Requires:       hicolor-icon-theme
Requires:       kf6-qqc2-desktop-style
Requires:       (kf6-kirigami-imports or kf6-kirigami)
Requires:       (qt6-qtdeclarative or qt6-declarative-imports)
Requires:       (qt6-qtsvg or libQt6Svg6)
Requires:       (breeze-icon-theme or kf6-breeze-icons)
Recommends:     (qt6-qtwayland or qt6-wayland)
Recommends:     (google-noto-color-emoji-fonts or google-noto-coloremoji-fonts)

%description
Tenebrary keeps notes, memos, to-dos, habits, a journal and important dates in
one encrypted vault on your own computer. It works without an account and
without the internet; syncing is optional and encrypted before it leaves.

%build
# Keep the builder's folder names out of the program. (Not Fedora's own
# compiler flags: with LTO the bundled C code can't be linked.)
cargo_home=${CARGO_HOME:-$HOME/.cargo}
export RUSTFLAGS="--remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=%{app_root}=/tenebrary --remap-path-prefix=%{app_target}=/build"
export CFLAGS="-O2 -fstack-protector-strong" LDFLAGS=""
export CXXFLAGS="$CFLAGS -ffile-prefix-map=%{app_root}=/tenebrary -ffile-prefix-map=%{app_target}=/build"
export LC_ALL=C.UTF-8 QMAKE="${QMAKE:-/usr/bin/qmake6}"
cargo build --release --locked --manifest-path "%{app_root}/Cargo.toml" --target-dir "%{app_target}" -p pim-desktop

%install
install -Dm755 "%{app_target}/release/tenebrary" -t %{buildroot}%{_bindir}
install -Dm644 "%{app_root}/packaging/tenebrary.svg" -t %{buildroot}%{_datadir}/icons/hicolor/scalable/apps
install -Dm644 "%{app_root}/packaging/tenebrary.desktop" -t %{buildroot}%{_datadir}/applications
desktop-file-validate %{buildroot}%{_datadir}/applications/tenebrary.desktop
install -Dm644 "%{app_root}/LICENSE" -t %{buildroot}%{_licensedir}/tenebrary

%files
%dir %{_licensedir}/tenebrary
%license %{_licensedir}/tenebrary/LICENSE
%{_bindir}/tenebrary
%{_datadir}/applications/tenebrary.desktop
%{_datadir}/icons/hicolor/scalable/apps/tenebrary.svg

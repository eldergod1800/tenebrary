#!/bin/sh
# Makes the .rpm of the desktop app: packaging/rpm/build.sh [output folder]
# Build it on the oldest Fedora it's for (or in a container of it); it works on
# newer ones and on openSUSE Tumbleweed too.
#
# What it needs:
#   dnf install rpm-build cargo clang-devel cmake desktop-file-utils gcc-c++ \
#     libfido2-devel lld perl-core pkgconf qt6-qtbase-devel \
#     qt6-qtdeclarative-devel qt6-qtsvg-devel
set -eu

root=$(realpath "$(dirname "$0")/../..")
out=$(realpath "${1:-.}")
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml")
target=${CARGO_TARGET_DIR:-$root/target/rpm}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Have Qt compile the pages to byte code only. The C++ it would make as well
# fits one Qt version, so every Qt update would need a new package. The build
# finds Qt's tools by asking qmake, so give it one that names ours.
qmake=$(command -v "${QMAKE:-qmake6}")
tools=$("$qmake" -query QT_INSTALL_LIBEXECS)
mkdir "$work/tools"
ln -s "$tools"/* "$work/tools/"
rm "$work/tools/qmlcachegen"
cat > "$work/tools/qmlcachegen" <<EOF
#!/bin/sh
exec "$tools/qmlcachegen" --only-bytecode "\$@"
EOF
cat > "$work/qmake" <<EOF
#!/bin/sh
case "\$*" in
  "-query QT_HOST_LIBEXECS/get" | "-query QT_HOST_LIBEXECS") echo "$work/tools" ;;
  *) exec "$qmake" "\$@" ;;
esac
EOF
chmod +x "$work/qmake" "$work/tools/qmlcachegen"
export QMAKE="$work/qmake"

rpmbuild -bb "$root/packaging/rpm/tenebrary.spec" \
  --define "_topdir $work" --define "_rpmdir $out" \
  --define "_rpmfilename %%{NAME}-%%{VERSION}-%%{RELEASE}.%%{ARCH}.rpm" \
  --define "app_version $version" --define "app_root $root" --define "app_target $target"

# Tenebrary desktop app (Qt 6 + Kirigami), for nixpkgs' callPackage.
# Used by this repo's flake (`nix build`) and by NixOS configs that
# call it with the system nixpkgs, so Qt matches the running desktop.
{ lib, rustPlatform, kdePackages, qt6, pkg-config, openssl, aws-lc, perl, sqlcipher
, cmake, ninja, libfido2, llvmPackages, src ? ../. }:

let
  kde = kdePackages;
  # cxx-qt asks qmake where Qt's modules are; nixpkgs splits Qt into one
  # store path per module, so give it a merged view (as in the dev shell).
  qtEnv = qt6.env "pim-qt-${kde.qtbase.version}" (with kde; [ qtdeclarative qtsvg qtwayland ]);
  cargoToml = lib.importTOML "${src}/Cargo.toml";
in
rustPlatform.buildRustPackage {
  pname = "tenebrary";
  version = cargoToml.workspace.package.version;
  inherit src;

  cargoLock.lockFile = "${src}/Cargo.lock";
  cargoBuildFlags = [ "-p" "pim-desktop" ];
  # Tests run in the dev shell (`cargo test --workspace`); they need no
  # second run inside the package build.
  doCheck = false;

  nativeBuildInputs = [
    pkg-config perl cmake ninja
    kde.wrapQtAppsHook
    llvmPackages.bintools        # lld, which Qt's build helper prefers
    rustPlatform.bindgenHook     # libclang for libfido2-sys
  ];
  buildInputs = [
    openssl aws-lc sqlcipher libfido2 qtEnv
    kde.qtbase kde.qtdeclarative kde.qtsvg kde.qtwayland
    kde.kirigami kde.kirigami-addons kde.qqc2-desktop-style
  ];
  dontUseCmakeConfigure = true;
  dontUseNinjaBuild = true;
  dontUseNinjaInstall = true;
  dontUseNinjaCheck = true;
  # qtbase's setup hook exports its own QMAKE (qtbase only); point cxx-qt at
  # the merged Qt again just before cargo runs.
  preBuild = ''
    export QMAKE=${qtEnv}/bin/qmake
  '';

  postInstall = ''
    install -Dm644 packaging/tenebrary.desktop $out/share/applications/tenebrary.desktop
    install -Dm644 packaging/tenebrary.svg $out/share/icons/hicolor/scalable/apps/tenebrary.svg
  '';

  meta = {
    description = "Private, local-first notes, memos, to-dos, habits, journal and important dates";
    license = lib.licenses.gpl3Plus;
    platforms = lib.platforms.linux;
    mainProgram = "tenebrary";
  };
}

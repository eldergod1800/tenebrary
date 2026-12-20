{
  description = "pim — private, local-first personal information manager";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (s: f nixpkgs.legacyPackages.${s});
    in {
      devShells = forAll (pkgs: {
        # Rust core + server. `nix develop`
        default = pkgs.mkShell {
          packages = with pkgs; [
            rustc cargo clippy rustfmt rust-analyzer cargo-nextest
            pkg-config openssl perl sqlcipher
          ];
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
        };
        # Desktop app (Phase 1). `nix develop .#desktop`
        desktop = let
          kde = pkgs.kdePackages;
          # cxx-qt asks qmake where Qt's modules are; nixpkgs splits Qt into
          # one store path per module, so give it a merged view.
          qtEnv = pkgs.qt6.env "pim-qt-${kde.qtbase.version}" (with kde; [
            qtdeclarative qtsvg qtwayland
          ]);
        in pkgs.mkShell {
          hardeningDisable = [ "fortify" ];  # silences -O0 _FORTIFY_SOURCE warnings in debug C++ builds
          packages = with pkgs; [
            rustc cargo clippy rustfmt rust-analyzer
            pkg-config openssl perl sqlcipher cmake ninja
            qtEnv
            kde.kirigami kde.kirigami-addons kde.qqc2-desktop-style
            kde.ki18n kde.kcoreaddons kde.extra-cmake-modules
            libfido2                 # YubiKey (FIDO2 hmac-secret) unlock
            llvmPackages.bintools    # wrapped lld (keeps Nix rpaths); Qt's build helper prefers it to deprecated gold
            rustPlatform.bindgenHook # libclang for libfido2-sys bindings
          ];
          # qtbase's setup hook exports its own QMAKE; override it afterwards.
          shellHook = ''
            export QMAKE=${qtEnv}/bin/qmake
          '';
          # Run-time QML/plugin search paths for `cargo run` from this shell.
          QML_IMPORT_PATH = pkgs.lib.makeSearchPath "lib/qt-6/qml" (with kde; [
            qtdeclarative qtsvg qtwayland kirigami kirigami-addons
            qqc2-desktop-style
          ]);
        };
      });
    };
}

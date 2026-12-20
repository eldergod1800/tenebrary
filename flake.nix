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
        desktop = pkgs.mkShell {
          packages = with pkgs; [
            rustc cargo clippy rustfmt rust-analyzer
            pkg-config openssl perl sqlcipher cmake ninja
            kdePackages.qtbase kdePackages.qtdeclarative kdePackages.qtsvg
            kdePackages.kirigami kdePackages.kirigami-addons
            kdePackages.qqc2-desktop-style kdePackages.ki18n
            kdePackages.kcoreaddons kdePackages.extra-cmake-modules
          ];
        };
      });
    };
}

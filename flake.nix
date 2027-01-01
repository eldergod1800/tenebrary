{
  description = "Tenebrary — private, local-first personal information manager";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  # Rust with Android targets (nixpkgs' rustc ships no Android std).
  inputs.rust-overlay = {
    url = "github:oxalica/rust-overlay";
    inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs = { self, nixpkgs, rust-overlay }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (s: f nixpkgs.legacyPackages.${s});
    in {
      # Desktop app: `nix build` (result/bin/tenebrary). A NixOS config
      # can also call nix/package.nix with its own nixpkgs.
      packages = forAll (pkgs: rec {
        pim = pkgs.callPackage ./nix/package.nix { src = self; };
        default = pim;
      });

      devShells = nixpkgs.lib.recursiveUpdate (forAll (pkgs: {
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
        # Browser version. `nix develop .#web`, then apps/web/build.sh.
        web = let
          rust = (pkgs.extend rust-overlay.overlays.default).rust-bin.stable.latest.default.override {
            targets = [ "wasm32-unknown-unknown" ];
          };
        in pkgs.mkShell {
          packages = with pkgs; [ rust wasm-bindgen-cli_0_2_130 binaryen cmark-gfm pkg-config openssl perl ];
          # SQLite is C: the wrapped compiler adds flags for this machine.
          CC_wasm32_unknown_unknown = "${pkgs.llvmPackages.clang-unwrapped}/bin/clang";
          AR_wasm32_unknown_unknown = "${pkgs.llvmPackages.bintools-unwrapped}/bin/llvm-ar";
          CFLAGS_wasm32_unknown_unknown = "-isystem ${pkgs.llvmPackages.clang-unwrapped.lib}/lib/clang/${pkgs.lib.versions.major pkgs.llvmPackages.clang-unwrapped.version}/include";
        };
      })) {
        # Android app. `nix develop .#android`, then from apps/android:
        # `./gradlew assembleDebug` (builds the Rust core with cargo-ndk first).
        x86_64-linux.android = let
          pkgs = import nixpkgs {
            system = "x86_64-linux";
            overlays = [ rust-overlay.overlays.default ];
            config = { allowUnfree = true; android_sdk.accept_license = true; };
          };
          buildTools = "35.0.0";
          ndk = "28.2.13676358";
          android = pkgs.androidenv.composeAndroidPackages {
            platformVersions = [ "35" ];
            buildToolsVersions = [ buildTools ];
            includeNDK = true;
            ndkVersions = [ ndk ];
            # Emulator for testing (needs KVM).
            includeEmulator = true;
            includeSystemImages = true;
            systemImageTypes = [ "google_apis" ];
            abiVersions = [ "x86_64" ];
          };
          sdk = "${android.androidsdk}/libexec/android-sdk";
          rust = pkgs.rust-bin.stable.latest.default.override {
            targets = [ "aarch64-linux-android" "x86_64-linux-android" ];
          };
        in pkgs.mkShell {
          packages = with pkgs; [ rust cargo-ndk jdk17 android.platform-tools perl cmake ninja pkg-config ];
          ANDROID_HOME = sdk;
          ANDROID_SDK_ROOT = sdk;
          ANDROID_NDK_HOME = "${sdk}/ndk/${ndk}";
          JAVA_HOME = pkgs.jdk17.home;
          # Gradle's downloaded aapt2 can't run on NixOS; use the SDK's.
          GRADLE_OPTS = "-Dorg.gradle.project.android.aapt2FromMavenOverride=${sdk}/build-tools/${buildTools}/aapt2";
          shellHook = ''
            [ -d apps/android ] && echo "sdk.dir=${sdk}" > apps/android/local.properties
            [ -f settings.gradle.kts ] && echo "sdk.dir=${sdk}" > local.properties
            true
          '';
        };
      };
    };
}

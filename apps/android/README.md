# Tenebrary for Android

Kotlin + Jetpack Compose on top of the same Rust core as the desktop
(`crates/pim-app` through UniFFI bindings in `crates/pim-ffi`).

Unlock or sign in to sync, To-dos (views, lists, quick add, due dates,
repeats, reminders, subtasks), Notes (folders, block editor), Memos,
Habits (check-ins, counts, history, schedules, reminders) and Journal
(timeline, on this day, starred, mood/place/weather). Rich formatting,
tables and pictures are edited on the desktop.

## Build

    nix develop .#android        # from the repo root
    cd apps/android
    ./gradlew assembleDebug      # or assembleRelease (needs keystore.properties)

Gradle runs `build-rust.sh` first: cargo-ndk builds `libpim_ffi.so` for
arm64-v8a and x86_64, then UniFFI generates the Kotlin bindings into
`app/src/main/java/uniffi/` (git-ignored, like `jniLibs/`).

## Release signing

`release.jks` and `keystore.properties` live in this folder and are
git-ignored. Every release must be signed with the same key, or phones
refuse the update: keep a copy of both (they are in a nightly
backup with ~/Projects).

## Publishing (Obtainium)

Releases go to owner/pim-releases on Forgejo (readable without sign-in,
tailnet only; APKs only, no code). Raise `versionCode` and `versionName`
in `app/build.gradle.kts`, commit, then inside `nix develop .#android`:

    ./publish.sh "What changed"

The token is in `~/.config/pim/forgejo-token` (mode 600).

## Notes

- The vault is in the app's private storage; Android cloud backup and
  device transfer are switched off for it.
- The vault locks 5 minutes after leaving the app. Reminders for the next
  two days are scheduled as exact alarms while it is open, and carry their
  own text so they fire while it is locked (lost on reboot until pim is
  opened again).
- Sync runs on unlock, a few seconds after each change, every 5 minutes
  while open, and when leaving the app.

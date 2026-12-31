# Tenebrary for Android

Kotlin + Jetpack Compose on top of the same Rust core as the desktop
(`crates/pim-app` through UniFFI bindings in `crates/pim-ffi`).

Unlock or sign in to sync, To-dos (views, lists, quick add, due dates,
repeats, reminders, subtasks), Notes (folders, block editor), Memos,
Habits (check-ins, counts, history, schedules, reminders), Journal
(timeline, on this day, starred, mood/place/weather) and Dates. Rich formatting,
tables and pictures are edited on the desktop. Press and hold any item to
move it to a folder, list or other section, or to the trash.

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
refuse the update: keep a safe
backup of both.

## Publishing (Obtainium)

`publish.sh` uploads the signed APK as a release on a Forgejo or Gitea
server. Raise `versionCode` and `versionName`
in `app/build.gradle.kts`, commit, then inside `nix develop .#android`:

    ./publish.sh "What changed"

Two files outside the repo tell it where to publish:

- `~/.config/pim/release.env`:
  `TENEBRARY_RELEASES_API=https://<server>/api/v1/repos/<owner>/<repo>`
- `~/.config/pim/forgejo-token`: an access token that may write to that
  repo (keep it at mode 600)

In Obtainium, add the repo's address and set **Override source** to
**Forgejo (Codeberg)**.

## Notes

- The vault is in the app's private storage; Android cloud backup and
  device transfer are switched off for it. Settings → Backup saves everything
  to one encrypted file (age, always with a password) in a place the user
  picks, reads it back to check it, and restores such files, the desktop's
  included. The file on its way is a private copy, deleted afterwards.
- The vault locks 5 minutes after leaving the app (Settings: right away to never). Reminders for the next
  two weeks are scheduled as exact alarms while it is open, and carry their
  own text so they fire while it is locked (lost on reboot until Tenebrary is
  opened again).
- "Update reminders while locked" (off by default) also plans them while
  locked: an alarm starts an expedited job that looks at the server about
  every 15 minutes (Android may stretch that while the phone sleeps), after a restart and after a time zone
  change. Keys and limits: `docs/DESIGN.md`, "Reminders on a locked phone".
- Sync runs on unlock, a few seconds after each change, every 5 minutes
  while open, and when leaving the app. If a round fails, a bar
  under the title says since when, why, and offers Retry (or Sign in).

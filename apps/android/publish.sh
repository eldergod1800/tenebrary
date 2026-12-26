#!/usr/bin/env bash
# Builds the signed release APK and publishes it as a release on a Forgejo or
# Gitea server, where Obtainium can pick it up.
# First raise versionCode and versionName in app/build.gradle.kts.
# Run inside `nix develop .#android`. Settings, both outside the repo:
#   ~/.config/pim/release.env    TENEBRARY_RELEASES_API=https://<server>/api/v1/repos/<owner>/<repo>
#   ~/.config/pim/forgejo-token  an access token that may write to that repo
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
settings="$HOME/.config/pim/release.env"
[ -n "${TENEBRARY_RELEASES_API:-}" ] || [ ! -r "$settings" ] || . "$settings"
api="${TENEBRARY_RELEASES_API:?Set it in $settings}"
token_file="$HOME/.config/pim/forgejo-token"
version="$(sed -n 's/^ *versionName = "\(.*\)"/\1/p' "$here/app/build.gradle.kts")"
tag="v$version"
[ -r "$token_file" ] || { echo "No token at $token_file" >&2; exit 1; }
if curl -sf -o /dev/null "$api/releases/tags/$tag"; then
  echo "$tag is already published: raise versionCode and versionName first." >&2; exit 1
fi
[ -z "$(git -C "$here" status --porcelain)" ] || { echo "Commit your changes first." >&2; exit 1; }

cd "$here"
./gradlew --no-daemon -q assembleRelease
apk="$here/app/build/outputs/apk/release/app-release.apk"
"$ANDROID_HOME/build-tools/35.0.0/apksigner" verify "$apk"
sum="$(sha256sum "$apk" | cut -d' ' -f1)"
commit="$(git rev-parse --short HEAD)"
notes="${1:-Source commit $commit.}"

# Through a file descriptor: other programs can read a command's arguments.
auth() { printf 'Authorization: token %s\n' "$(cat "$token_file")"; }
body="$(python3 -c 'import json,sys; print(json.dumps({"tag_name":sys.argv[1],"target_commitish":"main","name":"Tenebrary "+sys.argv[2],"body":sys.argv[3]+"\n\nAPK SHA-256: "+sys.argv[4]+"\nSigning certificate SHA-256: 89681f706ffe90ecc50400728b0f31d36c292181c384716d00a89fbbfa843b2a"}))' "$tag" "$version" "$notes" "$sum")"
id="$(curl -sf -X POST "$api/releases" -H @<(auth) -H "Content-Type: application/json" -d "$body" | python3 -c 'import json,sys; print(json.load(sys.stdin)["id"])')"
curl -sf -X POST "$api/releases/$id/assets?name=tenebrary-$version.apk" -H @<(auth) \
  -F "attachment=@$apk;type=application/vnd.android.package-archive" >/dev/null
echo "Published Tenebrary $version ($sum)"

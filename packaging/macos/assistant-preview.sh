#!/usr/bin/env bash
# Assemble a locally signed standard assistant-enabled bundle for the managed launcher.
# The builder supplies a previously compiled binary and verifies the resulting copy again.
set -euo pipefail
BINARY="" VERSION_ARG="" BUILD_SHA="" ARCH=aarch64 OUTPUT="" STANDARD=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --standard) STANDARD=1; shift ;;
    --binary|--version|--build-sha|--arch|--output-dir)
      [[ $# -ge 2 ]] || { echo "missing value for $1" >&2; exit 2; }
      case "$1" in
        --binary) BINARY="$2" ;;
        --version) VERSION_ARG="$2" ;;
        --build-sha) BUILD_SHA="$2" ;;
        --arch) ARCH="$2" ;;
        --output-dir) OUTPUT="$2" ;;
      esac
      shift 2 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done
[[ "$STANDARD" = 1 && "$ARCH" = aarch64 ]] || { echo 'expected --standard and --arch aarch64' >&2; exit 2; }
[[ -f "$BINARY" && -x "$BINARY" && -n "$OUTPUT" ]] || { echo 'missing executable or output directory' >&2; exit 2; }
[[ "$VERSION_ARG" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "$BUILD_SHA" =~ ^[0-9a-f]{40}$ ]] || { echo 'invalid version or source commit' >&2; exit 2; }
[[ "${CRAFT_UPSTREAM_TAG:-}" = "v$VERSION_ARG" && "${CRAFT_UPSTREAM_SHA:-}" =~ ^[0-9a-f]{40}$ ]] || { echo 'missing official tag or commit' >&2; exit 2; }
[[ "${CRAFT_ASSISTANT_BRIDGE_PROTOCOL:-}" =~ ^[1-9][0-9]*$ && "${CRAFT_UPDATE_REPOSITORY:-}" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] || { echo 'invalid assistant protocol or repository' >&2; exit 2; }
[[ -n "${MACOS_SIGN_IDENTITY:-}" && "$MACOS_SIGN_IDENTITY" != '-' ]] || { echo 'a real signing identity is required' >&2; exit 2; }
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
[[ "$(git -C "$ROOT" rev-parse "$CRAFT_UPSTREAM_TAG^{commit}")" = "$CRAFT_UPSTREAM_SHA" ]] || { echo 'official tag does not match' >&2; exit 2; }
git -C "$ROOT" merge-base --is-ancestor "$CRAFT_UPSTREAM_SHA" "$BUILD_SHA" || { echo 'official release is not included in source' >&2; exit 2; }
[[ "$("$BINARY" --version)" = "vectorcraft $VERSION_ARG" ]] || { echo 'binary version does not match' >&2; exit 2; }
[[ "$("$BINARY" --assistant-info)" = "assistant-integrated $CRAFT_ASSISTANT_BRIDGE_PROTOCOL $BUILD_SHA" ]] || { echo 'binary assistant/source stamp does not match' >&2; exit 2; }
[[ "$(lipo -archs "$BINARY")" = arm64 ]] || { echo 'binary is not Apple silicon' >&2; exit 2; }
export VECTORCRAFT_VERSION="$VERSION_ARG" VECTORCRAFT_BUILD_SHA="$BUILD_SHA"
# shellcheck source=../env.sh
. "$ROOT/packaging/env.sh"
mkdir -p "$OUTPUT"
ARCHIVE="$OUTPUT/vectorcraft-$VERSION_ARG-macos-aarch64.zip"
[[ ! -e "$ARCHIVE" ]] || { echo 'output already exists' >&2; exit 2; }
WORK="$(mktemp -d "${TMPDIR:-/tmp}/vectorcraft-assistant-package.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
NAME="vectorcraft-$VERSION_ARG-macos-aarch64"
APP="$WORK/$NAME/VectorCraft.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BINARY" "$APP/Contents/MacOS/VectorCraft"
cp "$ROOT/assets/app-icon/vectorcraft.icns" "$APP/Contents/Resources/VectorCraft.icns"
sed -e "s/@VERSION@/$VERSION_ARG/g" -e "s/@SHORT_VERSION@/$VERSION_ARG/g" -e "s/@BUILD_SHA@/$BUILD_SHA/g" \
  "$ROOT/packaging/macos/Info.plist.in" > "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Add :CraftAssistantBridgeProtocol integer $CRAFT_ASSISTANT_BRIDGE_PROTOCOL" "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Add :CraftUpdateRepository string $CRAFT_UPDATE_REPOSITORY" "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Add :CraftUnderlyingTag string $CRAFT_UPSTREAM_TAG" "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Add :CraftUnderlyingCommit string $CRAFT_UPSTREAM_SHA" "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"
printf 'APPL????' > "$APP/Contents/PkgInfo"
copy_docs "$APP/Contents/Resources"
xattr -cr "$APP"
codesign --force --sign "$MACOS_SIGN_IDENTITY" --timestamp --options runtime --entitlements "$ROOT/packaging/macos/entitlements.plist" "$APP/Contents/MacOS/VectorCraft"
codesign --force --sign "$MACOS_SIGN_IDENTITY" --timestamp --options runtime --entitlements "$ROOT/packaging/macos/entitlements.plist" "$APP"
codesign --verify --strict --deep "$APP"
ditto -c -k --keepParent "$WORK/$NAME" "$ARCHIVE"

#!/bin/sh
set -eu

REPO="${GLUI_GITHUB_REPO:-hewel/glui}"
VERSION="${GLUI_VERSION:-}"
NO_ACTIVATE="${GLUI_NO_ACTIVATE:-0}"
LOCAL_ARCHIVE=""
LOCAL_CHECKSUMS=""

usage() {
    cat <<'EOF'
Install a precompiled Glui SDK from GitHub Releases.

Usage:
  install.sh [--version VERSION] [--repo OWNER/REPO] [--no-activate]
  install.sh --archive PATH --checksums PATH [--no-activate]

Options:
  --version VERSION   Install a specific release tag/version (e.g. 0.3.0 or v0.3.0).
                      Defaults to the latest GitHub Release.
  --repo OWNER/REPO   GitHub repository to download from (default: hewel/glui).
  --no-activate       Do not switch the active toolchain if another version is already active.
  --archive PATH      Verify and install a local glui-*-<platform>.tar.gz archive.
  --checksums PATH    SHA256SUMS file paired with --archive.
  -h, --help          Show this help message.

Environment variables:
  GLUI_HOME           Override toolchain root (default: $XDG_DATA_HOME/glui or ~/.local/share/glui).
  GLUI_GITHUB_REPO    Same as --repo.
  GLUI_VERSION        Same as --version.
  GLUI_NO_ACTIVATE=1  Same as --no-activate.
EOF
}

die() {
    printf 'glui-install: %s\n' "$*" >&2
    exit 1
}

need_cmd() {
    command -v "$1" >/dev/null 2>&1 || die "required command not found: $1"
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --version)
            [ "$#" -ge 2 ] || die "--version requires an argument"
            VERSION="$2"
            shift 2
            ;;
        --repo)
            [ "$#" -ge 2 ] || die "--repo requires an argument"
            REPO="$2"
            shift 2
            ;;
        --no-activate)
            NO_ACTIVATE=1
            shift
            ;;
        --archive)
            [ "$#" -ge 2 ] || die "--archive requires an argument"
            LOCAL_ARCHIVE="$2"
            shift 2
            ;;
        --checksums)
            [ "$#" -ge 2 ] || die "--checksums requires an argument"
            LOCAL_CHECKSUMS="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            die "unknown argument: $1 (run with --help)"
            ;;
    esac
done

detect_platform() {
    os=$(uname -s 2>/dev/null || printf unknown)
    arch=$(uname -m 2>/dev/null || printf unknown)
    case "$os:$arch" in
        Linux:x86_64|Linux:amd64)
            printf 'linux-x86_64'
            ;;
        *)
            die "precompiled releases currently support Linux x86_64 only (detected $os $arch). Build from source with './glui sdk' (see docs/distribution.md)."
            ;;
    esac
}

verify_sha256() {
    archive_path="$1"
    checksums_path="$2"
    archive_name=$(basename "$archive_path")

    expected=$(awk -v name="$archive_name" '
        {
            file = $2
            sub(/^\*/, "", file)
            if (file == name) {
                print $1
                exit
            }
        }
    ' "$checksums_path")

    [ -n "$expected" ] || die "checksum entry for $archive_name not found in $checksums_path"

    if command -v sha256sum >/dev/null 2>&1; then
        actual=$(sha256sum "$archive_path" | awk '{print $1}')
    elif command -v shasum >/dev/null 2>&1; then
        actual=$(shasum -a 256 "$archive_path" | awk '{print $1}')
    else
        die "neither sha256sum nor shasum is installed"
    fi

    [ "$actual" = "$expected" ] || die "SHA-256 mismatch for $archive_name (expected $expected, got $actual)"
}

resolve_home() {
    if [ -n "${GLUI_HOME:-}" ]; then
        printf '%s' "$GLUI_HOME"
    elif [ -n "${XDG_DATA_HOME:-}" ] && [ "${XDG_DATA_HOME#/}" != "$XDG_DATA_HOME" ]; then
        printf '%s/glui' "$XDG_DATA_HOME"
    elif [ -n "${HOME:-}" ]; then
        printf '%s/.local/share/glui' "$HOME"
    else
        die "set HOME or GLUI_HOME"
    fi
}

need_cmd tar
need_cmd awk
need_cmd mktemp

platform=$(detect_platform)
work=$(mktemp -d "${TMPDIR:-/tmp}/glui-install.XXXXXX")
trap 'rm -rf "$work"' EXIT HUP INT TERM

if [ -n "$LOCAL_ARCHIVE" ] || [ -n "$LOCAL_CHECKSUMS" ]; then
    [ -n "$LOCAL_ARCHIVE" ] && [ -n "$LOCAL_CHECKSUMS" ] || die "--archive and --checksums must be passed together"
    [ -f "$LOCAL_ARCHIVE" ] || die "archive not found: $LOCAL_ARCHIVE"
    [ -f "$LOCAL_CHECKSUMS" ] || die "checksums file not found: $LOCAL_CHECKSUMS"
    archive_path="$LOCAL_ARCHIVE"
    checksums_path="$LOCAL_CHECKSUMS"
else
    need_cmd curl
    if [ -z "$VERSION" ]; then
        latest_url=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest") \
            || die "failed to resolve latest release for $REPO"
        tag="${latest_url##*/}"
        case "$tag" in
            v*) ;;
            *) die "could not determine latest release tag from $latest_url (pass --version explicitly)" ;;
        esac
    else
        case "$VERSION" in
            v*) tag="$VERSION" ;;
            *) tag="v$VERSION" ;;
        esac
    fi

    base_version="${tag#v}"
    base_version="${base_version%%-*}"
    archive_name="glui-$base_version-$platform.tar.gz"
    base_url="https://github.com/$REPO/releases/download/$tag"
    archive_path="$work/$archive_name"
    checksums_path="$work/SHA256SUMS"

    printf 'Downloading %s (%s) from %s...\n' "$archive_name" "$tag" "$REPO"
    curl -fLSs --retry 3 -o "$archive_path" "$base_url/$archive_name" \
        || die "failed to download $base_url/$archive_name"
    curl -fLSs --retry 3 -o "$checksums_path" "$base_url/SHA256SUMS" \
        || die "failed to download $base_url/SHA256SUMS"
fi

verify_sha256 "$archive_path" "$checksums_path"
printf 'Verified SHA-256 for %s.\n' "$(basename "$archive_path")"

tar -xzf "$archive_path" -C "$work"
sdk_dir="$work/glui-sdk"
[ -x "$sdk_dir/glui" ] && [ -f "$sdk_dir/sdk-version" ] || die "invalid SDK archive layout (missing glui-sdk/glui)"

read -r sdk_version sdk_platform < "$sdk_dir/sdk-version"
[ "$sdk_platform" = "$platform" ] || die "archive targets $sdk_platform, expected $platform"

glui_home=$(resolve_home)
bin_dir="$glui_home/bin"
version_dir="$glui_home/versions/$sdk_version"

if [ -d "$version_dir" ]; then
    printf 'Glui SDK %s is already installed under %s.\n' "$sdk_version" "$version_dir"
    if [ "$NO_ACTIVATE" != "1" ] && [ -x "$bin_dir/glui" ]; then
        "$bin_dir/glui" toolchain use "$sdk_version"
    fi
else
    "$sdk_dir/glui" toolchain install "$sdk_dir"
    if [ "$NO_ACTIVATE" != "1" ] && [ -x "$bin_dir/glui" ]; then
        current=$("$bin_dir/glui" toolchain current 2>/dev/null || true)
        if [ "$current" != "$sdk_version" ]; then
            "$bin_dir/glui" toolchain use "$sdk_version"
        fi
    fi
fi

case ":${PATH:-}:" in
    *":$bin_dir:"*)
        printf 'Glui %s is ready. Try:\n  glui new my-app && glui dev --project my-app\n' "$sdk_version"
        ;;
    *)
        printf '\nAdd Glui to your PATH:\n  export PATH="%s:$PATH"\n' "$bin_dir"
        printf '\nThen try:\n  glui new my-app && glui dev --project my-app\n'
        ;;
esac

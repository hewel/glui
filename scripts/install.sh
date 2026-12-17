#!/bin/sh
set -eu

REPO="${GLUI_GITHUB_REPO:-hewel/glui}"
VERSION="${GLUI_VERSION:-}"
PRERELEASE="${GLUI_PRERELEASE:-0}"
NO_ACTIVATE="${GLUI_NO_ACTIVATE:-0}"
NO_MODIFY_PATH="${GLUI_NO_MODIFY_PATH:-0}"
FORCE="${GLUI_FORCE:-0}"
LOCAL_ARCHIVE=""
LOCAL_CHECKSUMS=""

if [ -t 1 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-}" != "dumb" ]; then
    C_GREEN=$(printf '\033[32m')
    C_CYAN=$(printf '\033[36m')
    C_DIM=$(printf '\033[2m')
    C_RESET=$(printf '\033[0m')
else
    C_GREEN=""
    C_CYAN=""
    C_DIM=""
    C_RESET=""
fi

if [ -t 2 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-}" != "dumb" ]; then
    C_RED=$(printf '\033[31m')
    C_YELLOW=$(printf '\033[33m')
    C_ERR_RESET=$(printf '\033[0m')
else
    C_RED=""
    C_YELLOW=""
    C_ERR_RESET=""
fi

usage() {
    cat <<'EOF'
Install a precompiled Glui SDK from GitHub Releases.

Usage:
  install.sh [OPTIONS]
  install.sh --archive PATH --checksums PATH [OPTIONS]

Options:
  --version VERSION   Install a specific release tag/version (e.g. 0.3.0, v0.3.0, v0.3.0-rc.1).
                      Defaults to the latest stable GitHub Release.
  --pre, --prerelease Install the latest GitHub Release including prereleases.
  --repo OWNER/REPO   GitHub repository to download from (default: hewel/glui).
  --no-activate       Do not switch the active toolchain if another version is already active.
  --no-modify-path    Do not automatically update shell startup files with Glui's bin directory.
  --force             Reinstall even if this SDK version is already installed.
  --archive PATH      Verify and install a local glui-*-<platform>.tar.gz archive.
  --checksums PATH    SHA256SUMS file paired with --archive.
  -h, --help          Show this help message.

Environment variables:
  GLUI_HOME             Override toolchain root (default: $XDG_DATA_HOME/glui or ~/.local/share/glui).
  GLUI_GITHUB_REPO      Same as --repo.
  GLUI_VERSION          Same as --version.
  GLUI_PRERELEASE=1     Same as --pre.
  GLUI_NO_ACTIVATE=1    Same as --no-activate.
  GLUI_NO_MODIFY_PATH=1 Same as --no-modify-path.
  GLUI_FORCE=1          Same as --force.
  NO_COLOR              Disable colored output.
EOF
}

say() {
    printf '%s\n' "$*"
}

info() {
    printf '%s==>%s %s\n' "$C_CYAN" "$C_RESET" "$*"
}

ok() {
    printf '%s✓%s %s\n' "$C_GREEN" "$C_RESET" "$*"
}

warn() {
    printf '%sglui-install: warning:%s %s\n' "$C_YELLOW" "$C_ERR_RESET" "$*" >&2
}

die() {
    printf '%sglui-install: error:%s %s\n' "$C_RED" "$C_ERR_RESET" "$*" >&2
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
        --version=*)
            VERSION="${1#*=}"
            [ -n "$VERSION" ] || die "--version requires a non-empty argument"
            shift
            ;;
        --pre|--prerelease)
            PRERELEASE=1
            shift
            ;;
        --repo)
            [ "$#" -ge 2 ] || die "--repo requires an argument"
            REPO="$2"
            shift 2
            ;;
        --repo=*)
            REPO="${1#*=}"
            [ -n "$REPO" ] || die "--repo requires a non-empty argument"
            shift
            ;;
        --no-activate)
            NO_ACTIVATE=1
            shift
            ;;
        --no-modify-path)
            NO_MODIFY_PATH=1
            shift
            ;;
        --force)
            FORCE=1
            shift
            ;;
        --archive)
            [ "$#" -ge 2 ] || die "--archive requires an argument"
            LOCAL_ARCHIVE="$2"
            shift 2
            ;;
        --archive=*)
            LOCAL_ARCHIVE="${1#*=}"
            [ -n "$LOCAL_ARCHIVE" ] || die "--archive requires a non-empty argument"
            shift
            ;;
        --checksums)
            [ "$#" -ge 2 ] || die "--checksums requires an argument"
            LOCAL_CHECKSUMS="$2"
            shift 2
            ;;
        --checksums=*)
            LOCAL_CHECKSUMS="${1#*=}"
            [ -n "$LOCAL_CHECKSUMS" ] || die "--checksums requires a non-empty argument"
            shift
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
    _os=$(uname -s 2>/dev/null || printf unknown)
    _arch=$(uname -m 2>/dev/null || printf unknown)
    case "$_os:$_arch" in
        Linux:x86_64|Linux:amd64)
            printf 'linux-x86_64'
            ;;
        *)
            die "precompiled releases currently support Linux x86_64 only (detected $_os $_arch). Build from source with './glui sdk' (see docs/distribution.md)."
            ;;
    esac
}

detect_downloader() {
    if command -v curl >/dev/null 2>&1; then
        printf 'curl'
    elif command -v wget >/dev/null 2>&1; then
        printf 'wget'
    else
        die "either curl or wget is required to download Glui"
    fi
}

download_file() {
    _url="$1"
    _dest="$2"
    case "$DOWNLOADER" in
        curl)
            curl -fLSs --retry 3 -o "$_dest" "$_url"
            ;;
        wget)
            wget -q --tries=3 -O "$_dest" "$_url"
            ;;
        *)
            die "unsupported downloader: $DOWNLOADER"
            ;;
    esac
}

resolve_latest_tag() {
    if [ "$PRERELEASE" = "1" ]; then
        _atom="$work/releases.atom"
        download_file "https://github.com/$REPO/releases.atom" "$_atom" \
            || die "failed to fetch release feed for $REPO"
        _tag=$(awk '
            /\/releases\/tag\// {
                sub(/^.*\/releases\/tag\//, "")
                sub(/["'\''<].*$/, "")
                print
                exit
            }
        ' "$_atom")
        [ -n "$_tag" ] || die "no releases found for $REPO (pass --version explicitly)"
        printf '%s' "$_tag"
        return 0
    fi

    _latest_url=""
    case "$DOWNLOADER" in
        curl)
            _latest_url=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest") \
                || die "failed to resolve latest release for $REPO"
            ;;
        wget)
            _latest_url=$(wget --spider -S --max-redirect=5 "https://github.com/$REPO/releases/latest" 2>&1 | awk '
                /^[[:space:]]*[Ll]ocation:/ {
                    loc = $2
                    sub(/\r$/, "", loc)
                }
                END { print loc }
            ')
            [ -n "$_latest_url" ] || die "failed to resolve latest release for $REPO"
            ;;
    esac

    _tag="${_latest_url##*/}"
    case "$_tag" in
        v*)
            printf '%s' "$_tag"
            ;;
        *)
            die "no stable release found for $REPO (pass --pre for the latest prerelease or --version TAG)"
            ;;
    esac
}

verify_sha256() {
    _archive_path="$1"
    _checksums_path="$2"
    _archive_name=$(basename "$_archive_path")

    _expected=$(awk -v name="$_archive_name" '
        {
            file = $2
            sub(/^\*/, "", file)
            if (file == name) {
                print $1
                exit
            }
        }
    ' "$_checksums_path")

    [ -n "$_expected" ] || die "checksum entry for $_archive_name not found in $_checksums_path"

    if command -v sha256sum >/dev/null 2>&1; then
        _actual=$(sha256sum "$_archive_path" | awk '{print $1}')
    elif command -v shasum >/dev/null 2>&1; then
        _actual=$(shasum -a 256 "$_archive_path" | awk '{print $1}')
    else
        die "neither sha256sum nor shasum is installed"
    fi

    [ "$_actual" = "$_expected" ] || die "SHA-256 mismatch for $_archive_name (expected $_expected, got $_actual)"
}

strip_trailing_slash() {
    case "$1" in
        /) printf '/' ;;
        */) printf '%s' "${1%/}" ;;
        *) printf '%s' "$1" ;;
    esac
}

default_home() {
    if [ -n "${XDG_DATA_HOME:-}" ] && [ "${XDG_DATA_HOME#/}" != "$XDG_DATA_HOME" ]; then
        printf '%s/glui' "$(strip_trailing_slash "$XDG_DATA_HOME")"
    elif [ -n "${HOME:-}" ]; then
        printf '%s/.local/share/glui' "$(strip_trailing_slash "$HOME")"
    fi
}

resolve_home() {
    if [ -n "${GLUI_HOME:-}" ]; then
        case "$GLUI_HOME" in
            *'
'*) die "GLUI_HOME must not contain newlines" ;;
        esac
        _raw="$GLUI_HOME"
        case "$_raw" in
            /*) ;;
            *) _raw="$PWD/$_raw" ;;
        esac
        strip_trailing_slash "$_raw"
    else
        _def=$(default_home)
        [ -n "$_def" ] || die "set HOME or GLUI_HOME"
        printf '%s' "$_def"
    fi
}

display_path() {
    _dp="$1"
    if [ -n "${HOME:-}" ]; then
        _h=$(strip_trailing_slash "$HOME")
        case "$_dp" in
            "$_h")
                printf '~'
                return 0
                ;;
            "$_h/"*)
                printf '~/%s' "${_dp#"$_h/"}"
                return 0
                ;;
        esac
    fi
    printf '%s' "$_dp"
}

format_reload_path() {
    _rp="$1"
    case "$_rp" in
        *[[:space:]\"\'\\\$]*)
            printf '"%s"' "$(escape_chars '\"$`' "$_rp")"
            ;;
        *)
            display_path "$_rp"
            ;;
    esac
}

escape_chars() {
    CHARS="$1" VAL="$2" awk '
        BEGIN {
            chars = ENVIRON["CHARS"]
            s = ENVIRON["VAL"]
            out = ""
            for (i = 1; i <= length(s); i++) {
                c = substr(s, i, 1)
                if (index(chars, c) > 0) out = out "\\"
                out = out c
            }
            printf "%s", out
        }
    '
}

format_shell_path() {
    _kind="$1"
    _path="$2"
    _h=""
    if [ -n "${HOME:-}" ]; then
        _h=$(strip_trailing_slash "$HOME")
    fi

    if [ -n "$_h" ] && [ "${_path#"$_h/"}" != "$_path" ]; then
        _rel="${_path#"$_h/"}"
        case "$_kind" in
            posix|csh)
                printf '$HOME/%s' "$(escape_chars '\"$`' "$_rel")"
                ;;
            fish)
                printf '$HOME/%s' "$(escape_chars '\"$' "$_rel")"
                ;;
            nu)
                printf '($env.HOME | path join "%s")' "$(escape_chars '\"' "$_rel")"
                ;;
        esac
    else
        case "$_kind" in
            posix|csh)
                escape_chars '\"$`' "$_path"
                ;;
            fish)
                escape_chars '\"$' "$_path"
                ;;
            nu)
                printf '"%s"' "$(escape_chars '\"' "$_path")"
                ;;
        esac
    fi
}

detect_shell() {
    _sh="${SHELL:-}"
    if [ -z "$_sh" ] && [ -r /etc/passwd ] && command -v id >/dev/null 2>&1; then
        _user=$(id -un 2>/dev/null || true)
        if [ -n "$_user" ]; then
            _sh=$(awk -F: -v u="$_user" '$1 == u { print $7; exit }' /etc/passwd)
        fi
    fi
    _sh="${_sh##*/}"
    _sh="${_sh#-}"
    case "$_sh" in
        bash|zsh|fish|ksh|mksh|dash|ash|sh|csh|tcsh|nu)
            printf '%s' "$_sh"
            ;;
        *)
            printf 'unknown'
            ;;
    esac
}

list_add_unique() {
    _list="$1"
    _item="$2"
    case "
$_list
" in
        *"
$_item
"*)
            printf '%s' "$_list"
            ;;
        *)
            if [ -z "$_list" ]; then
                printf '%s' "$_item"
            else
                printf '%s\n%s' "$_list" "$_item"
            fi
            ;;
    esac
}

ensure_writable_target() {
    _target="$1"
    if [ -e "$_target" ] || [ -L "$_target" ]; then
        if [ ! -w "$_target" ]; then
            warn "skipping read-only profile: $(display_path "$_target")"
            return 1
        fi
        return 0
    fi
    _parent=$(dirname "$_target")
    if [ ! -d "$_parent" ]; then
        mkdir -p "$_parent" 2>/dev/null || {
            warn "cannot create directory for profile: $(display_path "$_target")"
            return 1
        }
    fi
    if [ ! -w "$_parent" ]; then
        warn "skipping unwritable profile directory: $(display_path "$_parent")"
        return 1
    fi
    return 0
}

profile_has_bin() {
    _file="$1"
    _alt_pattern="$2"
    [ -f "$_file" ] || return 1
    if grep -Fq -- "$bin_dir" "$_file" 2>/dev/null; then
        return 0
    fi
    if [ -n "$_alt_pattern" ] && grep -Fq -- "$_alt_pattern" "$_file" 2>/dev/null; then
        return 0
    fi
    return 1
}

append_profile_block() {
    _file="$1"
    _alt_pattern="$2"
    _block="$3"

    if profile_has_bin "$_file" "$_alt_pattern"; then
        return 0
    fi

    ensure_writable_target "$_file" || return 1

    if [ -s "$_file" ]; then
        if [ "$(tail -c 1 "$_file" | wc -l)" -eq 0 ]; then
            printf '\n' >> "$_file"
        fi
        printf '\n' >> "$_file"
    fi
    printf '%s\n' "$_block" >> "$_file"
    UPDATED_PROFILES=$(list_add_unique "$UPDATED_PROFILES" "$_file")
    return 0
}

build_posix_block() {
    _p_bin=$(format_shell_path posix "$bin_dir")
    if [ "$custom_glui_home" = "1" ]; then
        _p_home=$(format_shell_path posix "$glui_home")
        printf '# Added by Glui installer\nexport GLUI_HOME="%s"\ncase ":${PATH}:" in\n  *:"%s":*) ;;\n  *) export PATH="%s:$PATH" ;;\nesac' \
            "$_p_home" "$_p_bin" "$_p_bin"
    else
        printf '# Added by Glui installer\ncase ":${PATH}:" in\n  *:"%s":*) ;;\n  *) export PATH="%s:$PATH" ;;\nesac' \
            "$_p_bin" "$_p_bin"
    fi
}

build_csh_block() {
    _c_bin=$(format_shell_path csh "$bin_dir")
    if [ "$custom_glui_home" = "1" ]; then
        _c_home=$(format_shell_path csh "$glui_home")
        printf '# Added by Glui installer\nsetenv GLUI_HOME "%s"\nsetenv PATH "%s:$PATH"' \
            "$_c_home" "$_c_bin"
    else
        printf '# Added by Glui installer\nsetenv PATH "%s:$PATH"' "$_c_bin"
    fi
}

build_fish_block() {
    _f_bin=$(format_shell_path fish "$bin_dir")
    if [ "$custom_glui_home" = "1" ]; then
        _f_home=$(format_shell_path fish "$glui_home")
        printf '# Added by Glui installer\nset -gx GLUI_HOME "%s"\nif not contains -- "%s" $PATH\n    set -gx PATH "%s" $PATH\nend' \
            "$_f_home" "$_f_bin" "$_f_bin"
    else
        printf '# Added by Glui installer\nif not contains -- "%s" $PATH\n    set -gx PATH "%s" $PATH\nend' \
            "$_f_bin" "$_f_bin"
    fi
}

build_nu_block() {
    _n_bin=$(format_shell_path nu "$bin_dir")
    if [ "$custom_glui_home" = "1" ]; then
        _n_home=$(format_shell_path nu "$glui_home")
        printf '# Added by Glui installer\n$env.GLUI_HOME = %s\n$env.PATH = ($env.PATH | prepend %s | uniq)' \
            "$_n_home" "$_n_bin"
    else
        printf '# Added by Glui installer\n$env.PATH = ($env.PATH | prepend %s | uniq)' "$_n_bin"
    fi
}

configure_fish_profile() {
    _fish_dir="$1"
    _fish_conf_d="$_fish_dir/conf.d/glui.fish"
    _fish_cfg="$_fish_dir/config.fish"
    _fish_alt=$(format_shell_path fish "$bin_dir")

    if [ ! -e "$_fish_conf_d" ] && profile_has_bin "$_fish_cfg" "$_fish_alt"; then
        FISH_PROFILE_USED="$_fish_cfg"
        return 0
    fi

    _fish_tmp="$work/glui.fish"
    printf '%s\n' "$(build_fish_block)" > "$_fish_tmp"

    if [ -f "$_fish_conf_d" ] && cmp -s "$_fish_tmp" "$_fish_conf_d" 2>/dev/null; then
        FISH_PROFILE_USED="$_fish_conf_d"
        return 0
    fi

    ensure_writable_target "$_fish_conf_d" || return 1
    cat "$_fish_tmp" > "$_fish_conf_d"
    UPDATED_PROFILES=$(list_add_unique "$UPDATED_PROFILES" "$_fish_conf_d")
    FISH_PROFILE_USED="$_fish_conf_d"
    return 0
}

configure_shell_paths() {
    UPDATED_PROFILES=""
    PRIMARY_PROFILE=""
    PRIMARY_RELOAD_CMD=""
    FISH_PROFILE_USED=""

    if [ -z "${HOME:-}" ] || [ ! -d "$HOME" ]; then
        warn "HOME is not set to an existing directory; skipping shell profile updates"
        return 0
    fi

    _home=$(strip_trailing_slash "$HOME")
    _xdg_cfg="${XDG_CONFIG_HOME:-$_home/.config}"
    _xdg_cfg=$(strip_trailing_slash "$_xdg_cfg")
    _os=$(uname -s 2>/dev/null || printf unknown)

    _posix_block=$(build_posix_block)
    _posix_alt=$(format_shell_path posix "$bin_dir")
    _csh_block=$(build_csh_block)
    _csh_alt=$(format_shell_path csh "$bin_dir")
    _nu_block=$(build_nu_block)
    _nu_alt=$(format_shell_path nu "$bin_dir")

    # Zsh
    _zdotdir="${ZDOTDIR:-$_home}"
    _zdotdir=$(strip_trailing_slash "$_zdotdir")
    _zshrc="$_zdotdir/.zshrc"
    if [ "$DETECTED_SHELL" = "zsh" ] || [ -f "$_zshrc" ]; then
        if append_profile_block "$_zshrc" "$_posix_alt" "$_posix_block" && [ "$DETECTED_SHELL" = "zsh" ]; then
            PRIMARY_PROFILE="$_zshrc"
            PRIMARY_RELOAD_CMD="source $(format_reload_path "$_zshrc")"
        fi
    fi

    # Bash
    _bashrc="$_home/.bashrc"
    _bash_profile="$_home/.bash_profile"
    if [ "$DETECTED_SHELL" = "bash" ]; then
        if [ "$_os" = "Darwin" ] && [ ! -f "$_bashrc" ]; then
            if append_profile_block "$_bash_profile" "$_posix_alt" "$_posix_block"; then
                PRIMARY_PROFILE="$_bash_profile"
                PRIMARY_RELOAD_CMD="source $(format_reload_path "$_bash_profile")"
            fi
        else
            if append_profile_block "$_bashrc" "$_posix_alt" "$_posix_block"; then
                PRIMARY_PROFILE="$_bashrc"
                PRIMARY_RELOAD_CMD="source $(format_reload_path "$_bashrc")"
            fi
            if [ -f "$_bash_profile" ]; then
                append_profile_block "$_bash_profile" "$_posix_alt" "$_posix_block" || true
            fi
        fi
    else
        if [ -f "$_bashrc" ]; then
            append_profile_block "$_bashrc" "$_posix_alt" "$_posix_block" || true
        fi
        if [ -f "$_bash_profile" ]; then
            append_profile_block "$_bash_profile" "$_posix_alt" "$_posix_block" || true
        fi
    fi

    # Ksh / Mksh
    _kshrc="$_home/.kshrc"
    if [ "$DETECTED_SHELL" = "ksh" ] || [ "$DETECTED_SHELL" = "mksh" ] || [ -f "$_kshrc" ]; then
        if append_profile_block "$_kshrc" "$_posix_alt" "$_posix_block"; then
            if [ "$DETECTED_SHELL" = "ksh" ] || [ "$DETECTED_SHELL" = "mksh" ]; then
                PRIMARY_PROFILE="$_kshrc"
                PRIMARY_RELOAD_CMD=". $(format_reload_path "$_kshrc")"
            fi
        fi
    fi

    # POSIX sh / dash / ash / login profile
    _profile="$_home/.profile"
    if [ -f "$_profile" ] \
        || [ "$DETECTED_SHELL" = "sh" ] \
        || [ "$DETECTED_SHELL" = "dash" ] \
        || [ "$DETECTED_SHELL" = "ash" ] \
        || [ "$DETECTED_SHELL" = "unknown" ]; then
        if append_profile_block "$_profile" "$_posix_alt" "$_posix_block"; then
            case "$DETECTED_SHELL" in
                sh|dash|ash|unknown)
                    PRIMARY_PROFILE="$_profile"
                    PRIMARY_RELOAD_CMD=". $(format_reload_path "$_profile")"
                    ;;
            esac
        fi
    fi

    # Fish
    _fish_dir="$_xdg_cfg/fish"
    if [ "$DETECTED_SHELL" = "fish" ] || [ -d "$_fish_dir" ] || [ -f "$_fish_dir/config.fish" ]; then
        if configure_fish_profile "$_fish_dir" && [ "$DETECTED_SHELL" = "fish" ]; then
            PRIMARY_PROFILE="$FISH_PROFILE_USED"
            PRIMARY_RELOAD_CMD="source $(format_reload_path "$FISH_PROFILE_USED")"
        fi
    fi

    # Csh / Tcsh
    _tcshrc="$_home/.tcshrc"
    _cshrc="$_home/.cshrc"
    if [ "$DETECTED_SHELL" = "tcsh" ] || [ -f "$_tcshrc" ]; then
        if append_profile_block "$_tcshrc" "$_csh_alt" "$_csh_block" && [ "$DETECTED_SHELL" = "tcsh" ]; then
            PRIMARY_PROFILE="$_tcshrc"
            PRIMARY_RELOAD_CMD="source $(format_reload_path "$_tcshrc")"
        fi
    fi
    if [ "$DETECTED_SHELL" = "csh" ] || { [ -f "$_cshrc" ] && [ ! -f "$_tcshrc" ]; }; then
        if append_profile_block "$_cshrc" "$_csh_alt" "$_csh_block" && [ "$DETECTED_SHELL" = "csh" ]; then
            PRIMARY_PROFILE="$_cshrc"
            PRIMARY_RELOAD_CMD="source $(format_reload_path "$_cshrc")"
        fi
    fi

    # Nushell
    _nu_dir="$_xdg_cfg/nushell"
    if [ "$_os" = "Darwin" ] && [ -z "${XDG_CONFIG_HOME:-}" ] && [ -d "$_home/Library/Application Support/nushell" ]; then
        _nu_dir="$_home/Library/Application Support/nushell"
    fi
    _nu_env="$_nu_dir/env.nu"
    _nu_cfg="$_nu_dir/config.nu"
    _nu_target=""
    if [ -f "$_nu_env" ]; then
        _nu_target="$_nu_env"
    elif [ -f "$_nu_cfg" ]; then
        _nu_target="$_nu_cfg"
    elif [ "$DETECTED_SHELL" = "nu" ]; then
        _nu_target="$_nu_env"
    fi
    if [ -n "$_nu_target" ]; then
        if append_profile_block "$_nu_target" "$_nu_alt" "$_nu_block" && [ "$DETECTED_SHELL" = "nu" ]; then
            PRIMARY_PROFILE="$_nu_target"
            PRIMARY_RELOAD_CMD="source $(format_reload_path "$_nu_target")"
        fi
    fi
}

print_manual_path_hint() {
    case "$DETECTED_SHELL" in
        fish)
            _f_bin=$(format_shell_path fish "$bin_dir")
            say ""
            say "Add Glui to your PATH (fish):"
            if [ "$custom_glui_home" = "1" ]; then
                say "  set -gx GLUI_HOME \"$(format_shell_path fish "$glui_home")\""
            fi
            say "  fish_add_path \"$_f_bin\""
            ;;
        csh|tcsh)
            _c_bin=$(format_shell_path csh "$bin_dir")
            say ""
            say "Add Glui to your PATH ($DETECTED_SHELL):"
            if [ "$custom_glui_home" = "1" ]; then
                say "  setenv GLUI_HOME \"$(format_shell_path csh "$glui_home")\""
            fi
            say "  setenv PATH \"$_c_bin:\$PATH\""
            ;;
        nu)
            _n_bin=$(format_shell_path nu "$bin_dir")
            say ""
            say "Add Glui to your PATH (nushell):"
            if [ "$custom_glui_home" = "1" ]; then
                say "  \$env.GLUI_HOME = $(format_shell_path nu "$glui_home")"
            fi
            say "  \$env.PATH = (\$env.PATH | prepend $_n_bin | uniq)"
            ;;
        *)
            _p_bin=$(format_shell_path posix "$bin_dir")
            say ""
            say "Add Glui to your PATH:"
            if [ "$custom_glui_home" = "1" ]; then
                say "  export GLUI_HOME=\"$(format_shell_path posix "$glui_home")\""
            fi
            say "  export PATH=\"$_p_bin:\$PATH\""
            ;;
    esac
}

need_cmd tar
need_cmd awk
need_cmd mktemp
need_cmd grep
need_cmd tail
need_cmd wc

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
    DOWNLOADER=$(detect_downloader)
    if [ -z "$VERSION" ]; then
        tag=$(resolve_latest_tag)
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

    info "Downloading $archive_name ($tag) from $REPO..."
    download_file "$base_url/$archive_name" "$archive_path" \
        || die "failed to download $base_url/$archive_name"
    download_file "$base_url/SHA256SUMS" "$checksums_path" \
        || die "failed to download $base_url/SHA256SUMS"
fi

verify_sha256 "$archive_path" "$checksums_path"
ok "Verified SHA-256 for $(basename "$archive_path")."

tar -xzf "$archive_path" -C "$work"
sdk_dir="$work/glui-sdk"
[ -x "$sdk_dir/glui" ] && [ -f "$sdk_dir/sdk-version" ] || die "invalid SDK archive layout (missing glui-sdk/glui)"

read -r sdk_version sdk_platform < "$sdk_dir/sdk-version"
[ "$sdk_platform" = "$platform" ] || die "archive targets $sdk_platform, expected $platform"

glui_home=$(resolve_home)
default_glui_home=$(default_home)
custom_glui_home=0
if [ -n "${GLUI_HOME:-}" ] && [ "$glui_home" != "$default_glui_home" ]; then
    custom_glui_home=1
fi
bin_dir="$glui_home/bin"
version_dir="$glui_home/versions/$sdk_version"

if [ -d "$version_dir" ] && [ "$FORCE" != "1" ]; then
    info "Glui SDK $sdk_version is already installed under $(display_path "$version_dir") (pass --force to reinstall)."
    if [ "$NO_ACTIVATE" != "1" ] && [ -x "$bin_dir/glui" ]; then
        "$bin_dir/glui" toolchain use "$sdk_version"
    fi
else
    backup_version=""
    backup_launcher=""
    if [ "$FORCE" = "1" ]; then
        if [ -d "$version_dir" ]; then
            backup_version="$glui_home/versions/.glui-backup-$$"
            rm -rf "$backup_version"
            mv "$version_dir" "$backup_version"
        fi
        if [ -e "$bin_dir/glui" ]; then
            backup_launcher="$bin_dir/.glui-launcher-backup-$$"
            rm -f "$backup_launcher"
            mv "$bin_dir/glui" "$backup_launcher"
        fi
    fi

    if ! "$sdk_dir/glui" toolchain install "$sdk_dir" >/dev/null; then
        if [ -n "$backup_version" ] && [ -d "$backup_version" ]; then
            rm -rf "$version_dir"
            mv "$backup_version" "$version_dir"
        fi
        if [ -n "$backup_launcher" ] && [ -e "$backup_launcher" ]; then
            rm -f "$bin_dir/glui"
            mv "$backup_launcher" "$bin_dir/glui"
        fi
        die "failed to install Glui SDK $sdk_version"
    fi

    [ -z "$backup_version" ] || rm -rf "$backup_version"
    [ -z "$backup_launcher" ] || rm -f "$backup_launcher"

    if [ "$NO_ACTIVATE" != "1" ] && [ -x "$bin_dir/glui" ]; then
        current=$("$bin_dir/glui" toolchain current 2>/dev/null || true)
        if [ "$current" != "$sdk_version" ]; then
            "$bin_dir/glui" toolchain use "$sdk_version"
        fi
    fi
    ok "Installed Glui SDK $sdk_version to $(display_path "$glui_home")."
fi

DETECTED_SHELL=$(detect_shell)
UPDATED_PROFILES=""
PRIMARY_PROFILE=""
PRIMARY_RELOAD_CMD=""

if [ "$NO_MODIFY_PATH" != "1" ]; then
    configure_shell_paths
    if [ -n "$UPDATED_PROFILES" ]; then
        ok "Added Glui to PATH in:"
        printf '%s\n' "$UPDATED_PROFILES" | while IFS= read -r _p; do
            [ -z "$_p" ] || printf '  %s\n' "$(display_path "$_p")"
        done
    fi
fi

case ":${PATH:-}:" in
    *":$bin_dir:"*)
        ok "Glui $sdk_version is ready."
        say "  ${C_DIM}glui new my-app && glui dev --project my-app${C_RESET}"
        ;;
    *)
        if [ "$NO_MODIFY_PATH" != "1" ] && [ -n "$PRIMARY_RELOAD_CMD" ]; then
            say ""
            say "Restart your shell or run:"
            say "  ${C_CYAN}${PRIMARY_RELOAD_CMD}${C_RESET}"
            say ""
            say "Then try:"
            say "  ${C_DIM}glui new my-app && glui dev --project my-app${C_RESET}"
        else
            print_manual_path_hint
            say ""
            say "Then try:"
            say "  ${C_DIM}glui new my-app && glui dev --project my-app${C_RESET}"
        fi
        ;;
esac

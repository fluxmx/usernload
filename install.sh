#!/usr/bin/env bash
# Keep execution at the end so a truncated pipe cannot start an installation.
set -euo pipefail

# GitHub Actions pins both values in the published installer.
release_tag=latest
release_digest=''

fail() {
    printf 'usernload: %s\n' "$*" >&2
    exit 1
}

download() {
    curl -q -fsSL --proto '=https' --retry 2 --connect-timeout 10 --max-time 60 "$1"
}

main() {
    local base ref expected='' actual manifest
    local dir target src='' script url version dep
    dir=${USERNLOAD_BIN_DIR:-"$HOME/.local/bin"}
    target="$dir/usernload"
    case "${1:-}" in
        -h|--help)
            echo 'Usage: bash install.sh [--uninstall]'
            echo 'USERNLOAD_BIN_DIR selects the install directory (default ~/.local/bin).'
            echo 'USERNLOAD_REF overrides the release tag for downloads (e.g. v0.8.2).'
            return ;;
        ''|--uninstall) ;;
        *) fail 'Unknown option. Use --help.' ;;
    esac
    (( $# <= 1 )) || fail 'Too many arguments.'
    [[ ! -L "$target" ]] || fail "Refusing to replace or remove the symlink $target"
    if [[ -e "$target" ]]; then
        [[ -f "$target" ]] && grep -Fqx '# usernload standalone CLI' "$target" ||
            fail "Unrecognized file at $target. Choose another USERNLOAD_BIN_DIR."
    fi
    if [[ ${1:-} == --uninstall ]]; then
        if [[ -f "$target" ]]; then
            rm -- "$target"
            printf 'Removed %s\n' "$target"
        else
            printf 'Not installed at %s\n' "$target"
        fi
        return
    fi

    [[ $(uname -s) == Linux ]] || fail 'Linux is required.'
    for dep in python3 ip ss; do
        command -v "$dep" >/dev/null || fail "Missing $dep. Install Python 3 and iproute2."
    done
    python3 -c 'import curses, sys; sys.exit(sys.version_info < (3, 9))' ||
        fail 'Python 3.9+ with curses is required.'
    [[ -d /sys/class/net ]] || fail 'Mount sysfs to expose /sys/class/net.'

    script=${BASH_SOURCE[0]:-}
    if [[ -n "$script" && -f "$script" ]]; then
        src="$(dirname -- "$script")/usernload.py"
    fi
    mkdir -p -- "$dir"
    tmp=$(mktemp -- "$dir/.usernload.XXXXXXXX")
    trap 'rm -f -- "$tmp"' EXIT
    if [[ -n "$src" && -f "$src" ]]; then
        cat -- "$src" > "$tmp"
    else
        command -v curl >/dev/null || fail 'Install curl to download usernload.'
        ref=${USERNLOAD_REF:-$release_tag}
        base=https://github.com/fluxmx/usernload/releases
        if [[ "$ref" == latest ]]; then
            base="$base/latest/download"
        elif [[ "$ref" =~ ^v[0-9]+[.][0-9]+[.][0-9]+$ ]]; then
            base="$base/download/$ref"
        else
            fail 'USERNLOAD_REF must be latest or a stable tag such as v0.8.2.'
        fi
        if [[ "$ref" != "$release_tag" || -z "$release_digest" ]]; then
            manifest=$(download "$base/SHA256SUMS") || fail 'Could not fetch SHA256SUMS.'
            expected=$(awk '$2 == "usernload.py" {print $1}' <<< "$manifest")
            [[ "$expected" =~ ^[0-9a-f]{64}$ ]] || fail 'Invalid checksum manifest.'
        fi
        url="$base/usernload.py"
        download "$url" > "$tmp" || fail "Download failed from $url"
    fi
    expected=${expected:-$release_digest}
    if [[ -n "$expected" ]]; then
        actual=$(sha256sum < "$tmp")
        [[ "${actual%% *}" == "$expected" ]] || fail 'SHA256 mismatch for usernload.py.'
    fi
    grep -Fqx '# usernload standalone CLI' "$tmp" || fail 'Unexpected script content.'
    version=$(python3 "$tmp" --version) || fail 'The candidate failed its version check.'
    [[ "$version" == 'usernload '* ]] || fail 'Unexpected version output.'
    chmod 755 "$tmp"
    mv -fT -- "$tmp" "$target"
    trap - EXIT
    printf 'Installed %s at %s\n' "$version" "$target"
    if [[ $(command -v usernload || true) != "$target" ]]; then
        printf 'To use this version, run:\n  export PATH=%q:"$PATH"\n' "$dir"
    fi
}

main "$@"

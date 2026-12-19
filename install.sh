#!/usr/bin/env bash
# Keep execution at the end so a truncated pipe cannot start an installation.
set -euo pipefail

# GitHub Actions pins the tag and both checksums in the published installer.
release_tag=latest
digest_x86_64=''
digest_aarch64=''

fail() {
    printf 'usernload: %s\n' "$*" >&2
    exit 1
}

download() {
    curl -q -fsSL --proto '=https' --retry 2 --connect-timeout 10 --max-time 60 "$1"
}

main() {
    local arch asset release_digest root base ref expected='' actual manifest
    local dir target src='' script url version dep
    dir=${USERNLOAD_BIN_DIR:-"$HOME/.local/bin"}
    target="$dir/usernload"
    case "${1:-}" in
        -h|--help)
            echo 'Usage: bash install.sh [--uninstall]'
            echo 'USERNLOAD_BIN_DIR selects the install directory (default ~/.local/bin).'
            echo 'USERNLOAD_REF overrides the release tag for downloads (e.g. v2.0.0).'
            return ;;
        ''|--uninstall) ;;
        *) fail 'Unknown option. Use --help.' ;;
    esac
    (( $# <= 1 )) || fail 'Too many arguments.'
    [[ ! -L "$target" ]] || fail "Refusing to replace or remove the symlink $target"
    if [[ -e "$target" ]]; then
        [[ -f "$target" ]] && {
            grep -aFq 'usernload standalone Rust CLI' "$target" ||
                grep -aFqx '# usernload standalone CLI' "$target"
        } ||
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
    for dep in ip ss; do
        command -v "$dep" >/dev/null || fail "Missing $dep. Install iproute2."
    done
    [[ -d /sys/class/net ]] || fail 'Mount sysfs to expose /sys/class/net.'

    script=${BASH_SOURCE[0]:-}
    if [[ -n "$script" && -f "$script" ]]; then
        root=$(cd -- "$(dirname -- "$script")" && pwd)
        if [[ -f "$root/Cargo.toml" && -f "$root/src/main.rs" && "$release_tag" == latest ]]; then
            command -v cargo >/dev/null || fail 'Building from source requires Cargo. Use a prebuilt release instead.'
            (cd "$root" && cargo build --release --locked --target-dir "$root/target")
            src="$root/target/release/usernload"
        fi
    fi
    mkdir -p -- "$dir"
    tmp=$(mktemp -- "$dir/.usernload.XXXXXXXX")
    trap 'rm -f -- "$tmp"' EXIT
    if [[ -n "$src" && -f "$src" ]]; then
        cat -- "$src" > "$tmp"
    else
        case $(uname -m) in
            x86_64|amd64) arch=x86_64; release_digest=$digest_x86_64 ;;
            aarch64|arm64) arch=aarch64; release_digest=$digest_aarch64 ;;
            *) fail 'No prebuilt binary for this architecture. Build from the source checkout.' ;;
        esac
        asset=usernload-linux-$arch
        expected=$release_digest
        command -v curl >/dev/null || fail 'Install curl to download usernload.'
        ref=${USERNLOAD_REF:-$release_tag}
        base=https://github.com/fluxmx/usernload/releases
        if [[ "$ref" == latest ]]; then
            base="$base/latest/download"
        elif [[ "$ref" =~ ^v[0-9]+[.][0-9]+[.][0-9]+$ ]]; then
            base="$base/download/$ref"
        else
            fail 'USERNLOAD_REF must be latest or a stable tag such as v2.0.0.'
        fi
        if [[ "$ref" != "$release_tag" || -z "$release_digest" ]]; then
            manifest=$(download "$base/SHA256SUMS") || fail 'Could not fetch SHA256SUMS.'
            expected=$(awk -v asset="$asset" '$2 == asset {print $1}' <<< "$manifest")
            [[ "$expected" =~ ^[0-9a-f]{64}$ ]] || fail 'Invalid checksum manifest.'
        fi
        url="$base/$asset"
        download "$url" > "$tmp" || fail "Download failed from $url"
    fi
    if [[ -n "$expected" ]]; then
        actual=$(sha256sum < "$tmp")
        [[ "${actual%% *}" == "$expected" ]] || fail 'SHA256 mismatch for usernload.'
    fi
    grep -aFq 'usernload standalone Rust CLI' "$tmp" || fail 'Unexpected executable.'
    chmod 755 "$tmp"
    version=$("$tmp" --version) || fail 'The candidate failed its version check.'
    [[ "$version" == 'usernload '* ]] || fail 'Unexpected version output.'
    mv -fT -- "$tmp" "$target"
    trap - EXIT
    printf 'Installed %s at %s\n' "$version" "$target"
    if [[ $(command -v usernload || true) != "$target" ]]; then
        printf 'To use this version, run:\n  export PATH=%q:"$PATH"\n' "$dir"
    fi
}

main "$@"

#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export USERNLOAD_BIN_DIR="$work/bin with spaces"
target="$USERNLOAD_BIN_DIR/usernload"
bash install.sh
cmp usernload.py "$target"
"$target" --version
printf '\n# old version\n' >> "$target"

# Stream the real installer from a file. Substitute only the GitHub response.
export fixture="$PWD/usernload.py"
export USERNLOAD_REF=test-ref
curl() {
    [[ "$*" == *"https://raw.githubusercontent.com/fluxmx/usernload/test-ref/usernload.py" ]] || return 1
    while [[ "$1" != --output ]]; do shift; done
    cp "$fixture" "$2"
}
export -f curl
pipe_install() {
    (cd "$work" && command curl -fsSL "file://$OLDPWD/install.sh" | bash -s -- "$@")
}
pipe_install
cmp usernload.py "$target"
fixture="$work/broken"
echo 'invalid response' > "$fixture"
if pipe_install; then exit 1; fi
cmp usernload.py "$target"
fixture="$work/missing"
if pipe_install; then exit 1; fi
cmp usernload.py "$target"
pipe_install --uninstall
[[ ! -e "$target" ]]
echo unrelated > "$target"
if bash install.sh; then exit 1; fi
grep -qx unrelated "$target"
ln -sf "$fixture" "$target"
if bash install.sh; then exit 1; fi
[[ -L "$target" ]]
echo 'Installer tests passed'

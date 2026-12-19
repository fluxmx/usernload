#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export USERNLOAD_BIN_DIR="$work/bin with spaces"
target="$USERNLOAD_BIN_DIR/usernload"
bash install.sh
cmp target/release/usernload "$target"
"$target" --version
printf '#!/usr/bin/env python3\n# usernload standalone CLI\n' > "$target"

# Stream the real installer from a file. Substitute only the GitHub response.
unset USERNLOAD_REF
export fixture="$PWD/target/release/usernload"
export fixture_manifest="$work/SHA256SUMS"
export fixture_base=https://github.com/fluxmx/usernload/releases
export route=latest/download
installer="$PWD/install.sh"
tag=v$(target/release/usernload --version | cut -d' ' -f2)
cp install.sh LICENSE "$work/"
for arch in x86_64 aarch64; do
    cp "$fixture" "$work/usernload-linux-$arch"
done
(cd "$work" && bash "$OLDPWD/.github/prepare-release.sh" "$tag" && sha256sum -c SHA256SUMS)
curl() {
    case "${!#}" in
        "$fixture_base/$route/usernload-linux-$(uname -m)") cat "$fixture" ;;
        "$fixture_base/$route/SHA256SUMS") cat "$fixture_manifest" ;;
        *) return 1 ;;
    esac
}
export -f curl
pipe_install() {
    (cd "$work" && command curl -fsSL "file://$installer" | bash -s -- "$@")
}
pipe_install
cmp target/release/usernload "$target"
installer="$work/install.sh"
route="download/$tag"
fixture_manifest="$work/no-manifest-needed"
pipe_install
cmp target/release/usernload "$target"
fixture_manifest="$work/SHA256SUMS"
route=download/v1.2.3
USERNLOAD_REF=v1.2.3 pipe_install
route="download/$tag"
fixture="$work/broken"
cp target/release/usernload "$fixture"
echo '# changed after packaging' >> "$fixture"
if pipe_install; then exit 1; fi
cmp target/release/usernload "$target"
fixture="$work/missing"
if pipe_install; then exit 1; fi
cmp target/release/usernload "$target"
pipe_install --uninstall
[[ ! -e "$target" ]]
echo unrelated > "$target"
if bash install.sh; then exit 1; fi
grep -qx unrelated "$target"
ln -sf "$fixture" "$target"
if bash install.sh; then exit 1; fi
[[ -L "$target" ]]
echo 'Installer tests passed'

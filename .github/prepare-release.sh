#!/usr/bin/env bash
# Run in a disposable checkout with both Linux binaries already staged.
set -euo pipefail
tag=${1:?Expected a stable release tag}
[[ "$tag" =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]
version=$(./usernload-linux-x86_64 --version)
if [[ "$version" != "usernload ${tag#v}" ]]; then
    echo "::error::Tag $tag does not match $version"
    exit 1
fi
sed -i "s/^release_tag=latest$/release_tag=$tag/" install.sh
grep -Fxq "release_tag=$tag" install.sh
for arch in x86_64 aarch64; do
    digest=$(sha256sum "usernload-linux-$arch")
    digest=${digest%% *}
    sed -i "s/^digest_$arch=''$/digest_$arch=$digest/" install.sh
    grep -Fxq "digest_$arch=$digest" install.sh
done
bash -n install.sh
sha256sum usernload-linux-{x86_64,aarch64} install.sh LICENSE > SHA256SUMS

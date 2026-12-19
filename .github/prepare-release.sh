#!/usr/bin/env bash
# Run in a disposable checkout before packaging the release assets.
set -euo pipefail
tag=${1:?Expected a stable release tag}
[[ "$tag" =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]
version=$(python3 usernload.py --version)
if [[ "$version" != "usernload ${tag#v}" ]]; then
    echo "::error::Tag $tag does not match $version"
    exit 1
fi
digest=$(sha256sum usernload.py)
digest=${digest%% *}
sed -i -e "s/^release_tag=latest$/release_tag=$tag/" \
       -e "s/^release_digest=''$/release_digest=$digest/" install.sh
grep -Fxq "release_tag=$tag" install.sh
grep -Fxq "release_digest=$digest" install.sh
bash -n install.sh
sha256sum usernload.py install.sh LICENSE > SHA256SUMS

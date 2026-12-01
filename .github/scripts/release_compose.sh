#!/usr/bin/env bash
# Writes the release's compose.yaml to the file named, from the one in the
# repository: each service's image becomes the one the Release workflow has
# just pushed, by version and digest, in place of ${RELEASE…}, so the server
# runs exactly what this release built. Run by the Release workflow
# (.github/workflows/release.yml), which sets IMAGES (the images' name before
# -site, -prices, -orders and -tales), TAG, and SITE, PRICES, ORDERS and
# TALES (their digests).
set -euo pipefail

fail() {
    echo "::error::$1"
    exit 1
}

out="$1"
cp compose.yaml "$out"
for service in site prices orders tales; do
    digest_name="${service^^}"
    digest="${!digest_name:-}"
    [[ $digest =~ ^sha256:[0-9a-f]{64}$ ]] ||
        fail "The $service image's digest is \"$digest\", which isn't a digest."
    image="$IMAGES-$service:$TAG@$digest"
    sed -i -E "s#^( *image: )[^ ]*/aether-allure-$service:.*#\\1$image#" "$out"
    grep -qxF "    image: $image" "$out" ||
        fail "compose.yaml has no image line for the $service service."
done
if grep -E '^ *image:' "$out" | grep -vq '@sha256:'; then
    fail "compose.yaml has an image the Release workflow didn't push."
fi

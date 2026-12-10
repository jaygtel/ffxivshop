#!/usr/bin/env bash
# Sends the four Docker Hub overviews, docs/dockerhub/site.md, prices.md,
# orders.md and tales.md, to their repositories on Docker Hub, so each
# repository's page describes the release that has just been made. The files
# are the master copy: an edit made on Docker Hub by hand is replaced the
# next time this runs. The short descriptions and categories aren't touched.
#
# With --check it only makes sure each file is there, isn't empty and is
# under the size Docker Hub takes. The Build check runs it that way for every
# pull request (.github/workflows/build.yml), and it needs no settings.
#
# Without --check it signs in to Docker Hub and replaces each overview. The
# Release workflow runs it that way for full releases only
# (.github/workflows/release.yml), which sets DOCKERHUB_USERNAME (the
# repositories' namespace, and who signs in) and DOCKERHUB_OVERVIEWS_TOKEN: a
# Docker Hub personal access token with Read, Write, Delete, which changing
# an overview needs. It stops at the first request Docker Hub refuses, and
# never prints the token: the sign-in is sent from this script's
# environment, and the short-lived token Docker Hub gives back is only kept
# in a file that's removed when the script ends.
#
# It uses curl and jq, which GitHub's runners have. DOCKERHUB_API is only for
# trying it out against a stand-in for Docker Hub.
set -euo pipefail

fail() {
    echo "::error::$1"
    exit 1
}

names=(site prices orders tales)
# Docker Hub takes an overview of up to 25,000 bytes.
most=25000

for name in "${names[@]}"; do
    file="docs/dockerhub/$name.md"
    [[ -f $file ]] || fail "$file is missing: each of the four images has its Docker Hub overview there."
    [[ -s $file ]] || fail "$file is empty."
    size="$(wc -c < "$file")"
    ((size < most)) ||
        fail "$file is $size bytes, and Docker Hub takes an overview under $most bytes."
done

if [[ ${1:-} == --check ]]; then
    echo "The four Docker Hub overviews are in place."
    exit 0
fi
[[ $# -eq 0 ]] || fail "release_overviews.sh takes --check or nothing, not \"$1\"."

[[ -n ${DOCKERHUB_USERNAME:-} ]] || fail "Set the DOCKERHUB_USERNAME variable first (see Releases in the wiki)."
# (Written so that the token itself is never part of a command.)
[[ -n ${DOCKERHUB_OVERVIEWS_TOKEN:+set} ]] ||
    fail "Set the DOCKERHUB_OVERVIEWS_TOKEN secret first: a Docker Hub personal access token with Read, Write, Delete (see Releases in the wiki)."
export DOCKERHUB_USERNAME DOCKERHUB_OVERVIEWS_TOKEN

hub="${DOCKERHUB_API:-https://hub.docker.com}"
kept="$(mktemp -d)"
trap 'rm -rf "$kept"' EXIT
chmod 700 "$kept"

# What Docker Hub said was wrong, from an answer it refused with.
reason() {
    jq -r '.message // .detail // .errinfo // empty' "$1" 2> /dev/null || true
}

# Signs in. jq reads the name and the token from the environment, and curl
# reads the request from jq, so neither is ever on a command line.
status="$(jq -n '{identifier: env.DOCKERHUB_USERNAME, secret: env.DOCKERHUB_OVERVIEWS_TOKEN}' |
    curl --silent --show-error --max-time 30 \
        --output "$kept/signed-in.json" --write-out '%{http_code}' \
        --header 'Content-Type: application/json' --data-binary @- \
        "$hub/v2/auth/token")" ||
    fail "Couldn't reach Docker Hub to sign in."
[[ $status == 200 ]] ||
    fail "Docker Hub refused the sign-in ($status). Check the DOCKERHUB_USERNAME variable and the DOCKERHUB_OVERVIEWS_TOKEN secret."
# The header that carries the short-lived token goes in a file, for curl to
# read, and nowhere else.
jq -r '"Authorization: Bearer \(.access_token // "")"' "$kept/signed-in.json" > "$kept/header"
rm "$kept/signed-in.json"
[[ $(wc -c < "$kept/header") -gt 30 ]] || fail "Docker Hub's sign-in answer had no token in it."

for name in "${names[@]}"; do
    file="docs/dockerhub/$name.md"
    repository="$DOCKERHUB_USERNAME/aether-allure-$name"
    # Only the overview is sent, so nothing else about the repository changes.
    status="$(jq -n --rawfile overview "$file" '{full_description: $overview}' |
        curl --silent --show-error --max-time 30 \
            --output "$kept/answer.json" --write-out '%{http_code}' \
            --request PATCH --header 'Content-Type: application/json' \
            --header @"$kept/header" --data-binary @- \
            "$hub/v2/repositories/$repository/")" ||
        fail "Couldn't reach Docker Hub to update $repository."
    if [[ $status != 200 ]]; then
        why="$(reason "$kept/answer.json")"
        fail "Docker Hub refused the overview for $repository ($status${why:+: $why}). The token needs Read, Write, Delete."
    fi
    echo "Updated the overview of $repository from $file."
done

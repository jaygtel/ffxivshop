# Aether & Allure: one Dockerfile for development and for the server.
#
#   wasm-bindgen-version   the wasm-bindgen version in Cargo.lock, on its own
#   tools        Rust (from rust-toolchain.toml), Trunk, wasm-bindgen, wasm-opt
#                and dart-sass
#   dev          the dev container Zed opens: tools + git, leptosfmt and a user account
#   build        compiles the site with `trunk build --release --locked`
#   site         what runs on the server: nginx serving the built site (behind Traefik)
#   shop-tools   compiles shop-tools
#   prices       what also runs on the server: shop-tools building the shop
#                folder's item files and updating their market prices
#   shop-orders  compiles the orders service
#   orders       what also runs on the server: the orders service, answering
#                the page with the shop and emailing the orders sent with
#                the order panel's Send by email
#   shop-tales   compiles the tales service
#   tales        what also runs on the server: the tales service, reading
#                Tales From Eorzea from Ghost for the site's Tales pages
#
# For each release, GitHub builds `site`, `prices`, `orders` and `tales` and
# pushes them to Docker Hub, and the server runs them from there (see
# .github/workflows/release.yml and compose.yaml). Zed builds `dev` (see
# .devcontainer/devcontainer.json).
# Requires BuildKit, which Docker uses by default.
#
# Nothing secret is needed to build, and .dockerignore keeps .env and the
# shop folder (shop-data/) out of the build, so no image ever contains your
# settings or anything about the shop. The orders service's Postmark token
# reaches only its running container (see compose.yaml), as does the tales
# service's Ghost key, and the shop details in .env (the SHOP_ settings)
# only the orders service's, when it starts. The shop folder is mounted into
# the prices, orders and tales containers from the server (compose.yaml).
#
# The base images are written out in full and pinned by digest, so a release
# always builds from exactly the same ones. Dependabot keeps them up to date
# (see .github/dependabot.yml), in the same pull request as the Rust version
# in rust-toolchain.toml, which the Rust image should match so Rust isn't
# downloaded twice. Debian and Alpine security fixes arrive the same way, as
# new digests. The Debian release (trixie) is the same under Rust and under
# the prices, orders and tales images, so shop-tools runs where it was built.
# It must be trixie or newer: Trunk's prebuilt binary needs glibc 2.39 or
# newer.

# =============================================================================
# Reads the wasm-bindgen version from Cargo.lock in a stage of its own, so
# `tools` only builds wasm-bindgen again when that version changes, not
# whenever Cargo.lock does.
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0 AS wasm-bindgen-version

COPY Cargo.lock /tmp/Cargo.lock
RUN awk '/^name = "wasm-bindgen"$/ { getline; gsub(/^version = "|"$/, ""); print; exit }' \
        /tmp/Cargo.lock > /wasm-bindgen-version \
    && grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+' /wasm-bindgen-version

# =============================================================================
FROM rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578 AS tools

# Pinned tool versions and the SHA-256 of each download: the upstream release
# checksums, or for dart-sass, which publishes none, worked out from the
# downloads. The weekly versions check opens an issue when there are newer
# ones, with their checksums (see .github/workflows/versions.yml). Trunk.toml
# names the same dart-sass version, and the build stage stops if the two
# differ.
ARG TRUNK_VERSION=0.22.2
ARG TRUNK_SHA256_AMD64=26fca8a9952e46cd7d8b8b9a2e2c1786c090fc14b8e10b6678ab4d0f9f1a385f
ARG TRUNK_SHA256_ARM64=be7b50f2d24e9cfbaea5551be2abf3fbabac10412113213a8efe94448e514414
ARG BINARYEN_VERSION=134.a
ARG BINARYEN_SHA256_AMD64=1d36402f83ccef82f7d53ed5cc4a1f55b73b4e9e141e469397cdcdc33d46f6dd
ARG BINARYEN_SHA256_ARM64=9dee1c7735f4aaff2a18bd62b6087147f49dff66e709de436ffa7560a208c4df
ARG DART_SASS_VERSION=1.108.2
ARG DART_SASS_SHA256_AMD64=32d2eb5b83cbc180fce9657ff3c57401a9006c59eccfe0bfdde0aa755a66d42f
ARG DART_SASS_SHA256_ARM64=1c7a587c81467e8f7551d71e5d62845b53270033c5cc3d36aa8fa07330a5d2a9

SHELL ["/bin/bash", "-o", "pipefail", "-c"]

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

# A bare `rustup toolchain install` installs the toolchain rust-toolchain.toml
# names, with its components and targets. The checks fail the build if the
# tools this project relies on are missing.
COPY rust-toolchain.toml /tmp/toolchain/rust-toolchain.toml
RUN set -eux; \
    cd /tmp/toolchain; \
    rustup toolchain install; \
    rustup default "$(rustup show active-toolchain | cut -d' ' -f1)"; \
    rustup target list --installed | grep -qx wasm32-unknown-unknown; \
    rustc --version; \
    cargo clippy --version; \
    rustfmt --version; \
    rust-analyzer --version; \
    cd /; \
    rm -rf /tmp/toolchain; \
    chmod -R a+w "${RUSTUP_HOME}" "${CARGO_HOME}"

# Trunk, wasm-opt and dart-sass: prebuilt and checksum-verified, so builds
# never download tools. dart-sass keeps its own folder, linked as `sass`.
RUN set -eux; \
    arch="$(dpkg --print-architecture)"; \
    case "$arch" in \
        amd64) \
            cpu=x86_64; \
            sass_cpu=x64; \
            trunk_sha="${TRUNK_SHA256_AMD64}"; \
            binaryen_sha="${BINARYEN_SHA256_AMD64}"; \
            sass_sha="${DART_SASS_SHA256_AMD64}"; \
            ;; \
        arm64) \
            cpu=aarch64; \
            sass_cpu=arm64; \
            trunk_sha="${TRUNK_SHA256_ARM64}"; \
            binaryen_sha="${BINARYEN_SHA256_ARM64}"; \
            sass_sha="${DART_SASS_SHA256_ARM64}"; \
            ;; \
        *) \
            echo "Unsupported CPU architecture: $arch (use amd64 or arm64)" >&2; \
            exit 1; \
            ;; \
    esac; \
    download() { \
        curl --fail --location --silent --show-error --retry 3 --output "$2" "$1"; \
        echo "$3  $2" | sha256sum --check --strict -; \
    }; \
    work="$(mktemp -d)"; \
    cd "$work"; \
    \
    download "https://github.com/trunk-rs/trunk/releases/download/v${TRUNK_VERSION}/trunk-${cpu}-unknown-linux-gnu.tar.gz" \
        trunk.tar.gz "$trunk_sha"; \
    tar -xzf trunk.tar.gz -C /usr/local/bin trunk; \
    \
    download "https://github.com/WebAssembly/binaryen/releases/download/version_${BINARYEN_VERSION}/binaryen-version_${BINARYEN_VERSION}-${cpu}-linux.tar.gz" \
        binaryen.tar.gz "$binaryen_sha"; \
    tar -xzf binaryen.tar.gz --strip-components=2 -C /usr/local/bin \
        "binaryen-version_${BINARYEN_VERSION}/bin/wasm-opt"; \
    \
    download "https://github.com/sass/dart-sass/releases/download/${DART_SASS_VERSION}/dart-sass-${DART_SASS_VERSION}-linux-${sass_cpu}.tar.gz" \
        dart-sass.tar.gz "$sass_sha"; \
    tar -xzf dart-sass.tar.gz -C /usr/local/lib; \
    ln -s /usr/local/lib/dart-sass/sass /usr/local/bin/sass; \
    \
    cd /; \
    rm -rf "$work"; \
    trunk --version; \
    wasm-opt --version; \
    sass --version

# wasm-bindgen: whichever version Cargo.lock has, built from crates.io, where
# cargo checks every download, with the exact dependencies in its own lock
# file (--locked). Following Cargo.lock means updating the crate never needs
# this file changing, and Trunk never has to fetch a matching tool while it
# builds. Building it takes a few minutes, but only when its version changes.
COPY --from=wasm-bindgen-version /wasm-bindgen-version /tmp/wasm-bindgen-version
RUN set -eux; \
    version="$(cat /tmp/wasm-bindgen-version)"; \
    CARGO_TARGET_DIR=/tmp/wasm-bindgen-build \
        cargo install --locked --root /usr/local "wasm-bindgen-cli@${version}"; \
    rm -rf /tmp/wasm-bindgen-build /tmp/wasm-bindgen-version \
        "${CARGO_HOME}/registry" "${CARGO_HOME}/git"; \
    mkdir -p "${CARGO_HOME}/registry"; \
    chmod -R a+w "${CARGO_HOME}"; \
    wasm-bindgen --version

# =============================================================================
# The dev container. Every tool for working on the site lives here, so your
# computer only needs Docker (or Podman) and Zed.
FROM tools AS dev

ARG LEPTOSFMT_VERSION=0.1.34

# The account you work as. On Linux and macOS, Zed changes its UID/GID to
# match yours when it builds the container, so files keep your ownership.
ARG USERNAME=dev
ARG USER_UID=1000
ARG USER_GID=${USER_UID}

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        bash-completion \
        build-essential \
        git \
        less \
        nano \
        openssh-client \
        pkg-config \
        procps \
        sudo \
    && rm -rf /var/lib/apt/lists/*

# leptosfmt formats Leptos view! macros. It's built from source (there are no
# prebuilt Linux binaries); the crate cache is removed afterwards so the
# registry volume starts out empty.
RUN set -eux; \
    CARGO_TARGET_DIR=/tmp/leptosfmt-build cargo install --locked "leptosfmt@${LEPTOSFMT_VERSION}"; \
    rm -rf /tmp/leptosfmt-build "${CARGO_HOME}/registry" "${CARGO_HOME}/git"; \
    mkdir -p "${CARGO_HOME}/registry"; \
    leptosfmt --version; \
    # Like the base image: let any user run cargo, add crates and install tools.
    chmod -R a+w "${CARGO_HOME}" "${RUSTUP_HOME}"

# The two folders below are mounted as Docker volumes by devcontainer.json:
# build output (fast on macOS and Windows, kept between container rebuilds)
# and your git settings (so your name and email are remembered). Creating them
# here gives the volumes the right owner.
RUN set -eux; \
    groupadd --gid "${USER_GID}" "${USERNAME}"; \
    useradd --uid "${USER_UID}" --gid "${USER_GID}" --create-home --shell /bin/bash "${USERNAME}"; \
    echo "${USERNAME} ALL=(root) NOPASSWD:ALL" > "/etc/sudoers.d/${USERNAME}"; \
    chmod 0440 "/etc/sudoers.d/${USERNAME}"; \
    mkdir -p "/home/${USERNAME}/.cache/cargo-target" "/home/${USERNAME}/.config/git"; \
    touch "/home/${USERNAME}/.config/git/config"; \
    chown -R "${USERNAME}:${USERNAME}" "/home/${USERNAME}"; \
    # Debian's /etc/profile resets PATH for login shells, which would hide
    # cargo's tools. Keep the PATH set by this image instead.
    sed -i -E 's/((^|\s)PATH=)([^\$]*)$/\1${PATH:-\3}/g' /etc/profile

ENV LANG=C.UTF-8 \
    EDITOR=nano \
    # Build output goes to a volume rather than ./target in the project folder.
    CARGO_TARGET_DIR=/home/${USERNAME}/.cache/cargo-target \
    # Listen on all interfaces so the published port reaches `trunk serve`.
    TRUNK_SERVE_ADDRESS=0.0.0.0

USER ${USERNAME}
WORKDIR /home/${USERNAME}

# =============================================================================
# Compiles the site, with exactly the crates in Cargo.lock (--locked, as the
# other images do), so a Cargo.lock that has fallen behind Cargo.toml stops
# the build rather than changing quietly. Trunk compiles the Sass with the
# dart-sass installed above only when it's the version Trunk.toml names, and
# would download another otherwise, so the build stops first if they differ.
# The cache mounts keep downloaded crates and compiled dependencies between
# builds, so a rebuild after a small change takes seconds rather than
# minutes.
FROM tools AS build

WORKDIR /app
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    set -eu; \
    named="$(sed -n 's/^sass = "\(.*\)"$/\1/p' Trunk.toml)"; \
    installed="$(sass --version)"; \
    if [ "$named" != "$installed" ]; then \
        echo "Trunk.toml names dart-sass ${named:-(none)}, but the image has ${installed}: change DART_SASS_VERSION and Trunk.toml together" >&2; \
        exit 1; \
    fi; \
    trunk build --release --locked

# =============================================================================
# What runs on the server: nginx serving the finished site over HTTP on port
# 8080, as an unprivileged user. Traefik sits in front and handles HTTPS with
# your Cloudflare Origin certificate (see deploy/traefik/aether-allure.yml).
FROM nginx/nginx-unprivileged:1.30.8-alpine-slim@sha256:bb9e3d088ffe714630d4b7bc8f76dd27dd905b24c4436819069555db5fd81e00 AS site

COPY deploy/nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=build /app/dist /usr/share/nginx/html

# =============================================================================
# Compiles shop-tools for the prices image, with the same caches as `build`.
FROM tools AS shop-tools

WORKDIR /app
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked -p shop-tools \
    && cp target/release/shop-tools /usr/local/bin/shop-tools

# =============================================================================
# What also runs on the server: shop-tools keeping the shop folder's item
# files. When it starts or is updated, then every week, it brings each file
# up to date with the game's data and works out its market prices, and in
# between it builds and prices the file of any new item in stock.toml (the
# command is in compose.yaml). The shop folder is mounted at /shop-data from
# the server, and this is the only image that writes to it. It runs as an
# unprivileged user and only reaches out to Universalis and GitHub.
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0 AS prices

# CA certificates, so shop-tools can check the sites it talks to.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

# The shop folder on the server has to let this user write in it (see
# compose.yaml).
RUN set -eux; \
    groupadd --system --gid 10001 prices; \
    useradd --system --uid 10001 --gid prices --no-create-home --shell /usr/sbin/nologin prices

COPY --from=shop-tools /usr/local/bin/shop-tools /usr/local/bin/shop-tools

# shop-tools keeps the game's data it downloads in the Cargo target
# directory; here that's /tmp (a tmpfs in compose.yaml).
ENV CARGO_TARGET_DIR=/tmp
USER prices
ENTRYPOINT ["shop-tools"]

# =============================================================================
# Compiles the orders service, with the same caches as `build`.
FROM tools AS shop-orders

WORKDIR /app
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked -p shop-orders \
    && cp target/release/shop-orders /usr/local/bin/shop-orders

# =============================================================================
# What also runs on the server: the orders service, the shop's backend. It
# reads the shop folder, mounted at /shop-data from the server (read-only),
# and answers the page with the shop. It takes the orders sent with the
# order panel's Send by email, which the site's nginx passes on to it (see
# deploy/nginx.conf), and emails each one through Postmark to you, with
# replies going to the buyer. It takes the messages sent with the contact
# page's form the same way, and emails them to you, with replies going to
# whoever sent them. Its settings come from .env through compose.yaml. It runs
# as an unprivileged user and only reaches out to Postmark. It needs no CA
# certificates from Debian: it carries its own.
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0 AS orders

RUN set -eux; \
    groupadd --system --gid 10002 orders; \
    useradd --system --uid 10002 --gid orders --no-create-home --shell /usr/sbin/nologin orders

COPY --from=shop-orders /usr/local/bin/shop-orders /usr/local/bin/shop-orders

USER orders
ENTRYPOINT ["shop-orders"]
CMD ["--listen", "0.0.0.0:8080", "/shop-data"]

# =============================================================================
# Compiles the tales service, with the same caches as `build`.
FROM tools AS shop-tales

WORKDIR /app
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked -p shop-tales \
    && cp target/release/shop-tales /usr/local/bin/shop-tales

# =============================================================================
# What also runs on the server: the tales service. It reads Tales From
# Eorzea from Ghost (see deploy/ghost/compose.yaml) and gives the site its
# Tales pages, which the site's nginx passes on to it (see deploy/nginx.conf):
# the cards and tales the pages show, their pictures, and each page itself,
# with its own link-preview tags. It makes the pages from the site's
# index.html, which comes from the `build` stage, the same build as the site
# image's, so their script and stylesheet names always match. The shop's
# name and the site's address come from shop.toml in the shop folder,
# mounted at /shop-data from the server (read-only). Its settings come from
# .env through compose.yaml. It runs as an unprivileged user and only
# reaches out to Ghost, inside Docker. It needs no CA certificates from
# Debian: it carries its own.
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0 AS tales

RUN set -eux; \
    groupadd --system --gid 10003 tales; \
    useradd --system --uid 10003 --gid tales --no-create-home --shell /usr/sbin/nologin tales

COPY --from=shop-tales /usr/local/bin/shop-tales /usr/local/bin/shop-tales
COPY --from=build /app/dist/index.html /app/index.html

USER tales
ENTRYPOINT ["shop-tales"]
CMD ["--listen", "0.0.0.0:8080", "--page", "/app/index.html", "/shop-data"]

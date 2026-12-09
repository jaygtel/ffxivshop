#!/usr/bin/env bash
# Keeps the build folder ($CARGO_TARGET_DIR) from filling Docker's disk.
#
# Docker on my Mac has a 20 GB disk that can't grow, and the build folder is
# the thing that fills it: cargo never removes old output by itself, and it
# holds the host build, the wasm32 build and rust-analyzer's copy side by
# side. When the disk ran out, trunk serve failed half way through with "No
# space left on device".
#
# The Zed tasks that build anything run this first. It clears the whole build
# folder when either:
#   - Rust has changed since the last build (rustup installs the version in
#     rust-toolchain.toml by itself), because the old version's output is
#     never used again; or
#   - less than TIDY_MIN_FREE_GB (5 by default) is free on the disk.
# Everything in the build folder can be rebuilt, so the only cost is that the
# next build starts from scratch and takes a few minutes longer.
#
# A clear while another task is part way through a build (say, the tales
# service starting while trunk serve rebuilds) makes that build fail; run
# the task again. It only happens when one of the two reasons above applies.
set -euo pipefail

target="${CARGO_TARGET_DIR:?CARGO_TARGET_DIR must be set, as it is in the dev container}"
min_free_gb="${TIDY_MIN_FREE_GB:-5}"
stamp="$target/.rustc-version"

mkdir -p "$target"

clear_target() {
  echo "$1"
  echo "Clearing the build folder ($target); this build starts from scratch."
  # find rather than rm -rf "$target"/*, so files starting with a dot go too,
  # while the folder itself (a Docker volume's mount point) stays.
  find "$target" -mindepth 1 -delete
}

# rustc -vV includes the commit hash, so a reinstalled or patched toolchain
# counts as a change too. Run from the project folder, rustc is the version
# rust-toolchain.toml asks for.
current="$(rustc -vV)"
if [ -f "$stamp" ] && [ "$(cat "$stamp")" != "$current" ]; then
  clear_target "Rust has changed since the last build."
fi

# df -P keeps each filesystem on one line; column 4 is the space free, in KB.
# The build folder is a Docker volume, so this is the free space on Docker's
# own disk, which is the one that runs out.
free_kb="$(df -Pk "$target" | awk 'NR == 2 { print $4 }')"
if [ "$free_kb" -lt $((min_free_gb * 1024 * 1024)) ]; then
  clear_target "Less than ${min_free_gb} GB is free on Docker's disk."
fi

printf '%s\n' "$current" > "$stamp"

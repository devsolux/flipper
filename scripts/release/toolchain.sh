#!/usr/bin/env bash
# Install the pinned Rust toolchain for one target on a GitHub runner. Rust's release manifest lists
# the SHA-256 of every component, and rustup checks each download against it. Pinning the manifest's
# own SHA-256 therefore pins all of them.
set -euo pipefail
(( $# == 1 )) || { echo "Usage: $0 TARGET_TRIPLE" >&2; exit 2; }
: "${RUST_TOOLCHAIN:?}" "${RUST_MANIFEST_SHA256:?}"
url="https://static.rust-lang.org/dist/channel-rust-$RUST_TOOLCHAIN.toml"
actual="$(curl --fail --silent --show-error --location --retry 3 "$url" | shasum -a 256 | cut -d ' ' -f 1)"
if [[ "$actual" != "$RUST_MANIFEST_SHA256" ]]; then
  echo "::error::The manifest of Rust $RUST_TOOLCHAIN has SHA-256 $actual, expected $RUST_MANIFEST_SHA256" >&2
  exit 1
fi
rustup toolchain install "$RUST_TOOLCHAIN" --profile minimal --target "$1"

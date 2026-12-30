#!/usr/bin/env bash
set -euo pipefail

target=x86_64-unknown-linux-musl
rustup target add "$target"
cargo build --locked --release --target "$target" --bin hybridscale
elf=$(readelf -l -d "target/$target/release/hybridscale")
if grep -E 'INTERP|NEEDED' <<<"$elf"; then
    echo "Expected a static Linux amd64 binary" >&2
    exit 1
fi
version=$(cargo metadata --locked --no-deps --format-version 1 |
    jq -er '.packages[] | select(.name == "hybridscale") | .version')
name="hybridscale-v${version}-linux-amd64"
test "$version" = "$(cat console/VERSION)"
tar -czf "$name.tar.gz" packaging docs README.md ROADMAP.md examples console \
    -C "target/$target/release" hybridscale
sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
echo "name=$name" >> "$GITHUB_OUTPUT"
echo "version=v$version" >> "$GITHUB_OUTPUT"

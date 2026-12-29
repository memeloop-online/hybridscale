#!/usr/bin/env bash
# cluster.sh supplies two live, independent node inventories and read-only CLIs.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
source "$here/delivery.sh"
lab=$1
archives=$2
candidate=$3
[[ $archives == /* && $candidate =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]
for version in v0.6.0 "$candidate"; do
    file=hybridscale-$version-linux-amd64.tar.gz
    (cd "$archives" && sha256sum "$file" | cmp - "$file.sha256")
done
tar -xzf "$archives/hybridscale-$candidate-linux-amd64.tar.gz" -C "$lab" hybridscale packaging
for site in a b; do
    dir=$lab/$site
    delivery_publish "site-$site" "$dir/nodes.json" "$dir/policy.json" \
        "$dir/publication" "$lab/hybridscale"
done

exercise() {
    local dir=$lab/$1 peer=$lab/$2
    PATH="$dir/bin:$PATH" delivery_host "$dir/root" "$(<"$dir/node.txt")" \
        "$archives" "$dir/publication" "$peer/publication" "$lab/packaging/install.sh" "$candidate"
}
exercise a b
exercise b a

#!/usr/bin/env bash
# Source from the isolation harness. Run publishers outside the host roots.
# delivery_publish CLUSTER INVENTORY POLICY OUTDIR BINARY
delivery_publish() (
    set -euo pipefail
    umask 077
    local cluster=$1 inventory=$2 policy=$3 out=$4 binary=$5 key
    mkdir -p "$out"
    key=$(mktemp)
    trap 'rm -f "$key"' EXIT
    openssl genpkey -algorithm ED25519 -out "$key"
    openssl pkey -in "$key" -pubout -out "$out/public.pem"
    "$binary" publish --inventory "$inventory" --policy "$policy" \
        --cluster "$cluster" --signing-key "$key" --ttl-seconds 3600 >"$out/signed.json"
    printf '%s\n' "$cluster" >"$out/cluster"
)

# delivery_host ROOT NODE ARCHIVES OWN_DIR OTHER_DIR INSTALLER VERSION
# Each call needs a fresh absolute DESTDIR and the host's real tailscale CLI on PATH.
delivery_host() (
    set -euo pipefail
    umask 077
    local root=$1 node=$2 archives=$3 own=$4 other=$5
    [[ $root == /* && $(realpath -m "$root") != / ]]
    export DESTDIR="$root"
    local base=$root/opt/hybridscale-host conf=$root/etc/hybridscale
    local binary=$base/current/hybridscale store=$conf/verified.json
    local cluster foreign scratch
    cluster=$(<"$own/cluster")
    foreign=$(<"$other/cluster")
    [[ -n $cluster && -n $foreign && $cluster != "$foreign" ]]
    scratch=$(mktemp -d)
    trap 'rm -rf "$scratch"' EXIT
    local installer=$6 candidate=$7

    selected() {
        [[ $(readlink "$base/current") == "releases/$1" ]]
        "$binary" --version | grep -Fx "hybridscale ${1#v}"
        if [[ $# == 2 ]]; then
            [[ $(readlink "$base/previous") == "releases/$2" ]]
        fi
    }

    refresh() {
        "$binary" sync --node "$node" --store "$store" \
            --bundle "$1" --cluster "$2" --public-key "$conf/public.pem"
    }

    reject() {
        local reason=$1
        shift
        if refresh "$@" >"$scratch/result" 2>"$scratch/error"; then
            echo "Unexpected sync success: $reason" >&2
            exit 1
        fi
        if ! grep -Fq "$reason" "$scratch/error"; then
            echo "Sync failed for an unexpected reason; expected: $reason" >&2
            exit 1
        fi
        cmp "$scratch/accepted" "$store"
    }

    offline_audit() {
        "$base/run" >"$scratch/report"
        jq -e --arg node "$node" --slurpfile saved "$scratch/accepted" '
            .node == $node and .peers == (($saved[0].topology.nodes | length) - 1)
            and .findings == []
        ' "$scratch/report" >/dev/null
        cmp "$scratch/accepted" "$store"
    }

    echo "Delivery: $cluster/$node"
    INIT=systemd sh "$installer" install v0.6.0 "$archives"
    selected v0.6.0
    printf '%s\n' "$node" >"$conf/host-node"
    echo audit >"$conf/host-mode"
    cp "$own/public.pem" "$conf/public.pem"
    refresh "$own/signed.json" "$cluster" | jq -e '.changed == true' >/dev/null
    jq -e --arg cluster "$cluster" --slurpfile bundle "$own/signed.json" '
        .cluster == $cluster and . == ($bundle[0].payload | @base64d | fromjson)
    ' "$store" >/dev/null
    cp "$store" "$scratch/accepted"

    sh "$installer" upgrade "$candidate" "$archives"
    selected "$candidate" v0.6.0
    cmp "$scratch/accepted" "$store"
    cmp "$own/public.pem" "$conf/public.pem"
    refresh "$own/signed.json" "$cluster" | jq -e '.changed == false' >/dev/null
    # Isolate the cluster check from signature and local membership failures.
    reject 'wrong publication cluster' "$own/signed.json" "$foreign"
    reject 'invalid publication signature' "$other/signed.json" "$cluster"
    reject "cannot read $scratch/missing.json" "$scratch/missing.json" "$cluster"
    offline_audit

    sh "$installer" revert
    selected v0.6.0 "$candidate"
    offline_audit
    sh "$installer" revert
    selected "$candidate" v0.6.0
    refresh "$own/signed.json" "$cluster" | jq -e '.changed == false' >/dev/null
    cmp "$scratch/accepted" "$store"
    echo "$cluster/$node: cross-cluster rejection, offline audit and fallback verified"
)

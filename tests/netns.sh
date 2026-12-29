#!/usr/bin/env bash
# Disposable hosted runner only, under sudo unshare --net.
set -euo pipefail
current_ns=$(readlink /proc/self/ns/net)
runner_ns=$(readlink /proc/1/ns/net)
[[ -n $current_ns && -n $runner_ns && $current_ns != "$runner_ns" ]] || exit 1
boots=("$PWD/target/debug/hybridscale" boots --topology file.json --node node)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
backend=${1:-nft}
mkdir bin
for suffix in '' -save -restore; do
    ln -s "$(command -v "iptables-$backend$suffix")" "bin/iptables$suffix"
done
export PATH="$tmp:$tmp/bin:$PATH"
iptables --version

cat >file.json <<'JSON'
{"schema":1,"nodes":[
  {"name":"node","tailnet_ip":"100.64.0.1","pod_cidr":"10.32.1.0/24"},
  {"name":"far","tailnet_ip":"100.64.0.10","pod_cidr":"10.32.10.0/24"},
  {"name":"near","tailnet_ip":"100.64.0.2","pod_cidr":"10.32.2.0/24"}
]}
JSON
cat >tailscale <<'SH'
#!/bin/sh
[ "$*" = "status --json" ] && [ ! -f outage ] || exit 1
cat <<'JSON'
{"BackendState":"Running","Self":{"Online":true,"TailscaleIPs":["100.64.0.1"]},
 "Peer":{
   "near":{"Online":true,"Active":true,"CurAddr":"192.0.2.1:12345","Relay":"test","TailscaleIPs":["100.64.0.2"],"PrimaryRoutes":["10.32.2.0/24"]},
   "far":{"Online":true,"Active":true,"Relay":"test","TailscaleIPs":["100.64.0.10"],"PrimaryRoutes":["10.32.10.0/24"]}
 }}
JSON
SH
chmod +x tailscale

sysctl -qw net.ipv4.ip_forward=1
for dev in cni0 tailscale0 wan0; do
    ip link add "$dev" type dummy
    ip link set "$dev" up
done
ip addr add 10.32.1.1/24 dev cni0
ip addr add 100.64.0.1/32 dev tailscale0
ip addr add 192.0.2.1/24 dev wan0
ip route add default dev wan0
ip route add 10.32.2.0/24 dev tailscale0
ip route add 10.32.10.0/24 dev tailscale0

nat() { iptables -t nat "$@"; }
snapshot() {
    ip -4 route show table all
    ip -4 rule show
    iptables-save -t nat | sed '/^#/d'
}

# Let the real backend serialize the exact expected table, including comments.
nat -N ts-postrouting
nat -N FLANNEL-POSTRTG
guard=(-m mark ! --mark 0x4000/0x4000 -m comment --comment k3s-pod-peer -j RETURN)
for peer in 10.32.2.0/24 10.32.10.0/24; do
    nat -A POSTROUTING -s 10.32.1.0/24 -d "$peer" -o tailscale0 "${guard[@]}"
    nat -A POSTROUTING -s "$peer" -d 10.32.1.0/24 -o cni0 "${guard[@]}"
done
nat -A POSTROUTING -j ts-postrouting
nat -A POSTROUTING -j FLANNEL-POSTRTG
nat -A POSTROUTING -m mark --mark 0x4000/0x4000 -j MASQUERADE
nat -A POSTROUTING -o wan0 -m comment --comment "keep k3s-pod-peer egress" -j MASQUERADE
snapshot >expected

# Missing, late and duplicate exceptions. Failures must leave even this state intact.
nat -D POSTROUTING 1
nat -D POSTROUTING -j ts-postrouting
nat -I POSTROUTING -j ts-postrouting
nat -A POSTROUTING -s 10.32.2.0/24 -d 10.32.1.0/24 -o cni0 "${guard[@]}"
snapshot >before

# Pass through dry runs. Corrupt one real transaction just before COMMIT.
export RESTORE
RESTORE=$(command -v iptables-restore)
cat >iptables-restore <<'SH'
#!/bin/sh
for opt do
    case "$opt" in -t|--test) exec "$RESTORE" "$@" ;; esac
done
echo apply >>writes
if [ -f inject ]; then
    sed '/^COMMIT/i -A POSTROUTING -j NO_SUCH_CHAIN' | "$RESTORE" "$@"
else
    exec "$RESTORE" "$@"
fi
SH
chmod +x iptables-restore

rc=0
"${boots[@]}" --plan >plan.json || rc=$?
[[ $rc == 2 ]]
jq -e 'keys == ["report", "transaction"] and
       any(.report.findings[]; .check == "nat" and .level == "drift") and
       (.transaction | startswith("*nat\n") and contains("POSTROUTING") and
        test("\nCOMMIT\n?$"))' plan.json
snapshot | diff -u before -
[[ ! -e writes ]]

reject_apply() {
    if "${boots[@]}" --apply; then
        echo "Expected apply to fail" >&2
        exit 1
    fi
    snapshot | diff -u before -
}
touch outage
reject_apply
rm outage
ip route replace 10.32.2.0/24 dev wan0
snapshot >before
reject_apply
[[ ! -e writes ]]
ip route replace 10.32.2.0/24 dev tailscale0
snapshot >before

touch inject
reject_apply
[[ -s writes ]]
rm inject writes

for pass in first repeat; do
    echo "Apply: $pass"
    "${boots[@]}" --apply
    snapshot | diff -u expected -
    [[ $(wc -l <writes) == 1 ]]
done

rm writes
"${boots[@]}" --diagnose near | jq -e '.path.selected and .path.peer_transport == "direct" and .path.bridge_mtu > 0'
"${boots[@]}" --diagnose far | jq -e '.path.peer_transport == "relay"'
echo '{"source_node":"node","target_node":"far","packet_size":1500,"path_mtu":1280,"policy_permits":false}' >evidence.json
rc=0
"${boots[@]}" --diagnose far --evidence evidence.json >diagnosis.json || rc=$?
[[ $rc == 2 ]]
jq -e '([.report.findings[].check] | sort) == ["mtu", "policy"]' diagnosis.json
if "${boots[@]}" --diagnose near --apply; then exit 1; fi
"${boots[@]}" --plan >plan.json
jq -e 'keys == ["report", "transaction"] and
       .report.findings == [] and .transaction == null' plan.json
snapshot | diff -u expected -
[[ ! -e writes ]]

# A valid but shortened snapshot does not authorize withdrawing existing peers.
cp expected before
mv file.json full.json
for count in 2 1; do
    jq --argjson count "$count" '.nodes |= .[:$count]' full.json >file.json
    reject_apply
    [[ ! -e writes ]]
done

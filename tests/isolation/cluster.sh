#!/usr/bin/env bash
# Disposable GitHub-hosted Linux amd64 runner only. Never use a caller's kubeconfig.
set -Eeuo pipefail
set +x
trap 'echo "Lab failure in ${FUNCNAME[0]:-main} at line $LINENO" >&2' ERR
umask 077
here=$(cd "$(dirname "$0")" && pwd)
lab=$(mktemp -d)
# docker.io/rancher/k3s:v1.34.3-k3s1, Linux amd64 manifest
image=docker.io/rancher/k3s@sha256:c63773f3549c09ac5f79f57ae3b057118e7de394b3ae84cd9faf68a1be872ae5
containers=()
networks=()
cleanup() {
    for id in "${containers[@]}"; do docker rm -fv "$id" >/dev/null || true; done
    for net in "${networks[@]}"; do docker network rm "$net" >/dev/null || true; done
    rm -rf -- "$lab"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
host_ns=$(readlink /proc/self/ns/net)
[[ -n $host_ns ]]
export KUBECONFIG=/dev/null

fetch() {
    curl -qfsSL --retry 3 --proto '=https' "$1" -o "$lab/$2"
    echo "$3  $lab/$2" | sha256sum --check --status
}
fetch https://github.com/juanfont/headscale/releases/download/v0.29.9/headscale_0.29.9_linux_amd64 headscale \
    b40becb5d94675a05fa7ec11a5ccd0c5c92ecaf03aee80afd3b0c05ef1cfe746
fetch https://pkgs.tailscale.com/stable/tailscale_1.98.4_amd64.tgz tailscale.tgz \
    e6c08a8ee7e63e69aaf1b62ecd12672b3883fbcd2a176bf6cfa42a15fdce0b6b
tar -xzf "$lab/tailscale.tgz" -C "$lab" --strip-components=1 \
    tailscale_1.98.4_amd64/{tailscale,tailscaled}
chmod 755 "$lab"/{headscale,tailscale,tailscaled}
docker pull -q "$image" >/dev/null
docker image inspect --format '{{index .RepoDigests 0}}' "$image"

diagnose_startup() {
    docker inspect -f 'K3s: {{.State.Status}}, exit {{.State.ExitCode}}, OOM {{.State.OOMKilled}}' "$id"
    # Keep join commands, credentials and URLs out of runner output.
    docker logs --tail 120 "$id" 2>&1 |
        grep -Ei 'fatal|panic|level=error|cgroup|failed to start' |
        grep -Eiv 'token|password|key=|authorization|https?://|secret|certificate' |
        sed -E 's/[[:alnum:]_+-]{24,}/[redacted]/g' | tail -10 || true
    kube get nodes -o wide || true
}

wait_for() {
    local end=$((SECONDS + $1))
    shift
    until "$@" >/dev/null 2>&1; do
        if (( SECONDS >= end )) || [[ $(docker inspect -f '{{.State.Running}}' "$id") != true ]]; then
            echo "Timeout: $1" >&2
            diagnose_startup
            return 1
        fi
        sleep 2
    done
}

# These helpers use the container ID scoped to the current lab.
kube() { docker exec "$id" kubectl --kubeconfig=/etc/rancher/k3s/k3s.yaml --request-timeout=10s "$@"; }
hs() { docker exec "$id" /tmp/lab/headscale -c /tmp/lab/config.yaml "$@"; }
ts() { docker exec "$id" /tmp/lab/tailscale --socket=/tmp/lab/tailscaled.sock "$@"; }
node_ready() { kube get node "$node" -o json | jq -e '.spec.podCIDR and any(.status.conditions[]; .type=="Ready" and .status=="True")'; }
hs_ready() { hs users list -o json | jq -e 'length == 0'; }
ts_ready() { ts status --json | jq -e '.BackendState == "Running" and (.Self.TailscaleIPs | length > 0)'; }

start_k3s() {
    local net ns
    echo "Starting $node: independent K3s server and agent"
    net=$(docker network create "hs-${lab##*/}-$label")
    networks+=("$net")
    id=$(docker run -d --privileged --network "$net" --hostname "$node" \
        --log-driver local "$image" server --node-name "$node" \
        --cluster-cidr "10.$octet.0.0/16" --service-cidr "10.$((octet+1)).0.0/16" \
        --snapshotter native --flannel-iface eth0 --cluster-dns "10.$((octet+1)).0.10" \
        --disable=traefik,servicelb,metrics-server,local-storage,coredns)
    containers+=("$id")
    ns=$(docker exec "$id" readlink /proc/self/ns/net)
    [[ -n $ns && $ns != "$host_ns" ]]
    echo "$ns" >"$dir/netns"
    echo "$id" >"$dir/container.id"
    echo "$node" >"$dir/node.txt"
    kube version --client
    wait_for 120 node_ready
    # Force a real pod sandbox, CNI address allocation and bridge route.
    wait_for 30 kube get serviceaccount default
    kube run sandbox --image=docker.io/rancher/mirrored-pause:3.6 --restart=Never
    kube wait --for=condition=Ready pod/sandbox --timeout=150s --request-timeout=160s
    kube get nodes -o json >"$dir/nodes.json"
    kube get namespace kube-system -o jsonpath='{.metadata.uid}' >"$dir/cluster.uid"
    jq -e --arg node "$node" --arg prefix "10.$octet." \
        '(.items | length) == 1 and .items[0].metadata.name == $node and
         (.items[0].spec.podCIDR | startswith($prefix))' "$dir/nodes.json" >/dev/null
}

start_headscale() {
    local tool
    echo "Starting $node: loopback Headscale"
    docker exec "$id" mkdir -m 700 /tmp/lab
    for tool in headscale tailscale tailscaled; do
        docker cp "$lab/$tool" "$id:/tmp/lab/$tool"
    done
    docker exec -i "$id" sh -c 'cat >/tmp/lab/config.yaml' <<EOF
server_url: http://127.0.0.1:8080
listen_addr: 127.0.0.1:8080
metrics_listen_addr: 127.0.0.1:9090
grpc_listen_addr: 127.0.0.1:50443
unix_socket: /tmp/lab/headscale.sock
noise:
  private_key_path: /tmp/lab/noise.key
prefixes:
  v4: 100.$octet.0.0/16
  allocation: sequential
database:
  type: sqlite
  sqlite:
    path: /tmp/lab/headscale.sqlite
derp:
  server:
    enabled: true
    region_id: 999
    region_code: lab
    region_name: lab
    stun_listen_addr: 127.0.0.1:3478
    private_key_path: /tmp/lab/derp.key
    automatically_add_embedded_derp_region: true
  urls: []
  auto_update_enabled: false
dns:
  magic_dns: false
  override_local_dns: false
disable_check_updates: true
logtail:
  enabled: false
EOF
    docker exec -d "$id" /tmp/lab/headscale -c /tmp/lab/config.yaml serve
    wait_for 30 hs_ready
}

start_tailscale() {
    local uid
    echo "Starting $node: disposable Tailscale identity"
    uid=$(hs users create "$node" -o json | jq -er '.id | tonumber')
    docker exec -d "$id" /tmp/lab/tailscaled --state=/tmp/lab/state --socket=/tmp/lab/tailscaled.sock \
        --tun=tailscale0 --no-logs-no-support
    wait_for 30 docker exec "$id" sh -c 'test -S /tmp/lab/tailscaled.sock'
    # Keep the single-use key out of command arguments, environment and logs.
    hs preauthkeys create --user "$uid" --expiration 5m -o json 2>/dev/null |
        jq -er '.key' | docker exec -i "$id" sh -c 'umask 077; cat >/tmp/lab/join'
    ts up --login-server=http://127.0.0.1:8080 --auth-key=file:/tmp/lab/join \
        --hostname="$node" --accept-dns=false --netfilter-mode=off --timeout=45s >/dev/null 2>&1
    docker exec "$id" rm /tmp/lab/join
    wait_for 30 ts_ready
}

observations() {
    local tool ip
    echo "Checking $node: enrolled identity, inventory and CNI bridge"
    ts ip -4 >"$dir/ip.txt"
    ip=$(<"$dir/ip.txt")
    [[ $ip == "100.$octet."* ]]
    hs nodes list -o json | jq -e --arg ip "$ip" --arg node "$node" \
        'length == 1 and .[0].name == $node and (.[0].ip_addresses | index($ip)) != null' >/dev/null
    ts status --json >"$dir/status.json"
    jq -n --arg node "$node" --arg ip "$ip" --arg net "10.$octet.0.0/16" \
        '{nodes:{($node):$ip},pod_network:$net}' >"$dir/policy.json"
    for tool in tailscale ip iptables; do install -m 700 "$here/cluster-read.sh" "$dir/bin/$tool"; done
    "$dir/bin/ip" -j -4 route show table all >"$dir/routes.json"
    "$dir/bin/iptables" -w 5 -t nat -S POSTROUTING >"$dir/postrouting.txt"
    grep -q '^-P POSTROUTING ' "$dir/postrouting.txt"
    jq -e --slurpfile nodes "$dir/nodes.json" \
        'any(.[]; .dev=="cni0" and .dst==$nodes[0].items[0].spec.podCIDR)' "$dir/routes.json" >/dev/null
}

start() {
    local label=$1 octet=$2 dir="$lab/$1" node="lab-$1" id
    mkdir -p "$dir/bin"
    start_k3s
    start_headscale
    start_tailscale
    observations
}

start a 81
start b 83
echo "Checking distinct node namespaces and control planes"
[[ $(<"$lab/a/netns") != "$(<"$lab/b/netns")" ]]
[[ -s $lab/a/cluster.uid && -s $lab/b/cluster.uid ]]
[[ $(<"$lab/a/cluster.uid") != "$(<"$lab/b/cluster.uid")" ]]
[[ $(<"$lab/a/ip.txt") != "$(<"$lab/b/ip.txt")" ]]
for dir in "$lab"/{a,b}; do
    echo "Checking $(<"$dir/node.txt") peer inventory"
    "$dir/bin/tailscale" status --json | jq -e --arg ip "$(<"$dir/ip.txt")" \
        '(.Self.TailscaleIPs | index($ip)) != null and has("Peer") and
         (.Peer == {} or .Peer == null)' >/dev/null
done
echo "Independent clusters ready; starting delivery acceptance"
bash "$here/run.sh" "$lab" "$@"

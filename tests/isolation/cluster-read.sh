#!/usr/bin/env bash
# Installed under each lab's bin/ with one name per allowed observation.
set -euo pipefail
id=$(<"${0%/*}/../container.id")
case "${0##*/} $*" in
    'tailscale status --json')
        exec docker exec "$id" /tmp/lab/tailscale --socket=/tmp/lab/tailscaled.sock status --json ;;
    'ip -j -4 route show table all')
        # The node's BusyBox ip lacks JSON. Use the runner's ip in the node netns.
        pid=$(docker inspect -f '{{.State.Pid}}' "$id")
        [[ $pid -gt 1 ]]
        host_ns=$(readlink /proc/self/ns/net)
        node_ns=$(sudo -n readlink "/proc/$pid/ns/net")
        [[ -n $host_ns && -n $node_ns && $host_ns != "$node_ns" ]]
        [[ $node_ns == "$(<"${0%/*}/../netns")" ]]
        exec sudo -n nsenter -t "$pid" -n -- ip -j -4 route show table all ;;
    'iptables -w 5 -t nat -S POSTROUTING')
        exec docker exec "$id" iptables -w 5 -t nat -S POSTROUTING ;;
    *) exit 64 ;;
esac

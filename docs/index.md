# Hybridscale

An SSH jump Pod at `10.32.1.8` connects to another site. Does the
workspace see `10.32.1.8` or the address of a node? Hybridscale helps
you check the path and keep the original Pod IP visible.

[Why Hybridscale?](why-hybridscale.md) follows an SSH connection through
the network that led to the project.

## Try it offline

Unpack the [Linux amd64 release](https://github.com/memeloop-online/hybridscale/releases/latest).
In the extracted directory, give **Hat** a mock Kubernetes inventory.
This example needs neither a cluster nor root access.

```sh
./hybridscale hat --policy examples/policy.json --inventory /dev/stdin <<'JSON'
{"items":[
  {"metadata":{"name":"east"},"spec":{"podCIDR":"10.32.1.0/24"}},
  {"metadata":{"name":"west"},"spec":{"podCIDR":"10.32.2.0/24"}}
]}
JSON
```

Look for these two entries in the `nodes` array:

| Node | Tailnet IP from your policy | Pod subnet from Kubernetes |
| --- | --- | --- |
| `east` | `100.64.0.11` | `10.32.1.0/24` |
| `west` | `100.64.0.12` | `10.32.2.0/24` |

Try changing `west` to `guest` in the input. Hat reports
`NodeList is missing approved nodes`: the new name cannot replace an
approved host. Your network stays unchanged.

## Audit two real hosts

Start with two Linux hosts on different Pod subnets. A trusted inventory
machine only needs the executable to run Hat. For a one-off audit, you can
also use the extracted binary on both hosts. Boots needs `tailscale`, `ip`,
`iptables` and permission to inspect the NAT table.

The commands below assume `hybridscale` is on your `PATH`. Otherwise use
`./hybridscale` in the extracted directory or
`/opt/hybridscale-host/current/hybridscale` after [host installation](packaging.md).

On the inventory machine, save a `policy.json` with the cluster Pod range
and the **Kubernetes node name → tailnet IPv4 address** of each approved
host. Replace these example values with your own:

```json
{
  "pod_network": "10.32.0.0/16",
  "nodes": {
    "east": "100.64.0.11",
    "west": "100.64.0.12"
  }
}
```

Use a private working directory and a Kubernetes identity that can list
nodes. Hat reads the assigned Pod ranges from the inventory.

```sh
umask 077
kubectl get nodes -o json > nodes.json &&
  hybridscale hat --policy policy.json --inventory nodes.json > topology.new &&
  mv topology.new topology.json
```

After a successful run, copy just `topology.json` to each host over an
authenticated channel. Run this on `east`, then repeat on `west` with the
two names exchanged:

```sh
hybridscale boots --topology topology.json --node east --plan
hybridscale boots --topology topology.json --node east --diagnose west
```

An empty `findings` list and `transaction: null` mean the inspected state
matches the plan. If there are findings, [read the audit](audit.md) before
deciding who should fix them. A missing observation is different from a
missing rule. Neither command changes the host or sends a test packet.

## Check the receiving end

Use two disposable test Pods with Python 3.8+ in an isolated namespace
that allows TCP 18080 between them. Replace the names below. Check the
node assignments, then start a one-connection listener in one terminal:

```sh
kubectl -n lab get pod east-test west-test -o wide
kubectl -n lab exec west-test -- python3 -c '
import socket
with socket.create_server(("0.0.0.0", 18080)) as server:
    server.settimeout(60)
    conn, peer = server.accept()
    conn.close()
    print(peer[0])'
```

Within a minute, connect from a second terminal:

```sh
dst=$(kubectl -n lab get pod west-test -o jsonpath='{.status.podIP}')
kubectl -n lab exec east-test -- python3 -c '
import socket, sys
socket.create_connection((sys.argv[1], 18080), timeout=5).close()' "$dst"
```

If `east-test` has IP `10.32.1.8`, the **first terminal** should print
`10.32.1.8`. Swap the Pod names and repeat. If a node or bridge
address appears instead, [diagnose the path](diagnosis.md) on both hosts.
Test a Service separately: its forwarding and masquerade rules may differ.

## Choose the next task

| Goal | Guide |
| --- | --- |
| Automate trusted topology updates | [Publish and verify snapshots](delivery.md) |
| Schedule host checks or upgrade the binary | [Install Boots](packaging.md) |
| Make Boots the only writer for peer rules | [Transfer ownership](source-preservation.md) |
| Advertise a subnet or inspect its primary router | [Manage Pod routes](route-lifecycle.md) |
| Recover after a failed change | [Support and recovery](support.md) |
| Promote a tested build | [Release process](releasing.md) |

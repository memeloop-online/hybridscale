# Source NAT across sites: a shared SSH gateway

In our development cluster, each developer worked in a remote container
with an SSH server. We ran these workspaces as Kubernetes Pods. A shared
SSH endpoint let developers reach their own workspace without exposing
each container on a separate public address.

The endpoint ran a jump service in its own Pod. During a rollout or a
node drain, Kubernetes can schedule a replacement Pod on another host
with available capacity. The entry address stays the same, but the new
Pod can have a different IP and a different route to the workspace.
In our case, connections worked when both Pods shared a host. After the
jump Pod moved to another site, the route still worked but a source-based
access rule could no longer match the jump Pod.

The cluster spanned multiple networks. Each Linux node ran its own Tailscale
daemon, coordinated by Headscale. K3s assigned a Pod subnet to each node.
Flannel used `host-gw`, with subnet routes carrying traffic between sites
that did not share an Ethernet segment.

## Two TCP connections through one SSH endpoint

1. The developer's laptop connects to the shared SSH endpoint.
2. The jump service opens a separate TCP connection from `10.32.1.8` on
   `east` to the workspace at `10.32.2.9` on `west` and relays data
   between the connections.

The source on the second connection is the jump Pod, not the laptop.
The addresses below are examples.

| Host | Pod subnet | Bridge `cni0` | Tunnel `tailscale0` |
| --- | --- | --- | --- |
| `east` | `10.32.1.0/24` | `10.32.1.1` | `100.64.0.11` |
| `west` | `10.32.2.0/24` | `10.32.2.1` | `100.64.0.12` |

## Source NAT on the tunnel and bridge

Operators advertised each Pod subnet, approved the routes and configured
access in Headscale. A timer maintained a broad `MASQUERADE` rule on the
tunnel exit. This form of source NAT substitutes an address of the outgoing
interface for the original source.

Run this **read-only** command on each host to list the chain in rule order:

```sh
iptables -t nat -S POSTROUTING
```

All rule blocks below are **simulated output, not commands to run**.
They show only the relevant lines. On `east`, the old rule matched any
destination reached through the tunnel from the local Pod subnet:

```text
-A POSTROUTING -s 10.32.1.0/24 -o tailscale0 -j MASQUERADE
```

On `west`, a second rule could translate traffic leaving the bridge
interface for the workspace. This simplified example matches the original
Pod subnets:

```text
-A POSTROUTING -s 10.32.1.0/24 -d 10.32.2.0/24 -o cni0 -j MASQUERADE
```

Each row represents a fresh connection to `10.32.2.9`.
The table shows the inner IP packet, not the tunnel's outer headers.

| Rules matching this connection | Source → destination leaving `east` | Source → destination reaching the workspace |
| --- | --- | --- |
| Tunnel masquerade on `east` | `100.64.0.11 → 10.32.2.9` | `100.64.0.11 → 10.32.2.9` |
| Only `east` has an exception | `10.32.1.8 → 10.32.2.9` | `10.32.2.1 → 10.32.2.9` |
| Both hosts have exceptions | `10.32.1.8 → 10.32.2.9` | `10.32.1.8 → 10.32.2.9` |

In the first row, `100.64.0.11` falls outside the source range of the
example rule on `west`. The workspace replies to `100.64.0.11`. Connection
tracking on `east` reverses the translation, changing the reply destination
back to `10.32.1.8`. This can hide a missing route back to `10.32.1.0/24`.
In the second row, `west` translates the source. Replies to `10.32.2.1`
undergo the reverse translation on `west`. We observed both kinds of translation in a
two-host trial.

## Exceptions on both hosts and the return route

For the third row, these two lines appear on **different hosts**, before
the matching masquerade rules or jumps to other chains. The first is the
tunnel exit on `east`; the second is the bridge exit on `west`:

```text
-A POSTROUTING -s 10.32.1.0/24 -d 10.32.2.0/24 -o tailscale0 -m mark ! --mark 0x4000/0x4000 -m comment --comment k3s-pod-peer -j RETURN
-A POSTROUTING -s 10.32.1.0/24 -d 10.32.2.0/24 -o cni0 -m mark ! --mark 0x4000/0x4000 -m comment --comment k3s-pod-peer -j RETURN
```

In the built-in `POSTROUTING` chain with policy `ACCEPT`, `RETURN` ends
processing in that chain. Ordinary internet traffic does not match the
destination subnet and keeps its existing egress NAT. For new connections
initiated on `west`, the subnet pair and host roles are reversed.

The workspace now replies directly to the jump Pod: `10.32.2.9 → 10.32.1.8`.
On `west`, the route for `10.32.1.0/24` sends the packet through the tunnel
to `east`. On `east`, the packet leaves through `cni0`. ARP resolves local neighbors;
there is no cluster-wide ARP table.

**Service traffic.** A Service address may already have been translated
to the backend Pod `10.32.2.9` by the time the packet reaches `POSTROUTING`.
The negated mark test excludes packets with the `0x4000` bit set for
kube-proxy masquerading. Those packets continue to the existing rules.
Not every Service connection carries this mark.

## Troubleshooting SSH access

Use a fresh connection through `east` to the workspace on `west`. Existing
connections can retain earlier NAT mappings. In this setup the jump service
and the workspace authenticate the SSH user separately.

| Symptom on the workspace leg | What to check next |
| --- | --- |
| The connection times out before the SSH handshake. | Check the [forward and return routes](route-lifecycle.md), the Headscale grant and Kubernetes network policies for this TCP flow. Route approval alone does not grant access. |
| The source IP in the workspace SSH log is a node or bridge address instead of `10.32.1.8`. | Compare the [expected and observed source](diagnosis.md) for that connection. Check intermediate proxies and the order of NAT exceptions on both hosts. |
| The source IP is `10.32.1.8` and SSH returns `Permission denied (publickey)`. | Check the username, the key offered by the client and the authorized keys for the workspace account. The two SSH servers can use different keys. |

In a separate lab, all nodes were ready and the subnet routes were approved,
but Pod traffic still required its own access grant. Hybridscale does not
grant network access or manage SSH user keys.

## From host scripts to a shared topology

Installing the exceptions on both hosts restored the original source at
the workspace. The host scripts now repeated the same list of subnets.
Every node change required coordinating those lists, rule ordering,
route ownership and policy across the cluster.

We also tried K3s-managed subnet advertisement in isolation. It could
publish the local Pod range, but did not decide which Pod sources to
trust or reconcile existing NAT rules. We kept the host VPN independent
so operators could reach a machine during cluster maintenance.

Hybridscale replaces the repeated peer lists with one approved topology.
It keeps the decision to trust a host separate from the decision to
change that host's rules.

| Task | Responsibility |
| --- | --- |
| Node enrollment | Operators review the mapping between node names and tailnet addresses in Git. |
| Pod subnet inventory | Hat joins the approved mapping to fresh Kubernetes inventory. The publisher signs the resulting snapshot. |
| Publisher outage | Each host keeps the last verified topology. Local checks can continue without querying Kubernetes. |
| Rule maintenance | Boots compares the snapshot with local identity, routes and the tagged `k3s-pod-peer` exceptions. We enabled `--apply` only after an explicit handoff on each host. |
| Forwarding and access | The existing tunnel and kernel forward packets. Operators approve routes and grant access in Headscale. Kubernetes network policy and SSH authentication still apply. |

Publishing or withdrawing a subnet is a [separate operation](route-lifecycle.md).
Boots does not take over ordinary egress, rewrite unrelated firewall rules
or automatically approve a new node.

## Rollout and field tests

We checked whether the source IP at the destination matched the sending
Pod, whether a host refreshed and audited a signed snapshot, and whether
Boots was the sole writer for the peer exceptions. A host can pass the
first two checks while another service still owns its rules.

We switched hosts one at a time. We tested
bidirectional TCP and UDP, recorded source IPs at the destination, and compared
allowed and denied connections under policy. We also verified unrelated
egress and opened new SSH connections through the jump.

In the [v1.0.1 field test](support.md), each of eight mixed-version nodes
sent traffic to the other seven. For each direction we tested three ways
to reach the destination (Pod IP, ClusterIP and Service DNS) over both TCP
and UDP. After handoff, the source IP matched the sending Pod in
**all 336 checks (8 × 7 × 6)**. One pre-handoff UDP timeout did not recur
in a targeted retest or the final run. These were source-address checks,
not 336 SSH logins, a cold reboot test or a throughput benchmark.

For a new site, [audit a pair](index.md) first. Then
[hand off one host at a time](source-preservation.md). Keep the live roster,
access details and recovery contacts in your site's operations guide.

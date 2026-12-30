# Why Hybridscale?

An SSH jump host exposed a problem in our development cluster. A workspace
could accept the connection when its jump Pod ran on the same node. Move
the jump Pod to another site and a policy intended to admit that Pod could
stop matching. The route still worked. The receiving end saw a different
source address.

The cluster spanned multiple networks. Each Linux node ran its own Tailscale
daemon, coordinated by Headscale. K3s assigned a Pod subnet to each node.
Flannel used `host-gw`, with subnet routes carrying traffic between sites
that did not share an Ethernet segment.

## What we managed by hand

Operators advertised each node's Pod subnet, approved the route and
configured access in Headscale. A host timer kept a broad `MASQUERADE`
rule in place for Pod traffic leaving through the tunnel. This gave the
receiver a node address it could reply to, even when it had no working
return path to the original Pod. It also hid which Pod opened the connection.

Consider two example sites. The jump Pod is `10.32.1.8` on `east`; the
workspace is `10.32.2.9` on `west`. The jump opens a **new** TCP connection
to the workspace. We want to preserve the jump Pod's address on this leg,
not the laptop's address on the first leg.

| Where the source changes | What the workspace can see |
| --- | --- |
| Sending host, on the way out of the tunnel interface | A sending node address |
| Receiving host, on the way to the local bridge | A receiving bridge address |
| Neither host translates the Pod pair | `10.32.1.8` |

We saw both kinds of translation during a two-host trial. Exempting only
the sender was insufficient. A separate lab also showed that routing and
authorization were independent: the nodes were ready and their subnet
routes approved, but Pod traffic needed its own access grant.

The return packet does not require a cluster-wide ARP table. `west` looks
up `10.32.1.8`, routes the packet toward the peer for `10.32.1.0/24`, and
`east` delivers it on its local bridge. The tunnel carries the original
IP packet. ARP resolves local neighbors where needed.

## What changed

First we installed exceptions for approved Pod subnet pairs **at both
ends**. Ordinary egress still used NAT, and traffic marked for service
masquerading kept its own path. This fixed the address seen by the
workspace. But the list of subnets was now repeated in host scripts.
Every node change required coordinating those lists, rule ordering,
route ownership and policy across the cluster.

We also tried K3s-managed subnet advertisement in isolation. It could
publish the local Pod range, but did not decide which Pod sources to
trust or reconcile existing NAT rules. We kept the host VPN independent
so operators could reach a machine during cluster maintenance.

Hybridscale replaces the repeated peer lists with one approved topology.
It keeps the decision to trust a host separate from the decision to
change that host's rules.

| Decision | Owner today |
| --- | --- |
| Which nodes belong? | Operators review the mapping between node names and tailnet addresses in Git. |
| What are their Pod ranges? | Hat joins the approved mapping to fresh Kubernetes inventory. The publisher signs the resulting snapshot. |
| What if the publisher is unreachable? | Each host keeps the last verified topology. Its local checks can continue without querying Kubernetes. |
| Which rules need repair? | Boots compares the snapshot with local identity, routes and the tagged `k3s-pod-peer` exceptions. Only hosts explicitly handed over run in apply mode. |
| Who carries and authorizes traffic? | The existing tunnel and kernel forward packets. Headscale approves routes and grants access. Kubernetes network policy and SSH authentication still apply. |

Publishing or withdrawing a subnet is a [separate operation](route-lifecycle.md).
Boots does not take over ordinary egress, rewrite unrelated firewall rules
or automatically approve a new node.

## How we measured adoption

We tracked three different facts: whether a receiving Pod saw the expected
source, whether a host refreshed and audited a signed snapshot, and whether
Boots was the sole writer for the peer exceptions. A host can pass the
first two checks while another service still owns its rules.

That distinction allowed a gradual rollout without a flag day. We tested
bidirectional TCP and UDP, checked what each receiver saw, and compared
allowed and denied connections under policy. We also verified unrelated
egress and opened new SSH connections through the jump. Existing connections
can retain earlier NAT decisions.

For a new site, [audit a pair](index.md) first. Then
[hand off one host at a time](source-preservation.md). Keep the live roster,
access details and recovery contacts in your site's operations guide.

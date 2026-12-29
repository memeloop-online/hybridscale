# Hybridscale

Declarative hybrid-cloud networking for Kubernetes clusters whose hosts already
use Tailscale or Headscale.

Hybridscale coordinates host networking. It is not a VPN, a CNI plugin or a
packet proxy. Applications do not send traffic through it.

## Design

* **Hat** turns Kubernetes node inventory and an operator's policy into a
  topology snapshot. A node announcement alone is not a grant of trust.
* **Boots** compares that snapshot with local networking. It can also repair
  IPv4 source preservation. The host uses a local copy of the last approved
  snapshot even if Kubernetes, GitOps or Hat is down.

The two roles share one Rust codebase and one `hybridscale` executable. The
default is read-only. See the [roadmap](ROADMAP.md) for rollout gates
and [GitHub milestones](https://github.com/memeloop-online/hybridscale/milestones)
for progress. This project is independent of, and not endorsed by, Tailscale.

## First audit

This release observes Linux IPv4 hosts with subnet routes over a Tailscale
interface, a CNI bridge and iptables source-preservation exceptions. See
[what is checked](docs/audit.md) before interpreting a report.

On a trusted machine with read access to the Kubernetes Node list, adapt
[the example policy](examples/policy.json) to the nodes you administer:

```sh
kubectl get nodes -o json > nodes.json
hybridscale hat --policy policy.json --inventory nodes.json > topology.new &&
  mv topology.new topology.json
```

Copy **only the snapshot** to the appropriate host over an authenticated
management channel. Run Boots with permission to read the local NAT table:

```sh
hybridscale boots --topology topology.json --node east
```

Boots needs `ip`, `iptables` and `tailscale` on the host, not a kubeconfig
or Headscale token. See [source preservation](docs/source-preservation.md)
before enabling writes, and [release verification](docs/releasing.md) for the
artifact promotion process.

## Route lifecycle

The [route guide](docs/route-lifecycle.md) covers publishing a local Pod
subnet, checking primary selection from another host and explicitly
withdrawing that subnet. This operation is independent of the NAT timer.

## Signed snapshots

[Publish and synchronize](docs/delivery.md) approved topology from a trusted
GitOps installation. Boots uses a local store independently of delivery.

## Diagnose a path

Run `hybridscale boots --topology topology.json --node east --diagnose west`
to include primary selection, the recent transport and local interface MTUs.
See [interpreting a diagnosis](docs/diagnosis.md) to add evidence from the
control plane or a receiving application.

## Manage a host

The Linux archive includes [installation and upgrade tools](docs/packaging.md)
for systemd and OpenRC. Install in audit mode, inspect a local run, then
choose when to schedule checks and transfer rule ownership.

See [support and recovery](docs/support.md) for tested environments, trust
boundaries and how to return a host to its last working state.

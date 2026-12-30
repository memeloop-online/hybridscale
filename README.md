# Hybridscale

[English guide](https://memeloop-online.github.io/hybridscale/) ·
[简体中文手册](https://memeloop-online.github.io/hybridscale/zh/) ·
[Source NAT across sites](docs/why-hybridscale.md) ·
[Releases](https://github.com/memeloop-online/hybridscale/releases)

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

The optional [cluster console](docs/console.md) · [集群控制台](docs/zh/console.md)
runs separately on Node.js 24. It displays host reports and directional
Tailnet metrics and exports upgrade plans. Existing v1.0.1 hosts can report
without a binary upgrade. The console cannot run commands on hosts.

## Get started

Start with the [offline example](docs/index.md) or [离线示例](docs/zh/index.md)
before running a read-only audit on a pair of Linux hosts. Compare
their reports with source IPs recorded at the destination. A working path and
an empty repair plan do not tell you which program owns the rules.

* [Understand an audit](docs/audit.md) · [Diagnose a path](docs/diagnosis.md)
* [Install Boots](docs/packaging.md) · [Deliver signed snapshots](docs/delivery.md)
* [Hand off source preservation](docs/source-preservation.md) · [Manage a Pod route](docs/route-lifecycle.md)
* [Support and recovery](docs/support.md) · [Release process](docs/releasing.md)

# Hybridscale

Declarative hybrid-cloud networking for Kubernetes clusters whose hosts already
use Tailscale or Headscale.

Hybridscale coordinates host networking. It is not a VPN, a CNI plugin or a
packet proxy. Applications do not send traffic through it.

## Design

* **Hat** turns Kubernetes node inventory and an operator's policy into a
  topology snapshot. A node announcement alone is not a grant of trust.
* **Boots** runs on a host, compares that snapshot with local networking and
  reports differences. The host should remain reachable even if Kubernetes,
  GitOps or Hat is down.

The two roles will share one Rust codebase and one `hybridscale` executable. The
first milestone is read-only. See the [roadmap](ROADMAP.md) for rollout gates
and [GitHub milestones](https://github.com/memeloop-online/hybridscale/milestones)
for progress. This project is independent of, and not endorsed by, Tailscale.

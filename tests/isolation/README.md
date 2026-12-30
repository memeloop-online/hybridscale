# Two-cluster release acceptance

Use a disposable GitHub-hosted Ubuntu amd64 VM with Docker, kernel TUN,
passwordless `sudo` for `nsenter`, iproute2, jq, OpenSSL and the release
packaging tools. Do not run on a shared runner or a cluster host. The K3s
containers are privileged and share the runner kernel; network namespaces
are not a security boundary against untrusted code.

```sh
bash tests/isolation/cluster.sh "$archives" v1.0.1
```

Provide an absolute directory containing authenticated Linux amd64 release
archives and their `.tar.gz.sha256` companions for v0.6.0 and the candidate
version supplied as the second argument (`v1.0.1` above). Verify
the source and checksums before invoking the fixture: `run.sh` extracts
the candidate publisher before exercising the installer.

## Contract

`cluster.sh` creates a fresh private directory and calls
`bash "$here/run.sh" "$lab" "$@"` once while both clusters are running.
Each of `$lab/a` and `$lab/b` contains:

* `node.txt`, `nodes.json` and `cluster.uid`: the single Ready node's name,
  the Kubernetes NodeList and the `kube-system` namespace UID.
* `ip.txt`, `status.json` and `policy.json`: the local Tailscale IPv4 address,
  real daemon status and the synthetic one-node Hat policy. The lab matches
  the identity against its own Headscale registration and address range.
  Production policy must come from independent operator approval.
* `routes.json`, `postrouting.txt` and `bin/`: initial observations and
  live read-only wrappers for `tailscale status --json`, `ip -j -4 route
  show table all` and `iptables -w 5 -t nat -S POSTROUTING`. The wrappers
  use `container.id` to select the node, not the runner's network.

`run.sh` owns the per-site `publication/` and `root/` paths. The latter
is a staged `DESTDIR` on the runner, not the K3s filesystem. Use the site's
`bin` first on `PATH` for sync and audit. Never enable apply in this harness.
Do not print or upload lab files, daemon logs, kubeconfigs or credentials.
The exit trap removes the two containers, their anonymous volumes, the
per-site Docker networks and the temporary directory.

## Scope

Each site has its own K3s server, datastore, agent, scheduled sandbox Pod,
bridge route, Docker network, loopback Headscale server and kernel-mode
Tailscale daemon. The sites use disjoint synthetic ranges. No ports are
published, no host network is joined and no existing ACL, tailnet or
Kubernetes context is used. Registry and release downloads require egress.
The single-use enrollment key travels over a pipe to a private temporary
file inside the node. The embedded DERP configuration uses no public map.

The launcher checks three distinct network namespaces (runner and both nodes),
distinct cluster UIDs and addresses, explicit empty peer maps and readable
local networking state. The delivery scenario
exercises signed inventory and package selection against both environments.
This is **not** an init-system boot, a live package rollout onto two VMs,
an mTLS transport test, proof of cross-cluster packet filtering, or a
multi-node forwarding or NAT repair test. One node means zero remote peers.
The separate packaging and network-namespace jobs cover other boundaries.

## Inputs

The script pins [Headscale 0.29.9](https://github.com/juanfont/headscale/releases/tag/v0.29.9)
and [Tailscale 1.98.4](https://pkgs.tailscale.com/stable/tailscale_1.98.4_amd64.tgz.sha256)
by SHA-256. [K3s v1.34.3+k3s1](https://github.com/k3s-io/k3s/releases/tag/v1.34.3%2Bk3s1)
is pinned to its Linux amd64 manifest digest. The sandbox image uses a version tag.

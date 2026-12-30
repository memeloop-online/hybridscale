# Support and recovery

Hybridscale manages host networking, not the Kubernetes or VPN lifecycle.
The operator owns the trust roots, route approvals and the choice of rule
writer. A Kubernetes Node announcement alone never enrolls a host.

| Surface | Supported path | Evidence and limits |
| --- | --- | --- |
| Hosts | Linux amd64, glibc or musl, IPv4 | CI runs the release binary on Alpine and Ubuntu and tests the systemd and OpenRC service lifecycle on Debian. Live upgrades on systemd. OpenRC scheduling after boot is operator-managed. |
| Routing | Independent Tailscale daemon, approved subnet routes, local CNI bridge | K3s and Headscale lab. A selected route is not proof of delivery. No K3s VPN provider is required. |
| Rules | One iptables frontend per host, matching restore command | Kernel tests for nft and legacy separately. Not a native nftables manager. Only tagged peer exceptions are reconciled. |
| Trust | Per-cluster signing key and cluster ID; authenticated delivery | Two independent [single-node sites](https://github.com/memeloop-online/hybridscale/tree/v1.0.1/tests/isolation) check enrollment, wrong trust domains, upgrade and offline use. This is not a cross-site throughput test. |
| Diagnostics | Point-in-time local observations, optional receiver and policy evidence | See [diagnosis](diagnosis.md). No host agent needs cluster-admin or Headscale credentials. |

Check the release notes for exact builds and live coverage. For a new site,
run [audit](audit.md) on every host. Verify fresh TCP and UDP connections in
both directions, the source seen by the receiving Pod, and an unrelated
external connection before and after each [writer handoff](source-preservation.md).
Keep the previous binary and ownership settings available.

## If a change fails

* **Refresh failed.** Keep the last verified store. Boots reads this local
  state independently of the publisher. Check the clock, certificate chain,
  signing key, cluster ID, host identity and inventory. Restore delivery and
  [sync a fresh publication](delivery.md). Do not erase replay history.
  For suspected trust compromise, pause both sync and apply and independently
  re-establish trust before re-enrolling.
* **Upgrade failed.** Pause scheduling and drain the one-shot check. Select
  audit and inspect `current` and `previous`. From the [package](packaging.md)
  run `sh packaging/install.sh revert` if `previous` is the intended release.
  Verify the executable version, run the audit and repeat the traffic checks.
  Restore the intended owner and schedule only after these checks pass.
* **Connectivity changed.** Use an independent management path. Compare
  `boots --plan` with the last working state. Return tagged rule ownership to
  exactly one previous writer if needed. Check advertisements, approvals and
  grants [separately](route-lifecycle.md). Revert only the affected prefix.
  Stopping or removing the package does not roll back network policy.

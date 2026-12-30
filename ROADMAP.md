# Milestones

Each release is built from a reviewed commit on `main`. Close the corresponding
GitHub milestone only after its acceptance criteria have been exercised. Ship
the accepted artifact, its checksum and test evidence in a GitHub Release.

| Version | Scope | Acceptance |
| --- | --- | --- |
| 0.1.0 | Hat inventory and policy; Boots read-only host audit | Reproduce a two-site topology, detect missing or misordered rules, distinguish missing observations from drift, inspect two live hosts without changing network state. |
| 0.2.0 | Linux IPv4 source preservation | Hand off a pair of hosts from an existing rule owner, preserve service and external masquerading, retain the last known good snapshot during outages, verify fresh connections both ways and rehearse explicit restoration. |
| 0.3.0 | Route lifecycle | Advertise approved local prefixes, observe approval and selection, verify withdrawal and unrelated prefix retention. |
| 0.4.0 | GitOps and offline operation | Enroll a new host and distribute policy without replicating administrative credentials. Exercise stale inventory, control-plane outages and recovery. |
| 0.5.0 | Diagnostics | Localize route, policy, NAT and path-MTU failures on multiple sites. Report direct and relayed paths. |
| 0.6.0 | Host packaging and upgrades | Install, upgrade, revert and uninstall on systemd and OpenRC hosts. Include mixed nftables and iptables coverage. |
| 1.0.0 | Stable operator contract | Repeat installation and upgrade in independent clusters, verify isolation and publish the support matrix and recovery procedure. |
| 1.0.1 | Static Linux release | Check the same binary on Alpine and Ubuntu and hand off a live OpenRC host. |
| 1.1.0 | Operator console | Exercise OIDC access control, signed inventory, mutually authenticated host reports, NAT previews, directional link measurements and a batch upgrade plan. |

Cluster-specific addresses, credentials, live command output and installation
records belong in the operator's private configuration, not in this repository.

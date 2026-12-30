# Understanding a host audit

Hat joins Kubernetes node names to operator-approved Tailscale IPv4 addresses
and reads the IPv4 Pod CIDR assigned to each node. It ignores nodes outside the
policy. The policy is a trust boundary; Hat does not derive authorization from
node labels. A partial inventory, missing approved member or overlapping Pod
network is an error. Replace the previous snapshot only after Hat succeeds.

Boots reads the following observations:

* The local identity and each remote subnet's primary owner reported by
  `tailscale status --json`. Missing ownership evidence is **unknown**, not a
  request to remove the peer.
* The local bridge route and remote tunnel routes, plus a kernel lookup for
  each remote network using a representative forwarded source. This does not
  send probe packets. The first usable remote address and second usable local
  address sample one path, not every address or packet mark.
* Tagged `k3s-pod-peer` source-preservation exceptions in IPv4 `iptables`
  POSTROUTING. Each pair needs a tunnel egress rule and a bridge egress rule,
  excluding packets marked `0x4000/0x4000` for service masquerading. The
  reference layout orders peers by network address and puts the exceptions
  before applicable Tailscale, Flannel and general masquerading rules.

Set `--bridge` and `--tunnel` to override `cni0` and `tailscale0`. The audit
only observes the selected iptables backend, not arbitrary jumps, additional
nftables chains or other packet-processing programs. It does not validate
Headscale grants, network policy or end-to-end delivery. A green report means
the checked observations match this specific layout.

| Exit | Meaning |
| --- | --- |
| 0 | All observed checks matched. |
| 1 | Could not load or validate input. |
| 2 | Completed audit with configuration drift. |
| 3 | Incomplete observations. Check all findings for concurrent drift. |

For a valid audit invocation the JSON report is on stdout. CLI usage errors
instead print a diagnostic on stderr. Never interpret missing output as a clean
report. Treat topology and reports as private infrastructure records.

## Example: the NAT table could not be read

Suppose `topology.json` contains just `east` (`10.32.1.0/24`) and `west`
(`10.32.2.0/24`). Run a read-only audit on `east`:

```sh
hybridscale boots --topology topology.json --node east
```

If only the POSTROUTING observation fails, the command exits 3:

```json
{
  "node": "east",
  "peers": 1,
  "findings": [
    {"level": "unknown", "check": "nat", "message": "could not read iptables POSTROUTING"}
  ]
}
```

Run `iptables -w 5 -t nat -S POSTROUTING` as the same user to see the
underlying error. Check access and the selected backend, then repeat the
audit. An unreadable chain is not an empty chain. If the next report shows
only NAT drift, [preview the proposed repair](source-preservation.md).

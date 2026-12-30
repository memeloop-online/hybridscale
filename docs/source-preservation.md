# Hand off IPv4 source preservation

Boots manages one class of rules: `k3s-pod-peer` exceptions in the built-in
IPv4 `nat` table's `POSTROUTING` chain. Reserve this exact comment for one
cluster and one writer per host. A private subchain with `RETURN` would
resume processing in the parent chain and could still masquerade the packet.

For each approved remote Pod CIDR, the sending host exempts forwarded traffic
out of the tunnel. The receiving host exempts the reverse match out of the
local bridge. Marked service traffic still reaches kube-proxy's masquerade
path. Existing egress rules remain the responsibility of their current owner.
Boots does not change Tailscale preferences, grants, routes or CNI settings.

## Commission one pair

1. Install the reviewed executable and copy the complete Hat snapshot to a
   root-owned directory. Keep the previous snapshot and service configuration.
   Publish replacements by renaming a verified file on the same filesystem.
   When inventory or transport is unavailable, leave the local file in place.
2. Audit both hosts. Verify that forward and reverse routes are approved and
   that your access policy permits the intended connections. Check both
   directions with fresh connections between test Pods and observe the source
   at the receiving socket. Also check a Service and an external destination.
3. Preview changes on each host, substituting its inventory name for `east`:

   ```sh
   hybridscale boots --node east --topology /etc/hybridscale/topology.json --plan
   ```

   A `null` transaction with a clean report means no repair is needed. Drift returns exit code 2
   even in preview. A route or identity finding, or an incomplete observation,
   blocks any transaction. Inspect the [audit report](audit.md) in that case.
4. Transfer ownership of the tagged rules from the previous writer, keeping
   its unrelated jobs running. Apply on one host at a time:

   ```sh
   hybridscale boots --node east --topology /etc/hybridscale/topology.json --apply
   ```

   Boots serializes its own writers with `/run/hybridscale.lock`. It submits
   exact deletions and insertions to `iptables-restore --wait 5 --noflush`
   in one transaction and reads back the result. A failed commit is reported;
   a failed readback requires a fresh inspection, not a full-table restore.
   The built-in policy must be `ACCEPT`. Use matching iptables and restore
   backends. Resolve unsupported rules and peer withdrawals with the current
   owner: Boots refuses to prune exceptions missing from a snapshot. A repair
   rebuilds only the managed set, resetting its counters. Clean runs do not
   write anything.
5. Repeat the preview and traffic checks. Periodic runs can use the same
   command from a host timer. Set a service timeout for local tools and keep
   management connectivity independent of Kubernetes.

## Example: one missing tunnel exception

Suppose the preview in step 3 on `east` shows just this entry in
`report.findings`:

```json
{
  "level": "drift",
  "check": "nat",
  "message": "missing k3s-pod-peer RETURN from 10.32.1.0/24 to 10.32.2.0/24 via tailscale0"
}
```

Check `transaction` for both directions. On `east`, traffic from
`10.32.1.0/24` to `west` leaves via `tailscale0`; traffic from
`10.32.2.0/24` to `east` leaves via `cni0`. The plan can delete and
reinsert the existing bridge exception to restore the pair in order.
Confirm the interfaces and ownership before step 4. After repair, repeat
the preview and look for:

```json
{"report": {"node": "east", "peers": 1, "findings": []}, "transaction": null}
```

For a fresh direct connection from Pod `10.32.1.7` to Pod `10.32.2.8`,
the receiving socket should see `10.32.1.7`. If it sees another address,
[record the two addresses for diagnosis](diagnosis.md).

## Return ownership

Stop the Boots writer and wait for any running invocation to finish. Restore
the previous owner's snapshot and configuration, start its reconciliation
job and repeat the audit and fresh-connection checks. Leave working rules in
place during handoff. Replacing the whole NAT table would discard concurrent
changes by other network components.

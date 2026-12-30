# Advertise a Pod subnet

A subnet router can advertise a prefix before the control plane approves it.
Several routers can retain approval for the same prefix even when only one
is selected. Verify forwarding on the selected path separately.

## On the advertising host

Use a trusted Hat snapshot and the local node name to preview the
advertisement without changing the daemon's settings:

```sh
hybridscale routes --topology topology.json --node east
```

Confirm that `node` and `prefix` match the intended host and Pod subnet.
If `desired` is `true` and `advertised` is `false`, add the prefix:

```sh
hybridscale routes --topology topology.json --node east --apply
```

`previously_advertised` describes the first read, `desired` the requested
state, and `advertised` the observed result. `changed` is true only for a
verified write. A successful preview exits zero, including when the desired
advertisement is missing. The command does not require a working route to the
peer or access to Kubernetes.

The command checks the Tailscale identity and uses the local daemon's Unix
socket for both status and preferences. It requires `tailscale`, `curl` with
Unix socket support and permission to access that socket. `--socket` selects
a non-default installation. Keep its directory under operator control.

There must be one writer for the advertised list per daemon. LocalAPI can mask
an unrelated preference, but cannot atomically add one prefix. Hybridscale
preserves the other IPv4 and IPv6 entries, including default routes. It locks
cooperating writers beside the socket, re-reads the current list before a
change, and verifies the result. A concurrent external writer can still race
the update. After a timeout or failed verification, run a new preview to
determine the actual state.
On an active app connector, updating the list also clears learned routes in
tailscaled. Hybridscale allows previews but declines these writes.

## Observe from another host

Approve the exact subnet with the control plane or use an existing
auto-approver. Keep those credentials off the advertising hosts. Inspect
the control plane's approvals directly; do not reconstruct them from active
advertisements. Then run this on `west`:

```sh
hybridscale routes --topology topology.json --node west --observe east
hybridscale boots --topology topology.json --node west
```

`selected` is true for an exact primary route on the expected peer, false
for a conflicting owner, and null when selection is unknown. It does not
measure delivery. Check kernel forwarding and fresh application connections
separately.

## Example: advertised but selection is still unknown

In this example, `east` has Pod CIDR `10.32.1.0/24` and has not yet
advertised it. The first preview returns:

```json
{
  "node": "east", "prefix": "10.32.1.0/24",
  "previously_advertised": false, "desired": true,
  "changed": false, "advertised": false
}
```

The preview did not write anything. After a verified first advertisement,
`changed` and `advertised` are both `true`. The `--observe east` command
on `west` can still return:

```json
{"observer": "west", "peer": "east", "prefix": "10.32.1.0/24", "selected": null}
```

`selected: null` indicates unknown selection, not denied approval. Check approval for that exact
prefix on `east` and the route visible to `west`, then repeat the observation.
Once `selected` is `true`, [audit forwarding on `west`](audit.md) and try a
fresh connection to a Pod on `east`.

## Withdraw explicitly

Drain traffic and stop any scheduled advertisement for this host. Use a
snapshot authorizing the exact local prefix, not a shortened list of peers.
Preview withdrawing `10.32.1.0/24` from `east` without changing the list:

```sh
hybridscale routes --topology topology.json --node east --withdraw 10.32.1.0/24
```

Confirm that `node` is `east` and `prefix` is `10.32.1.0/24`.
If `desired` is `false` and `advertised` is `true`, remove the prefix:

```sh
hybridscale routes --topology topology.json --node east --withdraw 10.32.1.0/24 --apply
```

This withdraws the advertisement even if it predates Hybridscale. Verify
selection from a second host. Retire control-plane approval separately, keeping
unrelated approvals intact. The command does not modify firewall rules.

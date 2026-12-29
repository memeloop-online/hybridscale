# Advertise a Pod subnet

Treat advertisement, authorization, selection and forwarding as different
observations. A subnet router can announce a prefix before the control plane
approves it. Multiple routers may have approval while only one is selected.
An idle approval is still an approval.

## On the advertising host

Use a trusted Hat snapshot and the local node name. Review the proposed change
before applying it:

```sh
hybridscale routes --topology topology.json --node east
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

## Withdraw explicitly

Drain traffic and stop any scheduled advertisement for this host. Use a
snapshot authorizing the exact local prefix, not a shortened list of peers.
For example, if the local Pod CIDR on `east` is `10.32.1.0/24`:

```sh
hybridscale routes --topology topology.json --node east --withdraw 10.32.1.0/24
hybridscale routes --topology topology.json --node east --withdraw 10.32.1.0/24 --apply
```

This withdraws the advertisement even if it predates Hybridscale. Verify
selection from a second host. Retire control-plane approval separately, keeping
unrelated approvals intact. The command does not modify firewall rules.

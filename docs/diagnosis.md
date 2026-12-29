# Interpreting a diagnosis

Run this on the sending host. It uses local observations, sends no probe
packets and cannot be combined with `--apply` or `--plan`.

```sh
hybridscale boots --topology topology.json --node east --diagnose west
```

`report` covers **all** approved peers on the host. `path` adds details for
the requested peer:

* `selected` reports primary selection of its exact Pod subnet. A missing
  route can mean pending approval, policy filtering or incomplete observations.
  Compare the advertisement, authorization and peer view separately using
  the [route guide](route-lifecycle.md).
* `peer_transport` is the peer's recent Tailscale transport: `direct`,
  `peer_relay`, `relay`, `offline` or `unknown`. An idle peer's home relay
  is not evidence of relayed traffic. A direct connection to a peer does not
  establish that it is the router handling this subnet.
* `tunnel_mtu` and `bridge_mtu` are local link limits. The path can be
  narrower. A timeout alone is not a measurement.

## Add measurements for one direction

Use `--evidence east-to-west.json` for facts from a matching flow. For example,
if a router reported an MTU of 1280 for a 1400-byte IP packet:

```json
{
  "source_node": "east",
  "target_node": "west",
  "path_mtu": 1280,
  "packet_size": 1400
}
```

The two names are required. Omit any unknown fields. Set `approved` and
`policy_permits` only from the applicable control-plane authorization and
policy decision. Compare `expected_source` (sending Pod IPv4) and
`observed_source` (the address seen at the receiving socket) for the same
fresh connection. A mismatch warrants checking intermediary proxies and both
hosts' NAT exceptions.

Evidence is supplied by the operator, not collected or signed by Boots.
Diagnoses use [audit exit codes](audit.md). A zero result means no detected
fault in the available evidence, not verified end-to-end connectivity.

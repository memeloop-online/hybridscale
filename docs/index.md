# Hybridscale

Keep the original Pod IP visible across a routed Kubernetes cluster.
Hybridscale checks Linux hosts against an approved topology and can maintain
the IPv4 NAT exceptions for those paths. Traffic stays on the existing
Pod network and Tailscale tunnels.

[Why Hybridscale?](why-hybridscale.md) follows an SSH connection through
the network that led to the project.

## Run a first audit

Start with two Linux hosts on different Pod subnets. Use the
[Linux amd64 release](https://github.com/memeloop-online/hybridscale/releases/latest)
on a trusted inventory machine and on the hosts. The hosts need `tailscale`,
`ip`, `iptables` and permission to inspect the NAT table.

On the inventory machine, save a `policy.json` with the cluster Pod range
and the **Kubernetes node name → tailnet IPv4 address** of each approved
host. Replace these example values with your own:

```json
{
  "pod_network": "10.32.0.0/16",
  "nodes": {
    "east": "100.64.0.11",
    "west": "100.64.0.12"
  }
}
```

Use a private working directory and a Kubernetes identity that can list
nodes. Hat reads the assigned Pod ranges from the inventory.

```sh
umask 077
kubectl get nodes -o json > nodes.json &&
  hybridscale hat --policy policy.json --inventory nodes.json > topology.new &&
  mv topology.new topology.json
```

After a successful run, copy just `topology.json` to each host over an
authenticated channel. Run this on `east`, then repeat on `west` with the
two names exchanged:

```sh
hybridscale boots --topology topology.json --node east --plan
hybridscale boots --topology topology.json --node east --diagnose west
```

An empty `findings` list and `transaction: null` mean the inspected state
matches the plan. If there are findings, [read the audit](audit.md) before
deciding who should fix them. A missing observation is different from a
missing rule. Neither command changes the host or sends a test packet.

## Check the receiving end

Open a fresh connection from a test Pod on `east` to a listening Pod on
`west`, using its Pod IP. Compare the source reported by the receiving
socket with the sender's Pod IP. Repeat in reverse. If a node or bridge
address appears instead, [diagnose the path](diagnosis.md) on both hosts.
Test a Service separately: its forwarding and masquerade rules may differ.

## Choose the next task

| Goal | Guide |
| --- | --- |
| Automate trusted topology updates | [Publish and verify snapshots](delivery.md) |
| Schedule host checks or upgrade the binary | [Install Boots](packaging.md) |
| Make Boots the only writer for peer rules | [Transfer ownership](source-preservation.md) |
| Advertise a subnet or inspect its primary router | [Manage Pod routes](route-lifecycle.md) |
| Recover after a failed change | [Support and recovery](support.md) |
| Promote a tested build | [Release process](releasing.md) |

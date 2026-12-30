# Signed topology delivery

The publisher signs the topology generated from a fresh NodeList.
The transport distributes only the signed JSON, not the raw inventory.
Each host verifies the bundle and stores the topology locally. Neither Kubernetes
credentials nor the signing key belong on those hosts.

## Publish

For `east` and `west`, start with `examples/policy.json` from the archive.
Replace the sample addresses with approved values, save it as `policy.json`
and publish **one** bundle for both hosts. `demo` is the cluster ID, not a
node name. The example assumes `hybridscale` is on `PATH`.

Give the publisher `list` on core `nodes`, the reviewed policy and a dedicated
Ed25519 PKCS#8 PEM signing key outside Git. Pin the corresponding SubjectPublicKeyInfo
PEM public key on each host through an authenticated enrollment process.
Choose a distinct cluster identifier. With a private working directory:

```sh
set -eu
umask 077
kubectl get nodes -o json > nodes.new
hybridscale publish --inventory nodes.new --policy policy.json \
  --cluster demo --signing-key private.pem --ttl-seconds 3600 > signed.new
mv signed.new signed.json
```

Use a fresh file on every successful collection. Its modification time is
the collection time in Unix seconds; do not copy stale inventory into a new
file. Use synchronized clocks. A partial list, missing approved node or
expired inventory fails publication. Use one publisher per cluster and
allow at least a second between distinct inventory revisions.

## Enroll and refresh

Keep the public key, store and parent directory under local operator control.
Download only to a separate inbox, for example over mutually authenticated
HTTPS. A signature verifies origin, not confidentiality. Bundle and store
contain private network addresses.

```sh
hybridscale sync --bundle /run/hybridscale/signed.json --cluster demo \
  --public-key /etc/hybridscale/public.pem --node east \
  --store /etc/hybridscale/verified.json &&
  hybridscale boots --topology /etc/hybridscale/verified.json --node east --plan
```

On a first install, expect a `sync` summary like this (illustrative Unix
seconds, not values to reuse):

```json
{"changed":true,"issued_at":1800000000,"expires_at":1800003600,"nodes":2}
```

Repeat on `west` with **both** `--node` arguments set to `west`. Repeating
`sync` on either host with the same still-valid bundle returns `changed: false`.
For a matching host the plan has one peer, empty `report.findings` and
`transaction: null`. If sync fails, `&&` skips the plan. Follow the
[refresh failure steps](support.md), then rerun both commands.

`sync` verifies the signed bytes, cluster, freshness and local tailnet
identity. It rejects older snapshots and conflicting content with the same
timestamp. The timestamp and topology are installed together by renaming a
flushed file. Reinstalling an identical current snapshot is a no-op.

Enable periodic refresh separately from the host's audit or reconciliation
timer. Boots reads the **installed local file** without rechecking the signature.
Never give the downloader write access to that store. A first installation
needs one successful sync.
An unavailable publisher or expired download leaves the last good topology in
service, including after a restart. Expiration limits new installations, not
the lifetime of existing network rules. Alert on refresh failures and the
reported `expires_at`; a fresh publication restores normal updates.

When rotating signing keys, provision the new verification key through the
same trusted enrollment channel, then publish a newer snapshot and confirm
sync. Keep the existing local store during rotation.

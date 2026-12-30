# Cluster console

The console displays one cluster's signed inventory, host audit reports
and optional Tailnet measurements. Operators can plan upgrade batches and
download JSON. The console cannot run host commands, approve routes, apply
rules or install releases. Existing v1.0.1 hosts need only the reporting
script and their existing credentials.

## Deployment and access

Run one console replica and an oauth2-proxy sidecar in the same Pod.
The examples use reserved names and addresses. Replace them with your
own endpoints and certificate identities.

| Client | Example destination | Access |
| --- | --- | --- |
| Browser | `https://console.example.org/` | HTTPS ingress to oauth2-proxy on port `4180`. Protect the whole site, including `/api/status`. |
| oauth2-proxy | `http://127.0.0.1:8080/` | Pod-local GET requests for assets and status. No authentication on this listener. Never publish it through a Service or ingress. |
| Host reporter | `https://inventory.example.org:8443/report` | Direct mTLS to the console's `8443` listener. Only `POST /report` is accepted. |
| Console | `https://inventory.example.org/signed.json` | Outbound mTLS to the existing [signed topology publisher](delivery.md) on port `443`. |

Expose only the proxy and the separate report listener from this Pod.
Restrict the latter to reporting hosts. Use TCP passthrough if a load
balancer sits in front of it: the console checks the client certificate,
not a forwarded header. The example uses the same DNS name on two ports;
route `443` to the publisher and `8443` to the console. The console does
not serve the bundle.

### Console process

Keep `console/` intact, including `VERSION` and `public/`, from the
reviewed source or release archive. Run from its parent directory.
[Node.js 24](https://nodejs.org/docs/latest-v24.x/api/typescript.html#type-stripping)
strips TypeScript types directly. No npm install or transpilation is needed.

```sh
export HYBRIDSCALE_CLUSTER=lab
export HYBRIDSCALE_BUNDLE=https://inventory.example.org/signed.json
export HYBRIDSCALE_PROMETHEUS=http://prometheus.monitoring.svc:9090
node console/server.ts
```

Omit `HYBRIDSCALE_PROMETHEUS` if no collector is available. Set the cluster
ID to the signed `cluster` value. Mount these files read-only:

| Files | Purpose |
| --- | --- |
| `/client/ca.pem` | CA bundle for the publisher's server certificate and incoming host client certificates. |
| `/client/client.pem`, `/client/client.key` | Console client identity for downloading the bundle. |
| `/client/public.pem` | Pinned Ed25519 publication verification key. Keep the signing key off the console. |
| `/tls/tls.crt`, `/tls/tls.key` | Report server chain and private key for `inventory.example.org`. Hosts must trust this chain. |

Restart the process after replacing mounted credentials. It reads them
at startup. Allow outbound access to the publisher and, if enabled,
Prometheus. No Kubernetes API credentials are required.

### Authentik and oauth2-proxy

Create a dedicated [Authentik OIDC provider](https://docs.goauthentik.io/add-secure-apps/providers/oauth2/)
with a **confidential** client, authorization code flow and PKCE **S256**.
Register `https://console.example.org/oauth2/callback` as an exact redirect
URI. Bind the application to `network-operators`. Include a `groups` array
in the ID token via the requested profile scope, and confirm that its values
match the allowed group. Use the issuer from discovery, including its
trailing slash.

Example [oauth2-proxy arguments](https://oauth2-proxy.github.io/oauth2-proxy/configuration/overview/)
behind a trusted HTTPS ingress that overwrites forwarded headers:

```text
--provider=oidc
--oidc-issuer-url=https://id.example.org/application/o/cluster-console/
--redirect-url=https://console.example.org/oauth2/callback
--code-challenge-method=S256
--scope=openid profile email
--email-domain=example.org
--oidc-groups-claim=groups
--allowed-group=network-operators
--http-address=0.0.0.0:4180
--upstream=http://127.0.0.1:8080/
--reverse-proxy=true
--cookie-secure=true
--api-route=^/api/
```

Each line is one argument, including the scope line. Inject
`OAUTH2_PROXY_CLIENT_ID`, `OAUTH2_PROXY_CLIENT_SECRET` and an independent
`OAUTH2_PROXY_COOKIE_SECRET` from a Secret into the proxy only. Serve the
site at `/` and route `/oauth2/` to the proxy too. Verify that a group member
can open the console, a nonmember cannot, and an unauthenticated request to
`/api/status` returns 401. The page uses `/oauth2/start` to renew login
and `/oauth2/sign_out` to end the proxy session.

## Host reports

Copy `console/report.sh` to each Linux host. Run it with permission to
read the local audit inputs and credentials. The default directory
`/etc/hybridscale` contains `verified.json`, `ca.pem`, `client.pem` and
`client.key`. Override it with `HYBRIDSCALE_DIR`. Issue a separate client
certificate per host: its single subject CN must equal the signed node
name, the report's `node` and `plan.report.node`. A shared client certificate
for downloading snapshots is not a fleet-wide reporting identity.

On systemd with a direct `hybridscale boots` command in
`hybridscale-boots.service`, the script reads the effective `ExecStart`
for the executable and mode. The node defaults to `hostname`. The optional
second argument is a curl `--resolve` entry; it preserves TLS name checks.

```sh
HYBRIDSCALE_NODE=east sh console/report.sh \
  https://inventory.example.org:8443/report inventory.example.org:8443:192.0.2.10
```

On OpenRC or a wrapper-based installation, supply the actual binary,
inventory name and configured mode (`audit` or `apply`):

```sh
HYBRIDSCALE_BIN=/opt/hybridscale-host/current/hybridscale \
HYBRIDSCALE_NODE=west HYBRIDSCALE_MODE=apply \
sh console/report.sh https://inventory.example.org:8443/report
```

`HYBRIDSCALE_ENDPOINT` and `HYBRIDSCALE_RESOLVE` are alternatives to the
arguments. A `/signed.json` suffix changes to `/report` **without changing
the port**. Use the explicit report URL for the split ports above.
Schedule this separately, for example every five minutes with a timer or
cron. Keep sync and apply independent of report delivery.

The script runs `--version` and `boots --plan` even in apply mode. It sends
the original `plan` for exits 0, 2 and 3, including `unknown` findings.
`snapshot_at` comes from the same verified file's `issued_at`. Only a
completed systemd apply run with usable result and exit time supplies
`last_apply_ok` and `last_apply_at`. Missing history does not imply success.

| Report response | Action |
| --- | --- |
| `204` | Refresh **Hosts** and check the receipt time. |
| `400` or `413` | Check the report structure or the 1 MiB body limit. |
| `403` | Check certificate CN, signed membership and both node names. A failed TLS handshake occurs before HTTP. |
| `503` | Restore a valid signed inventory and check the clocks before retrying. |

## Hosts and data freshness

Open **Hosts**, search by name, Tailnet IP or Pod subnet and select `east`.
Compare the host version with the separate console version. Check the
report receipt time, snapshot, peer count, [audit findings](audit.md) and
planned transaction. A null transaction can accompany incomplete observations.
Review the findings before considering any [host repair](source-preservation.md).

* The console verifies the signature, cluster, schema and validity window.
  It retries every five seconds before the first inventory and refreshes
  every 30 seconds thereafter. Only newer publications replace the inventory.
  `/api/status` returns 503 until the first successful verification. A failed
  refresh retains the previous view; expiry blocks new reports.
* `received_at` is server receipt time. `snapshot_at` is publication time,
  not the time sync ran. Timestamps are Unix seconds. If a fresh report
  shows **Behind**, inspect host sync. For **Newer**, check the console's
  bundle refresh. A report received before publication may also be stale.
* Reports are host observations, not signed attestations. Only the last
  accepted report per host is held in memory. Removal or a changed Tailnet IP
  or Pod subnet clears it. Restarting loses reports; replicas do not share
  them. Wait for new submissions.
* **Refresh** fetches status, not a new host audit. Ages advance in the
  browser between requests. On failure the page can show the last successful
  response. Check the fetch time and retry. Switch languages in the header.

## Tailnet paths

Select row `east`, column `west` for that direction. Compare the reverse
cell separately. Check sample age, RTT, loss, online status and transport
(`direct`, `peer_relay` or `relay`). Online status does not establish
reachability or application delivery. Use [path diagnosis](diagnosis.md)
and a fresh application connection for that.

Each status request optionally runs a fixed Prometheus instant query at
`/api/v1/query`. The collector must expose these series:

| Series | Use |
| --- | --- |
| `tailscale_collector_last_success_timestamp_seconds` | Required positive collection time per `instance`. |
| `tailscale_self_info`, `tailscale_peer_online` | Map source and peer `ip` to signed Tailnet addresses. Online values are 0 or 1. |
| `tailscale_peer_latency_ms`, `tailscale_peer_loss_pct`, `tailscale_peer_path` | RTT, loss percentage and active `path` with value 1. |

Without IP labels, matching falls back to `source_name` or `node_name`
and `peer_name`. The newest collector time wins per direction. The console
does not run probes. Missing series, unmatched identities or a failed
query can leave values **Not collected**; do not interpret them as zero.

## Upgrade batches

1. Open **Upgrades** and enter `1.1.0` as a sample target. A leading `v`
   before a digit is ignored when comparing versions.
2. Enter `pilot` for `east` and `second` for `west`. Reuse a name to group
   hosts or clear it to exclude one. **Batch unassigned hosts** gives each
   remaining topology member its own numbered batch.
3. Select **Download JSON** to save `hybridscale-upgrade.json`. It records
   the cluster, target, snapshot, fetch and export times, batches, membership
   and last reported versions. Treat this file as private inventory.
4. [Upgrade](packaging.md) the pilot outside the console. Wait for a new
   report, refresh, check the version, audit and traffic, then proceed.
   Progress counts reported matches, even from old reports. Missing versions
   remain unconfirmed. Review assignments marked **Not in topology**.

Only the target and batch choices persist for this cluster in this browser.
There is no shared upgrade queue. Download before leaving if browser storage
is unavailable. Signing out does not clear local plans.

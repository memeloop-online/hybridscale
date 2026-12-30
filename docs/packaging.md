# Hybridscale host package

The host runs one offline `boots` check at a time. Installation never starts
services, changes networking, fetches a release or edits a GitOps template.
Use either systemd or OpenRC to schedule Boots on a host, not both.
Run the commands below as root on the host,
from the reviewed source tree or a verified, extracted release archive.
Both include `packaging/`, `docs/` and `README.md`. Keep the original
archive and checksum for installation.

## Install and enroll

The Linux amd64 archive contains one static musl binary for both glibc and
musl hosts. Alpine does not need a glibc compatibility layer.

The installer needs POSIX `sh`,
`tar` with gzip support, `sha256sum`, `cmp`, `install`, `mktemp`, `readlink`
and `mv -T`. OpenRC also needs `timeout`. On Alpine, the
[v1.0.1 host test](support.md) used `iproute2-minimal` for a JSON-capable
`ip`. The BusyBox applet is insufficient.

```sh
apk add coreutils iproute2-minimal
command -v ip
ip -j -4 route show table all
```

Expect a JSON array. If you see usage text or an unknown `-j` option, check
which `ip` the service finds on `PATH` before running Boots. Keep route
output private. Boots also uses `tailscale`
and IPv4 `iptables`. For apply, pair `iptables-restore` with the same backend
(`nft` or `legacy`) as `iptables` on each host. Do not change the host's
selected backend during installation.

Stage `hybridscale-v1.0.1-linux-amd64.tar.gz` and its `.tar.gz.sha256`
companion from [v1.0.1](https://github.com/memeloop-online/hybridscale/releases/tag/v1.0.1)
in `/srv/releases`.
The installer compares the copied archive to the exact release checksum line
before extracting `hybridscale`. This detects corruption, not substitution
of both files. Authenticate the source of the checksum independently.

Use this block **only for a fresh install**. Replace `east` with the approved
node name and choose `systemd` (default) or `openrc`. For an existing package,
use the upgrade procedure below. A reinstall can retain configuration from
an earlier uninstall; inspect it rather than resetting it.

```sh
(
  set -eC
  INIT=systemd sh packaging/install.sh install v1.0.1 /srv/releases
  /opt/hybridscale-host/current/hybridscale --version
  readlink /opt/hybridscale-host/current

  cd /etc/hybridscale
  umask 077
  for file in host-node host-mode owns-k3s-pod-peer; do
    if [ -e "$file" ] || [ -L "$file" ]; then
      echo "Review existing /etc/hybridscale/$file" >&2
      exit 1
    fi
  done
  printf '%s\n' east >host-node
  printf '%s\n' audit >host-mode
)
```

Expect `hybridscale 1.0.1` and `releases/v1.0.1`. These checks confirm the
selected binary, not enrollment. On `west`, write `west` to `host-node` and
use `--node west` for sync. Do not copy `east`'s ownership marker.

Keep `/etc/hybridscale` and all
control files root-owned and not writable by other users. Follow
[signed delivery](delivery.md) to pin `public.pem` and run `sync` once,
using `/opt/hybridscale-host/current/hybridscale`. Never install the private
signing key. Schedule refresh separately. The service reads only the last
installed `/etc/hybridscale/verified.json` for topology, even after a reboot
or publisher outage. It still needs local Tailscale and kernel observations.

Run `/opt/hybridscale-host/run` manually before scheduling. Missing `host-mode`
means audit. Inspect [audit output](audit.md): drift exits 2, incomplete
observations exit 3. Nonzero status is visible as a failed service check.

## Schedule and transfer ownership

* **systemd:** `systemctl daemon-reload` then
  `systemctl enable --now hybridscale-host.timer`. It runs two minutes after
  boot and five minutes after each completion. Inspect
  `journalctl -u hybridscale-host.service`.
* **OpenRC:** `rc-service hybridscale-host start` runs once.
  `rc-update add hybridscale-host default` schedules it at boot. Use
  `rc-service hybridscale-host restart` for another check, manually or from
  an operator-managed scheduler. Stopping it does not undo rules.

For automatic repair, [preview the tagged rules](source-preservation.md)
using `verified.json`. For a timer-based pilot, keep **sync running** and
retain any guard marker that keeps the legacy NAT writer inactive. Disable
only the previous writer's timer and wait for its service to finish. Pause
the package schedule too. Check that no writer is active before recording
ownership; the package marker does not replace the legacy guard.

Use the enrolled name for the new marker. `set -C` prevents overwriting an
existing marker; `>|` deliberately changes only the mode. If the run fails,
keep scheduling paused and inspect the marker and mode before retrying.

```sh
(
  set -eC
  cd /etc/hybridscale
  umask 077
  node=$(cat host-node)
  test -n "$node"
  printf '%s\n' "$node" >owns-k3s-pod-peer
  printf '%s\n' apply >|host-mode
  /opt/hybridscale-host/run
)
```

Before enabling the package schedule, open fresh connections in both
directions and verify the Pod source address at each receiver. To reverse,
disable that schedule, drain the package service, write `audit` to `host-mode`
and remove **only** `owns-k3s-pod-peer`. Keep sync and the legacy guard in
place, restore the pilot writer's timer and verify traffic. Leave rules intact.

## Upgrade, revert and remove

Run one operation at a time. Pause the host schedule and drain active checks;
keep sync running. Set audit mode before switching. This example upgrades an
existing **v0.6.0** installation to **v1.0.1** using the staged archive above.
Run it from the extracted v1.0.1 directory. For a revert, substitute
`sh packaging/install.sh revert` for the upgrade command.

```sh
printf '%s\n' audit >/etc/hybridscale/host-mode
sh packaging/install.sh upgrade v1.0.1 /srv/releases
bin=/opt/hybridscale-host/current/hybridscale
"$bin" --version
"$bin" boots --node "$(cat /etc/hybridscale/host-node)" \
  --topology /etc/hybridscale/verified.json
```

Under `/opt/hybridscale-host`, `current` points to `releases/vX.Y.Z`.
Upgrade saves the old target as `previous` before switching `current`.
Revert verifies the fallback binary and changes `current` before `previous`.
After interruption, inspect both links and retained releases before retrying;
the two renames are not one transaction. Review the direct audit above
before restoring apply mode. Reconfirm ownership and traffic before resuming.

To remove, return ownership first. On systemd, run
`systemctl disable --now hybridscale-host.timer` and drain the service.
On OpenRC, remove any periodic schedule and boot entry
(`rc-update del hybridscale-host default`), wait for the check to finish,
then run `rc-service hybridscale-host stop` **before** removing the script.
Run `sh packaging/install.sh uninstall`, then `systemctl daemon-reload` on
systemd. A changed file or unexpected package entry blocks removal; inspect
and preserve local changes before restoring the installed files and retrying.
Configuration, keys, the verified store and working rules remain in place.

## Unprivileged fixture

Use a fresh absolute `DESTDIR` for each init system and export it for every
operation. For example, `DESTDIR=$(mktemp -d); export DESTDIR` followed by
`INIT=openrc sh packaging/install.sh install v1.0.1 /path/to/fixtures`.
Inspect `"$DESTDIR/opt/hybridscale-host/current"` and stage configuration
below `"$DESTDIR/etc/hybridscale"`. For argument checks use a synthetic
binary that records its arguments. `DESTDIR` redirects files, **not** kernel
network access; never run a real apply as a fixture.

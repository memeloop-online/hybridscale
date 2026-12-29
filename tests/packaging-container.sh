#!/usr/bin/env bash
# GitHub-hosted runner. Build only the distro environment with network access.
set -euo pipefail
init=$1
stage=$2
version=$3
case $init in
    systemd) command=(/lib/systemd/systemd) ;;
    openrc) command=(sleep infinity) ;;
    *) exit 1 ;;
esac

image="localhost/hybridscale-$init"
sudo podman build --network=host -t "$image" -f - "$(mktemp -d)" <<EOF
FROM docker.io/library/debian:trixie-slim
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends $init diffutils
EOF

# No host mounts, host cgroups, NET_ADMIN or network bridge for the test.
id=$(sudo podman run -d --network=none --cgroupns=private --systemd=always \
    "$image" "${command[@]}")
trap 'sudo podman rm -f "$id"' EXIT
sudo podman cp "$stage" "$id:/fixture"
guest() { sudo podman exec "$id" "$@"; }
if [[ $init == systemd ]]; then
    # A minimal container can have unrelated degraded units.
    guest timeout 45 bash -c '
        until [[ $(systemctl is-system-running) =~ ^(running|degraded)$ ]]; do
            sleep 1
        done'
else
    # Initialize OpenRC's real service state without booting unrelated distro services.
    guest mkdir -p /etc/runlevels/fixture
    guest openrc fixture
fi
if ! guest bash /fixture/packaging.sh "$init" "$version"; then
    if [[ $init == systemd ]]; then
        guest journalctl --no-pager -u hybridscale-host.service
    fi
    exit 1
fi

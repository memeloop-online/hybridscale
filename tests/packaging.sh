#!/usr/bin/env bash
# Only run inside the disposable Podman guest created by packaging-container.sh.
set -euo pipefail
[[ -f /run/.containerenv && $0 == /fixture/packaging.sh ]]
cd /fixture
init=$1
version=$2
base=/opt/hybridscale-host
conf=/etc/hybridscale
name=hybridscale-host
units=/etc/systemd/system
archive=hybridscale-$version-linux-amd64.tar.gz
installer() { sh packaging/install.sh "$@"; }
reject() {
    if "$@"; then
        echo "Unexpected success: $*" >&2
        exit 1
    fi
}

# A distinguishable predecessor also lets us test apply arguments without
# ever sending --apply to the real executable.
cat >hybridscale <<'SH'
#!/bin/sh
set -eu
[ "$*" = "boots --topology /etc/hybridscale/verified.json --node east${6:+ --apply}" ]
printf '%s\n' "${6:-audit}" >/run/predecessor
SH
old=hybridscale-v0.0.1-linux-amd64.tar.gz
tar -czf "$old" hybridscale
sha256sum "$old" >"$old.sha256"

# Feed the candidate a clean one-node audit, offline, with no kernel access.
cat >/usr/local/bin/tailscale <<'SH'
#!/bin/sh
[ "$*" = 'status --json' ] || exit 1
echo candidate >/run/candidate
echo '{"Self":{"TailscaleIPs":["100.64.0.1"]}}'
SH
cat >/usr/local/bin/ip <<'SH'
#!/bin/sh
[ "$*" = '-j -4 route show table all' ] || exit 1
echo '[{"dst":"10.32.1.0/24","dev":"cni0"}]'
SH
cat >/usr/local/bin/iptables <<'SH'
#!/bin/sh
[ "$*" = '-w 5 -t nat -S POSTROUTING' ] || exit 1
echo '-P POSTROUTING ACCEPT'
SH
chmod 755 /usr/local/bin/{tailscale,ip,iptables}

mkdir -m 700 "$conf"
echo east >"$conf/host-node"
echo audit >"$conf/host-mode"
echo east >"$conf/owns-k3s-pod-peer"
echo retained >"$conf/public.pem"
cat >"$conf/verified.json" <<'JSON'
{"cluster":"lab","issued_at":1,"expires_at":2,"topology":{"schema":1,"nodes":[
  {"name":"east","tailnet_ip":"100.64.0.1","pod_cidr":"10.32.1.0/24"}
]}}
JSON
cp -a "$conf" saved

check_service() {
    echo "Checking $init service: $1"
    diff -r saved "$conf"
    rm -f /run/predecessor /run/candidate
    if [[ $init == systemd ]]; then
        systemctl start "$name.service"
    else
        rc-service "$name" start
        rc-service "$name" stop
    fi
    if [[ $1 == "$version" ]]; then
        grep -Fx candidate /run/candidate
        [[ ! -e /run/predecessor ]]
    else
        grep -Fx audit /run/predecessor
        [[ ! -e /run/candidate ]]
    fi
    [[ $(readlink "$base/current") == "releases/$1" ]]
}

INIT=$init sh packaging/install.sh install v0.0.1 .
[[ $(<"$base/init") == "$init" && ! -e /run/predecessor ]]
if [[ $init == systemd ]]; then
    systemctl daemon-reload
    systemctl enable --now "$name.timer"
    systemctl is-enabled "$name.timer"
    systemctl is-active "$name.timer"
    systemctl disable --now "$name.timer"
    systemctl stop "$name.service"
else
    rc-update add "$name" default
    [[ -L /etc/runlevels/default/$name ]]
    rc-update del "$name" default
fi
check_service v0.0.1

echo apply >"$conf/host-mode"
echo west >"$conf/owns-k3s-pod-peer"
reject "$base/run"
echo east >"$conf/owns-k3s-pod-peer"
"$base/run"
grep -Fx -- --apply /run/predecessor
echo audit >"$conf/host-mode"

mkdir corrupt
cp "$archive.sha256" corrupt/
echo corrupt >"corrupt/$archive"
reject installer upgrade "$version" corrupt
[[ ! -L $base/previous && ! -e $base/releases/$version ]]
check_service v0.0.1

installer upgrade "$version" .
[[ $(readlink "$base/previous") == releases/v0.0.1 ]]
"$base/current/hybridscale" --version | grep -Fx "hybridscale ${version#v}"
check_service "$version"
installer revert
[[ $(readlink "$base/previous") == "releases/$version" ]]
check_service v0.0.1

touch "$base/operator-note"
reject installer uninstall
[[ -e $base/operator-note ]]
check_service v0.0.1
rm "$base/operator-note"
installer uninstall
if [[ $init == systemd ]]; then
    systemctl daemon-reload
    [[ ! -e $units/$name.service && ! -e $units/$name.timer ]]
    [[ ! -L $units/timers.target.wants/$name.timer ]]
else
    [[ ! -e /etc/init.d/$name && ! -L /etc/runlevels/default/$name ]]
fi
[[ ! -e $base ]]
diff -r saved "$conf"
echo "$init lifecycle complete; operator configuration retained"

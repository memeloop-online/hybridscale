#!/bin/sh
# Run on a separate schedule, never as a prerequisite for sync or apply.
# sh report.sh https://cluster.example/report [cluster.example:443:192.0.2.1]
# OpenRC: set HYBRIDSCALE_BIN, HYBRIDSCALE_NODE and HYBRIDSCALE_MODE.
set -eu
export LC_ALL=C
conf=${HYBRIDSCALE_DIR:-/etc/hybridscale}
endpoint=${1:-${HYBRIDSCALE_ENDPOINT:-}}
resolve=${2:-${HYBRIDSCALE_RESOLVE:-}}
node=${HYBRIDSCALE_NODE:-$(hostname)}
bin=${HYBRIDSCALE_BIN:-}
mode=${HYBRIDSCALE_MODE:-}
die() { echo "hybridscale report: $*" >&2; exit 1; }

case $endpoint in
    https://*/signed.json) endpoint=${endpoint%/signed.json}/report ;;
    https://*/report) ;;
    *) die 'expected an HTTPS /report or /signed.json URL' ;;
esac

# Read the merged GitOps unit, including version and ownership drop-ins.
# Never evaluate the command line or reuse its arguments for the plan.
result='' ended='' state=''
if [ -z "$bin" ]; then
    props=$(TZ=UTC systemctl show hybridscale-boots.service \
        -p ExecStart -p Result -p ExecMainExitTimestamp -p ActiveState)
    while IFS='=' read -r key value; do
        case $key in
            ExecStart)
                path=${value#*path=}
                bin=${path%% *}
                case $bin in /*/hybridscale) ;; *) die 'unexpected Boots executable' ;; esac
                case " $value " in *' --apply '*) mode=apply ;; *) mode=audit ;; esac ;;
            Result) result=$value ;;
            ExecMainExitTimestamp) ended=$value ;;
            ActiveState) state=$value ;;
        esac
    done <<EOF
$props
EOF
fi
case $mode in audit|apply) ;; *) die 'expected audit or apply mode' ;; esac
version=$("$bin" --version)
version=${version#hybridscale }

# Only simple scalar tokens enter the envelope. All free text, including
# findings and the transaction, stays in the CLI's original serde JSON.
case $node in ''|*[!a-zA-Z0-9._-]*) die 'invalid node name' ;; esac
case $version in ''|*[!a-zA-Z0-9.+-]*) die 'invalid version' ;; esac

# sync replaces the store by rename. Pin one inode for both reads so a
# concurrent refresh cannot give this plan another snapshot's timestamp.
exec 3<"$conf/verified.json"
rc=0
plan=$("$bin" boots --node "$node" --topology /proc/self/fd/3 --plan) || rc=$?
case $rc in 0|2|3) ;; *) die "boots --plan exited $rc" ;; esac
case $plan in '{'*'}') ;; *) die 'missing plan object' ;; esac
# The CLI has decoded this v1 publication. Read only its numeric issued_at.
issued=$(sed -n 's/.*"issued_at"[[:space:]]*:[[:space:]]*\([0-9][0-9]*\).*/\1/p' <&3)
exec 3<&-
case $issued in ''|*[!0-9]*) die 'missing snapshot timestamp' ;; esac

report() {
    printf '{"node":"%s","version":"%s","mode":"%s","snapshot_at":%s,' \
        "$node" "$version" "$mode" "$issued"
    # A default Result=success without a completed run is not evidence.
    if [ "$mode" = apply ] && [ -n "$ended" ] && [ -n "$result" ] &&
        [ "$state" != activating ] && at=$(date -d "$ended" +%s 2>/dev/null); then
        case $at in
            ''|0|*[!0-9]*) ;;
            *)
                ok=false
                if [ "$result" = success ]; then ok=true; fi
                printf '"last_apply_at":%s,"last_apply_ok":%s,' "$at" "$ok" ;;
        esac
    fi
    printf '"plan":%s}\n' "$plan"
}

set --
if [ -n "$resolve" ]; then set -- --resolve "$resolve"; fi
status=$(report | curl -q --noproxy '*' --globoff --proto '=https' \
    --fail --silent --show-error --connect-timeout 5 --max-time 30 \
    --cacert "$conf/ca.pem" --cert "$conf/client.pem" --key "$conf/client.key" \
    "$@" --header 'Content-Type: application/json' --data-binary @- \
    --output /dev/null --write-out '%{http_code}' "$endpoint")
case $status in 2??) ;; *) die "POST returned HTTP $status" ;; esac

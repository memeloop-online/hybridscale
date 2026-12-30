#!/bin/sh
# CI: sh console/report.test.sh. jq is a test oracle, not a host dependency.
set -eu

# The fixtures below run via symlinks in a private PATH. No host service,
# network command or real Hybridscale installation is involved.
case ${0##*/} in
    hostname) echo east; exit ;;
    systemctl)
        [ -z "${HYBRIDSCALE_BIN:-}" ] || exit 1
        [ "$1" = show ] && [ "$2" = hybridscale-boots.service ] || exit 1
        echo "ExecStart={ path=$fixture/1.0.1/hybridscale ; argv[]=$fixture/1.0.1/hybridscale boots --topology /etc/hybridscale/verified.json --node %H $flags ; ignore_errors=no ; }"
        echo "Result=$mock_result"
        echo "ExecMainExitTimestamp=$mock_ended"
        echo "ActiveState=$mock_state"
        exit ;;
    hybridscale)
        if [ "$1" = --version ]; then echo 'hybridscale 1.0.1'; exit; fi
        [ "$#" = 6 ] && [ "$1 $2 $3 $4" = "boots --node $expected --topology" ] &&
            [ "$6" = --plan ] || exit 1
        # Simulate a concurrent sync after the reporter opened the store.
        if [ -f "$fixture/next" ]; then mv "$fixture/next" "$fixture/verified.json"; fi
        grep -q '1704067200' "$5" || exit 1
        cat "$fixture/plan"
        exit "$plan_exit" ;;
    curl)
        printf '%s\n' "$@" >"$fixture/args"
        cat >"$fixture/body"
        printf '%s' "$http"
        exit "$curl_exit" ;;
esac

script=$(dirname "$0")/report.sh
fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
mkdir "$fixture/1.0.1"
cp "$0" "$fixture/mock"
chmod +x "$fixture/mock"
for tool in hostname systemctl 1.0.1/hybridscale curl; do
    ln -s "$fixture/mock" "$fixture/$tool"
done
export fixture PATH="$fixture:$PATH" HYBRIDSCALE_DIR="$fixture"
unset HYBRIDSCALE_BIN HYBRIDSCALE_NODE HYBRIDSCALE_MODE HYBRIDSCALE_RESOLVE
export expected=east flags=--apply mock_result=success mock_state=inactive
export mock_ended='Mon 2024-01-01 00:00:00 UTC' plan_exit=3 http=204 curl_exit=0
endpoint=https://cluster.example/report
resolve=cluster.example:443:192.0.2.1
body=$fixture/body
args=$fixture/args
echo '{"issued_at":1704067200,"expires_at":1704070800}' >"$fixture/verified.json"
echo '{"issued_at":1704067500}' >"$fixture/next"
cat >"$fixture/plan" <<'JSON'
{
  "report": {"node":"east","peers":1,"findings":[
    {"check":"nat","level":"unknown","message":"quoted \"name\"; $HOME\nline 2"}
  ]},
  "transaction": null
}
JSON
sh "$script" https://cluster.example/signed.json "$resolve"
jq -e --slurpfile plan "$fixture/plan" '. == {
    node:"east", version:"1.0.1", mode:"apply", snapshot_at:1704067200,
    last_apply_at:1704067200, last_apply_ok:true, plan:$plan[0]
}' "$body" >/dev/null
for arg in --cacert "$fixture/ca.pem" --cert "$fixture/client.pem" --key "$fixture/client.key" \
    --resolve "$resolve" --data-binary @- 'Content-Type: application/json' "$endpoint"; do
    grep -Fxq -- "$arg" "$args"
done

echo '{"issued_at": 1704067200}' >"$fixture/verified.json"
mock_result=exit-code
mock_state=failed
plan_exit=2
printf '%s\n' '{"report":{"node":"east","peers":1,"findings":[{"level":"drift","check":"nat","message":"missing"}]},"transaction":"*nat\nCOMMIT\n"}' >"$fixture/plan"
sh "$script" "$endpoint"
jq -e --slurpfile plan "$fixture/plan" '.last_apply_ok == false and .plan == $plan[0]' "$body" >/dev/null
no_history() {
    jq -e 'has("last_apply_at") == false and has("last_apply_ok") == false' "$body" >/dev/null
}
flags=
sh "$script" "$endpoint"
no_history
jq -e '.mode == "audit"' "$body" >/dev/null
flags=--apply
mock_ended=
mock_result=success
sh "$script" "$endpoint"
no_history

# Explicit OpenRC configuration must not depend on systemctl or GNU date.
export HYBRIDSCALE_BIN="$fixture/1.0.1/hybridscale" HYBRIDSCALE_MODE=apply
export HYBRIDSCALE_NODE=west HYBRIDSCALE_ENDPOINT="$endpoint"
expected=west
plan_exit=0
echo '{"report":{"node":"west","peers":1,"findings":[]},"transaction":null}' >"$fixture/plan"
sh "$script"
no_history
jq -e '.node == "west" and .plan.report.node == "west" and .mode == "apply"' "$body" >/dev/null
if grep -Fxq -- --resolve "$args"; then exit 1; fi

reject() {
    if sh "$script"; then echo 'Expected report failure' >&2; exit 1; fi
}
http=302
reject
http=200
curl_exit=28
reject
curl_exit=0
rm "$body"
plan_exit=1
reject
plan_exit=0
HYBRIDSCALE_NODE='west","mode":"audit'
reject
[ ! -e "$body" ]
echo 'Host report checks passed'

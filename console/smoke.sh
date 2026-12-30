#!/bin/sh
# CI only: run in a disposable container with just the loopback interface.
set -eu
mkdir /client /tls
openssl req -newkey rsa:2048 -x509 -nodes -days 1 -subj /CN=localhost \
  -keyout /tls/tls.key -out /tls/tls.crt
cp /tls/tls.crt /client/ca.pem
cp /tls/tls.crt /client/client.pem
cp /tls/tls.key /client/client.key
openssl genpkey -algorithm ED25519 | openssl pkey -pubout -out /client/public.pem
HYBRIDSCALE_BUNDLE=https://127.0.0.1:1443/signed.json HYBRIDSCALE_CLUSTER=demo \
  node --experimental-strip-types server.ts &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
curl --retry 5 --retry-connrefused --fail -sS http://127.0.0.1:8080/ -o /tmp/index.html
grep -q 'Hybridscale' /tmp/index.html
test "$(curl -sS -o /dev/null -w '%{http_code}' http://127.0.0.1:8080/api/status)" = 503
if curl --cacert /tls/tls.crt -sS -X POST https://localhost:8443/report; then
  echo 'Anonymous TLS request unexpectedly accepted' >&2
  exit 1
fi
test "$(curl -sS --cacert /tls/tls.crt --key /client/client.key --cert /client/client.pem \
  -d '{}' -o /dev/null -w '%{http_code}' https://localhost:8443/report)" = 503

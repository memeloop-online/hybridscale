#!/bin/sh
set -eu

tar -xzf /release.tar.gz hybridscale examples/policy.json
version=$(./hybridscale --version)
echo "$version"
test "$version" = "hybridscale ${1#v}"

cat >nodes.json <<'JSON'
{"kind":"NodeList","items":[
  {"metadata":{"name":"east"},"spec":{"podCIDR":"10.32.1.0/24"}},
  {"metadata":{"name":"west"},"spec":{"podCIDR":"10.32.2.0/24"}}
]}
JSON
./hybridscale hat --inventory nodes.json --policy examples/policy.json >topology.json
grep -F '10.32.2.0/24' topology.json

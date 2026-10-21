#!/usr/bin/env bash
# Fail if the source tree contains a forbidden host or a region check.
set -euo pipefail

cd "$(dirname "$0")/.."

pattern='an external service2\.bangbang93\.com'
pattern+='|mod\.an external service\.top'
pattern+='|mirrors\.cloud\.tencent\.com'
pattern+='|an external service\.8mi\.tech'
pattern+='|an external service\.glavo\.site'
pattern+='|an external service\.github\.io'
pattern+='|an external service\.cn'
pattern+='|an external service\.glavo\.site'
pattern+='|ipwho\.is'
pattern+='|the local zone'
pattern+='|the region lookup'
pattern+='|country_code'

status=0
for dir in crates apps ui; do
    [ -d "$dir" ] || continue
    if grep -RInE "$pattern" "$dir"; then
        status=1
    fi
done

if [ "$status" -ne 0 ]; then
    echo "forbidden endpoint or region check found" >&2
    exit 1
fi

echo "endpoint check passed"

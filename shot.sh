#!/bin/bash
# shot.sh <outfile> [env assignments...]: one screenshot run, stopped as soon as
# its PNG is complete. Usage: ./shot.sh /tmp/x.png SALADIN_ZOOM=6 SALADIN_PRESET=3
# Each run writes to its own temporary directory, so runs may overlap.
set -u
out="$(realpath -m "$1")"; shift
cd "$(dirname "$0")"
bin="${SALADIN_BIN:-${CARGO_TARGET_DIR:-target}/debug/saladin-client}"
if [ ! -x "$bin" ]; then
  echo "FAILED - build saladin-client before capturing: $bin"
  exit 1
fi
work="$(mktemp -d)"
log="$out.log"
mkdir -p "$(dirname "$out")"
rm -f "$out"
png="$work/shot.png"
capture_lib_path="$(dirname "$bin")/deps:$(rustc --print target-libdir)${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
capture=(SALADIN_CAPTURE=1)
[ "${SALADIN_NATIVE:-0}" = 1 ] && capture=(-u SALADIN_CAPTURE)
env "${capture[@]}" LD_LIBRARY_PATH="$capture_lib_path" SALADIN_AUTO=1 SALADIN_SHOT_PATH="$png" "$@" \
  "$bin" >"$log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null; rm -rf "$work"' EXIT

complete() { [ -s "$png" ] && [ "$(tail -c 8 "$png" | od -An -tx1 | tr -d " \n")" = "49454e44ae426082" ]; }
deadline=$((SECONDS + ${SALADIN_SHOT_TIMEOUT:-45}))
until complete; do
  if ! kill -0 "$pid" 2>/dev/null || [ "$SECONDS" -ge "$deadline" ]; then
    complete && break
    echo "FAILED - no screenshot produced; log tail:"
    tail -5 "$log"
    exit 1
  fi
  sleep 0.1
done
if rg -n ' ERROR |panicked at' "$log"; then
  echo "FAILED - renderer errors; inspect $log"
  exit 1
fi
cp "$png" "$out"
echo "saved $out"

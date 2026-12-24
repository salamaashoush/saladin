#!/bin/bash
# shot.sh <outfile> [env assignments...]  — serialized screenshot run with
# stale-file protection. Usage: ./shot.sh /tmp/x.png SALADIN_ZOOM=6 SALADIN_PRESET=3
set -u
out="$1"; shift
cd "$(dirname "$0")"
bin="${SALADIN_BIN:-${CARGO_TARGET_DIR:-target}/debug/saladin-client}"
if [ ! -x "$bin" ]; then
  echo "FAILED - build saladin-client before capturing: $bin"
  exit 1
fi
rm -f /tmp/saladin_shot.png
capture_lib_path="$(dirname "$bin")/deps:$(rustc --print target-libdir)${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
if [ "${SALADIN_NATIVE:-0}" = 1 ]; then
  env -u SALADIN_CAPTURE LD_LIBRARY_PATH="$capture_lib_path" SALADIN_AUTO=1 "$@" timeout 30 "$bin" >/tmp/shot_run.log 2>&1
else
  env LD_LIBRARY_PATH="$capture_lib_path" SALADIN_AUTO=1 SALADIN_CAPTURE=1 "$@" timeout 30 "$bin" >/tmp/shot_run.log 2>&1
fi
if [ ! -f /tmp/saladin_shot.png ]; then
  echo "FAILED — no screenshot produced; log tail:"
  tail -5 /tmp/shot_run.log
  exit 1
fi
if rg -n ' ERROR |panicked at' /tmp/shot_run.log; then
  echo "FAILED - renderer errors; inspect /tmp/shot_run.log"
  exit 1
fi
cp /tmp/saladin_shot.png "$out"
echo "saved $out"

#!/usr/bin/env python3
import argparse
import json
import os
from pathlib import Path
import platform
import shlex
import statistics
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent
COMPILER = Path(os.environ.get("TSLLVM", ROOT.parent / "tsllvm/target/release/tsllvm"))
TARGET_CPU = "x86-64-v2" if platform.machine() in ("x86_64", "AMD64") else "generic"


def run(args, out, name, env=None):
    result = subprocess.run([str(arg) for arg in args], cwd=ROOT, env=env,
                            capture_output=True, text=True)
    (out / f"{name}.stdout").write_text(result.stdout)
    (out / f"{name}.stderr").write_text(result.stderr)
    if result.returncode:
        raise RuntimeError(f"{name} exited {result.returncode}:\n{result.stderr}\n{result.stdout}")
    return result.stdout


def same(expected, actual, name):
    if expected != actual:
        for line, (a, b) in enumerate(zip(expected.splitlines(), actual.splitlines()), 1):
            if a != b:
                raise AssertionError(f"{name}, line {line}: expected {a!r}, got {b!r}")
        raise AssertionError(f"{name}: output lengths differ")


def rust_benchmark(out, example, cpu):
    env = dict(os.environ)
    encoded = env.get("CARGO_ENCODED_RUSTFLAGS")
    flags = encoded.split("\x1f") if encoded else shlex.split(env.get("RUSTFLAGS", ""))
    flags.append(f"-Ctarget-cpu={cpu}")
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    env["CARGO_PROFILE_RELEASE_LTO"] = "fat"
    target = ROOT / "target/ts/rust"
    run(["cargo", "build", "--release", "-p", "saladin-sim", "--example", example,
         "--target-dir", target], out, "build-rust", env)
    return target / "release/examples" / example


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--correctness-only", action="store_true")
    parser.add_argument("--iterations", type=int, default=1000000)
    parser.add_argument("--samples", type=int, default=9)
    parser.add_argument("--cpu", type=int)
    parser.add_argument("--target-cpu", default=TARGET_CPU)
    args = parser.parse_args()
    if args.iterations < 1 or args.samples < 3:
        parser.error("iterations must be positive and samples at least three")
    if args.cpu is not None:
        os.sched_setaffinity(0, {args.cpu})
    base = ROOT / "target/ts"
    base.mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="ready-", dir=base))
    print(f"Artifacts: {out}", flush=True)
    tsc = ROOT.parent / "tsllvm/node_modules/typescript/bin/tsc"
    run(["node", tsc, "--strict", "--noUncheckedIndexedAccess", "--target", "es2022",
         "--module", "commonjs", "--outDir", out / "js",
         "ts/tests/oracle.ts", "ts/tests/ecs.ts"], out, "tsc")
    expected = run(["cargo", "run", "--quiet", "-p", "saladin-sim", "--example", "ts_oracle"], out, "rust-oracle")
    browser_env = dict(os.environ, TSLLVM_HEADLESS="1")
    for name in ["oracle", "ecs"]:
        js = run(["node", out / f"js/tests/{name}.js"], out, f"node-{name}")
        if name == "oracle":
            same(expected, js, "Rust / TypeScript")
        for target, flags in [("native", []), ("browser", ["--target", "wasm32-browser"])]:
            actual = run([COMPILER, "run", "--release", *flags, f"ts/tests/{name}.ts"],
                         out, f"{target}-{name}", browser_env)
            same(js, actual, f"{target} / Node {name}")
        print(f"{name}: Node, native and browser agree", flush=True)
    run(["cargo", "test", "-p", "saladin-sim"], out, "rust-tests")
    if args.correctness_only:
        print("Correctness passed; performance acceptance was not run.")
        return
    native = out / "fixed"
    run([COMPILER, "build", "--release", "--target-cpu", args.target_cpu,
         "ts/bench/fixed.ts", "-o", native], out, "build-fixed")
    engines = {"rust": rust_benchmark(out, "ts_fixed_bench", args.target_cpu), "tsllvm": native}
    times = {name: [] for name in engines}
    checksum = None
    for sample in range(args.samples + 2):
        order = list(engines) if sample % 2 == 0 else list(reversed(engines))
        for name in order:
            result = run([engines[name], args.iterations], out, f"fixed-{name}-{sample}").split()
            if len(result) != 5 or result[0] != "fixed" or result[4] != "ms":
                raise AssertionError(f"Invalid benchmark output: {result}")
            if checksum is None:
                checksum = result[:3]
            if result[:3] != checksum:
                raise AssertionError(f"Benchmark results differ: {result[:3]} != {checksum}")
            if sample >= 2:
                times[name].append(float(result[3]))
    medians = {name: statistics.median(values) for name, values in times.items()}
    ratio = medians["tsllvm"] / medians["rust"]
    report = {"target_cpu": args.target_cpu, "lto": "fat", "iterations": args.iterations, "samples_ms": times, "median_ms": medians,
              "tsllvm_over_rust": ratio, "checksum": checksum, "accepted": ratio <= 1}
    (out / "performance.json").write_text(json.dumps(report, indent=2) + "\n")
    print(f"Fixed arithmetic median: Rust {medians['rust']:.3f} ms, tsllvm {medians['tsllvm']:.3f} ms ({ratio:.2f}x)", flush=True)
    if ratio > 1:
        raise RuntimeError("Performance acceptance failed: tsllvm is slower than Rust")
    print("Implemented arithmetic and storage gates passed. Full-game parity remains unverified.")


if __name__ == "__main__":
    main()

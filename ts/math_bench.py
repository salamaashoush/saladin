#!/usr/bin/env python3
import argparse
import json
import os
from pathlib import Path
import statistics
import tempfile

from ready import COMPILER, ROOT, TARGET_CPU, run, rust_benchmark


CASES = ["multiply", "divide", "sqrt", "vectors", "rng", "hash"]
OPERATORS = ["u64_add", "u64_sub", "u64_mul", "u64_div", "u64_rem", "i64_div", "i64_rem",
             "u64_bitwise", "u64_shl", "u64_shr", "i64_shr", "u64_cmp"]
NUMBERS = ["i32_imul", "i32_div", "i32_rem", "f64_add", "f64_mul", "f64_div", "f64_rem",
           "f64_sqrt", "f64_round", "f64_minmax"]
SUITES = {"math": ("math", "ts_math_bench", CASES),
          "operators": ("operators", "ts_operators_bench", OPERATORS),
          "numbers": ("numbers", "ts_numbers_bench", NUMBERS)}


def result(output, case, count):
    fields = output.split()
    if len(fields) != 6 or fields[:3] != ["math", case, str(count)] or fields[5] != "ms":
        raise AssertionError(f"Invalid benchmark output: {output}")
    return fields[3], float(fields[4])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--iterations", type=int, default=100000)
    parser.add_argument("--samples", type=int, default=9)
    parser.add_argument("--cpu", type=int)
    parser.add_argument("--target-cpu", default=TARGET_CPU)
    parser.add_argument("--suite", choices=SUITES, default="math")
    parser.add_argument("--cases", nargs="+", choices=CASES + OPERATORS + NUMBERS)
    parser.add_argument("--correctness-only", action="store_true")
    args = parser.parse_args()
    if args.iterations < 1 or args.samples < 3:
        parser.error("iterations must be positive and samples at least three")
    source, example, cases = SUITES[args.suite]
    args.cases = args.cases or cases
    if any(case not in cases for case in args.cases):
        parser.error("cases must belong to the selected suite")
    entry = f"ts/bench/{source}.ts"
    base = ROOT / "target/ts"
    base.mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix=f"{args.suite}-", dir=base))
    print(f"Artifacts: {out}", flush=True)
    node_modules = ROOT.parent / "tsllvm/node_modules"
    run(["node", node_modules / "typescript/bin/tsc", "--strict", "--noUncheckedIndexedAccess",
         "--target", "es2022", "--module", "commonjs", "--types", "node",
         "--typeRoots", node_modules / "@types", "--outDir", out / "js", entry], out, "tsc")
    native = out / "math"
    run([COMPILER, "build", "--release", "--target-cpu", args.target_cpu,
         entry, "-o", native], out, "build-native")
    rust = rust_benchmark(out, example, args.target_cpu)
    env = dict(os.environ, TSLLVM_HEADLESS="1")
    for case in args.cases:
        count = 1000
        oracle, _ = result(run([rust, case, count], out, f"oracle-{case}"), case, count)
        for target, command in [
            ("node", ["node", out / f"js/bench/{source}.js"]),
            ("native", [native]),
            ("browser", [COMPILER, "run", "--release", "--target", "wasm32-browser", entry]),
        ]:
            actual, _ = result(run([*command, case, count], out, f"{target}-{case}", env), case, count)
            if actual != oracle:
                raise AssertionError(f"{case}: {target} checksum {actual}, Rust {oracle}")
        print(f"{case}: Rust, Node, native and browser agree", flush=True)
    if args.correctness_only:
        print("Correctness passed; performance acceptance was not run.")
        return
    if args.cpu is not None:
        os.sched_setaffinity(0, {args.cpu})
    report = {}
    engines = {"rust": rust, "tsllvm": native}
    for case in args.cases:
        times = {key: [] for key in engines}
        checksum = None
        for sample in range(args.samples + 2):
            order = list(engines) if sample % 2 == 0 else list(reversed(engines))
            for engine in order:
                actual, elapsed = result(run([engines[engine], case, args.iterations], out,
                                             f"{case}-{engine}-{sample}"), case, args.iterations)
                if checksum is None:
                    checksum = actual
                if actual != checksum:
                    raise AssertionError(f"{case}: {engine} checksum {actual}, expected {checksum}")
                if sample >= 2:
                    times[engine].append(elapsed)
        medians = {key: statistics.median(values) for key, values in times.items()}
        ratio = medians["tsllvm"] / medians["rust"]
        report[case] = {"target_cpu": args.target_cpu, "lto": "fat", "iterations": args.iterations, "samples_ms": times, "median_ms": medians,
                        "tsllvm_over_rust": ratio, "checksum": checksum, "accepted": ratio <= 1}
        (out / "performance.json").write_text(json.dumps(report, indent=2) + "\n")
        print(f"{case}: Rust {medians['rust']:.3f} ms, tsllvm {medians['tsllvm']:.3f} ms ({ratio:.2f}x)", flush=True)
    if not all(value["accepted"] for value in report.values()):
        raise RuntimeError("Performance acceptance failed: tsllvm is slower than Rust")


if __name__ == "__main__":
    main()

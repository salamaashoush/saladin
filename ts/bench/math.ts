import { add, div, Fnv1a, integer, mul, sqrt, stepToward, V2 } from "../sim/math";
import { Rng } from "../sim/rng";

function multiply(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) sum = add(sum, mul(rng.nextFx(), rng.nextFx()));
  return BigInt.asUintN(64, sum);
}

function divide(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) {
    const a = integer(rng.range(1, 1000));
    const b = add(integer(rng.range(1, 99)), rng.nextFx());
    sum = add(sum, div(a, b));
  }
  return BigInt.asUintN(64, sum);
}

function roots(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) sum = add(sum, sqrt(add(integer(rng.range(1, 1000000)), rng.nextFx())));
  return BigInt.asUintN(64, sum);
}

function vectors(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  const step = 3221225472n;
  const eps = 214748364n;
  for (let i = 0; i < count; i++) {
    const pos = new V2(integer(rng.range(0, 383)), integer(rng.range(0, 383)));
    const target = new V2(integer(rng.range(0, 383)), integer(rng.range(0, 383)));
    const moved = stepToward(pos, target, step, eps);
    sum = add(sum, add(moved.pos.x, moved.pos.y));
  }
  return BigInt.asUintN(64, sum);
}

function random(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0;
  for (let i = 0; i < count; i++) sum = (sum + rng.nextU32()) >>> 0;
  return BigInt(sum);
}

function hashes(count: number): bigint {
  const rng = new Rng(4);
  const hash = new Fnv1a();
  for (let i = 0; i < count; i++) hash.writeU64((BigInt(rng.nextU32()) << 32n) | BigInt(rng.nextU32()));
  return hash.value;
}

const mode = process.argv[2] ?? "multiply";
const count = Number(process.argv[3] ?? "100000");
const start = performance.now();
let result = 0n;
if (mode === "multiply") result = multiply(count);
else if (mode === "divide") result = divide(count);
else if (mode === "sqrt") result = roots(count);
else if (mode === "vectors") result = vectors(count);
else if (mode === "rng") result = random(count);
else if (mode === "hash") result = hashes(count);
else throw new Error("Unknown math benchmark");
const elapsed = performance.now() - start;
console.log(`math ${mode} ${count} ${result} ${elapsed.toFixed(3)} ms`);

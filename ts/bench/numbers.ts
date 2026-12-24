import { Rng } from "../sim/rng";

function imul(count: number): number {
  const rng = new Rng(4);
  let sum = 0;
  for (let i = 0; i < count; i++) sum = (sum + Math.imul(rng.nextU32(), rng.nextU32())) >>> 0;
  return sum;
}

function integerDivision(count: number): number {
  const rng = new Rng(4);
  let sum = 0;
  for (let i = 0; i < count; i++) {
    const a = rng.nextU32() | 0, b = rng.nextU32() | 1;
    sum = (sum + (Math.trunc(a / b) | 0)) >>> 0;
  }
  return sum;
}

function integerRemainder(count: number): number {
  const rng = new Rng(4);
  let sum = 0;
  for (let i = 0; i < count; i++) {
    const a = rng.nextU32() | 0, b = rng.nextU32() | 1;
    sum = (sum + (a % b | 0)) >>> 0;
  }
  return sum;
}

function addition(count: number): number {
  const rng = new Rng(4);
  let sum = 0;
  for (let i = 0; i < count; i++) {
    const a = (rng.nextU32() + 1) / 4096, b = (rng.nextU32() + 1) / 8192;
    sum += a + b;
  }
  return sum;
}

function multiplication(count: number): number {
  const rng = new Rng(4);
  let sum = 0;
  for (let i = 0; i < count; i++) {
    const a = (rng.nextU32() + 1) / 4096, b = (rng.nextU32() + 1) / 8192;
    sum += a * b;
  }
  return sum;
}

function division(count: number): number {
  const rng = new Rng(4);
  let sum = 0;
  for (let i = 0; i < count; i++) {
    const a = (rng.nextU32() + 1) / 4096, b = (rng.nextU32() + 1) / 8192;
    sum += a / b;
  }
  return sum;
}

function remainder(count: number): number {
  const rng = new Rng(4);
  let sum = 0;
  for (let i = 0; i < count; i++) {
    const a = (rng.nextU32() + 1) / 4096, b = (rng.nextU32() + 1) / 8192;
    sum += a % b;
  }
  return sum;
}

function roots(count: number): number {
  const rng = new Rng(4);
  let sum = 0;
  for (let i = 0; i < count; i++) {
    const a = (rng.nextU32() + 1) / 4096, b = (rng.nextU32() + 1) / 8192;
    sum += Math.sqrt(a + b);
  }
  return sum;
}

function rounding(count: number): number {
  const rng = new Rng(4);
  let sum = 0;
  for (let i = 0; i < count; i++) {
    const a = (rng.nextU32() + 1) / 4096, b = (rng.nextU32() + 1) / 8192;
    sum += Math.round(a - b);
  }
  return sum;
}

function minmax(count: number): number {
  const rng = new Rng(4);
  let sum = 0;
  for (let i = 0; i < count; i++) {
    const a = (rng.nextU32() + 1) / 4096, b = (rng.nextU32() + 1) / 8192;
    sum += Math.max(a - b, Math.min(a, b));
  }
  return sum;
}

const mode = process.argv[2] ?? "i32_imul";
const count = Number(process.argv[3] ?? "100000");
const start = performance.now();
let result = 0;
if (mode === "i32_imul") result = imul(count);
else if (mode === "i32_div") result = integerDivision(count);
else if (mode === "i32_rem") result = integerRemainder(count);
else if (mode === "f64_add") result = addition(count);
else if (mode === "f64_mul") result = multiplication(count);
else if (mode === "f64_div") result = division(count);
else if (mode === "f64_rem") result = remainder(count);
else if (mode === "f64_sqrt") result = roots(count);
else if (mode === "f64_round") result = rounding(count);
else if (mode === "f64_minmax") result = minmax(count);
else throw new Error("Unknown number benchmark");
const elapsed = performance.now() - start;
const bits = new DataView(new ArrayBuffer(8));
bits.setFloat64(0, result, true);
console.log(`math ${mode} ${count} ${bits.getBigUint64(0, true)} ${elapsed.toFixed(3)} ms`);

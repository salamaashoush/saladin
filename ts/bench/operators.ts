import { Rng } from "../sim/rng";

function word(rng: Rng): bigint {
  return BigInt.asUintN(64, (BigInt(rng.nextU32()) << 32n) | BigInt(rng.nextU32()));
}

function addition(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) {
    const a = word(rng), b = word(rng);
    sum = BigInt.asUintN(64, sum + BigInt.asUintN(64, a + b));
  }
  return sum;
}

function subtraction(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) {
    const a = word(rng), b = word(rng);
    sum = BigInt.asUintN(64, sum + BigInt.asUintN(64, a - b));
  }
  return sum;
}

function multiplication(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) {
    const a = word(rng), b = word(rng);
    sum = BigInt.asUintN(64, sum + BigInt.asUintN(64, a * b));
  }
  return sum;
}

function division(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) {
    const a = word(rng), b = word(rng);
    sum = BigInt.asUintN(64, sum + a / (b | 1n));
  }
  return sum;
}

function remainder(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) {
    const a = word(rng), b = word(rng);
    sum = BigInt.asUintN(64, sum + a % (b | 1n));
  }
  return sum;
}

function signedDivision(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) {
    const a = word(rng), b = word(rng);
    sum = BigInt.asUintN(64, sum + BigInt.asIntN(64, a) / BigInt.asIntN(64, b | 1n));
  }
  return sum;
}

function signedRemainder(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) {
    const a = word(rng), b = word(rng);
    sum = BigInt.asUintN(64, sum + BigInt.asIntN(64, a) % BigInt.asIntN(64, b | 1n));
  }
  return sum;
}

function bitwise(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) {
    const a = word(rng), b = word(rng);
    sum = BigInt.asUintN(64, sum + ((a & 0x5555555555555555n) | (b & 0xaaaaaaaaaaaaaaaan)));
  }
  return sum;
}

function leftShift(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) {
    const a = word(rng), b = word(rng);
    sum = BigInt.asUintN(64, sum + BigInt.asUintN(64, a << (b & 63n)));
  }
  return sum;
}

function rightShift(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) {
    const a = word(rng), b = word(rng);
    sum = BigInt.asUintN(64, sum + (a >> (b & 63n)));
  }
  return sum;
}

function signedShift(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) {
    const a = word(rng), b = word(rng);
    sum = BigInt.asUintN(64, sum + (BigInt.asIntN(64, a) >> (b & 63n)));
  }
  return sum;
}

function comparison(count: number): bigint {
  const rng = new Rng(4);
  let sum = 0n;
  for (let i = 0; i < count; i++) {
    const a = word(rng), b = word(rng);
    sum = BigInt.asUintN(64, sum + (a < b ? 1n : 0n));
  }
  return sum;
}

const mode = process.argv[2] ?? "u64_add";
const count = Number(process.argv[3] ?? "100000");
const start = performance.now();
let result = 0n;
if (mode === "u64_add") result = addition(count);
else if (mode === "u64_sub") result = subtraction(count);
else if (mode === "u64_mul") result = multiplication(count);
else if (mode === "u64_div") result = division(count);
else if (mode === "u64_rem") result = remainder(count);
else if (mode === "i64_div") result = signedDivision(count);
else if (mode === "i64_rem") result = signedRemainder(count);
else if (mode === "u64_bitwise") result = bitwise(count);
else if (mode === "u64_shl") result = leftShift(count);
else if (mode === "u64_shr") result = rightShift(count);
else if (mode === "i64_shr") result = signedShift(count);
else if (mode === "u64_cmp") result = comparison(count);
else throw new Error("Unknown operator benchmark");
const elapsed = performance.now() - start;
console.log(`math ${mode} ${count} ${result} ${elapsed.toFixed(3)} ms`);

import { integerSqrt } from "@tsllvm/math";

export type Fx = bigint;

export const ZERO: Fx = 0n;
export const ONE: Fx = 4294967296n;

export function integer(value: number): Fx {
  return BigInt.asIntN(64, BigInt(value) << 32n);
}

export function add(a: Fx, b: Fx): Fx {
  return BigInt.asIntN(64, a + b);
}

export function sub(a: Fx, b: Fx): Fx {
  return BigInt.asIntN(64, a - b);
}

export function mul(a: Fx, b: Fx): Fx {
  return BigInt.asIntN(64, (a * b) >> 32n);
}

export function div(a: Fx, b: Fx): Fx {
  return BigInt.asIntN(64, (a << 32n) / b);
}

export function floor(value: Fx): number {
  return Number(value >> 32n);
}

export function ceil(value: Fx): number {
  return Number((value + ONE - 1n) >> 32n);
}

export function round(value: Fx): number {
  return value < ZERO
    ? -Number((-value + (ONE >> 1n)) >> 32n)
    : Number((value + (ONE >> 1n)) >> 32n);
}

export function min(a: Fx, b: Fx): Fx { return a < b ? a : b; }
export function max(a: Fx, b: Fx): Fx { return a > b ? a : b; }
export function clamp(value: Fx, lo: Fx, hi: Fx): Fx {
  return min(max(value, lo), hi);
}

export function sqrt(value: Fx): Fx {
  if (value <= ZERO) return ZERO;
  return integerSqrt(value << 32n);
}

export class V2 {
  constructor(readonly x: Fx, readonly y: Fx) {}
  add(other: V2): V2 { return new V2(add(this.x, other.x), add(this.y, other.y)); }
  sub(other: V2): V2 { return new V2(sub(this.x, other.x), sub(this.y, other.y)); }
  scale(s: Fx): V2 { return new V2(mul(this.x, s), mul(this.y, s)); }
  len2(): Fx { return add(mul(this.x, this.x), mul(this.y, this.y)); }
  len(): Fx { return sqrt(this.len2()); }
}

export function dist2(a: V2, b: V2): Fx { return a.sub(b).len2(); }
export function dist(a: V2, b: V2): Fx { return sqrt(dist2(a, b)); }

export class StepResult {
  constructor(readonly pos: V2, readonly arrived: boolean) {}
}

export function stepToward(pos: V2, target: V2, step: Fx, eps: Fx): StepResult {
  const d2 = dist2(pos, target);
  if (d2 <= mul(step, step) || d2 < mul(eps, eps)) return new StepResult(target, true);
  const d = sqrt(d2);
  const delta = target.sub(pos);
  return new StepResult(new V2(
    add(pos.x, div(mul(delta.x, step), d)),
    add(pos.y, div(mul(delta.y, step), d)),
  ), false);
}

export class Fnv1a {
  value = 0xcbf29ce484222325n;
  writeU64(value: bigint): void {
    for (let i = 0n; i < 64n; i += 8n) {
      this.value = BigInt.asUintN(64, (this.value ^ ((value >> i) & 255n)) * 0x100000001b3n);
    }
  }
  writeV2(value: V2): void {
    this.writeU64(value.x);
    this.writeU64(value.y);
  }
}

import type { Fx } from "./math";

export class Rng {
  private a: number;
  constructor(seed: number) { this.a = seed >>> 0; }
  nextU32(): number {
    this.a = (this.a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(this.a ^ (this.a >>> 15), 1 | this.a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return (t ^ (t >>> 14)) >>> 0;
  }
  nextFx(): Fx { return BigInt(this.nextU32()); }
  range(lo: number, hi: number): number {
    return hi <= lo ? lo : lo + this.nextU32() % (hi - lo + 1);
  }
}

export function hash2U32(x: number, y: number, seed: number): number {
  let h = (Math.imul(x, 374761393) + Math.imul(y, 668265263) + Math.imul(seed, 2246822519)) >>> 0;
  h ^= h >>> 13;
  h = Math.imul(h, 1274126177);
  return (h ^ (h >>> 16)) >>> 0;
}

export function hash2(x: number, y: number, seed: number): Fx {
  return BigInt(hash2U32(x, y, seed));
}

export function mixSeed(seed: number, salt: number): number {
  let h = seed ^ Math.imul(salt, 0x9e3779b1);
  h = Math.imul(h ^ (h >>> 16), 0x85ebca6b);
  h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
  return (h ^ (h >>> 16)) >>> 0;
}

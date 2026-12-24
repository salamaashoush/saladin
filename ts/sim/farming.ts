import { type Fx, ONE, ZERO, integer, sub, mul, div, floor, round, clamp } from "./math";

export const FARM_MIN_FERTILITY: Fx = 944892805n;
export const FARM_SOIL_RICH: Fx = 2576980378n;
export const FARM_CAP_MIN = 70;
export const FARM_CAP_MAX = 190;
export const FARM_REGEN_IDLE = 1;
export const FARM_SOW_DIVISOR = 4;
export const FARM_LODGE_DIVISOR = 50;
export const FARM_RIPE_GRACE = 30;
const BUILDER_RATE = [0, 100, 175, 235, 285, 325, 355, 375, 385];

export function workStep(hands: number, dt: Fx, buildTime: Fx): Fx {
  if (buildTime <= ZERO) return ONE;
  const count = Math.min(Math.max(hands, 0), 8);
  const rate = div(integer(BUILDER_RATE[count]!), integer(100));
  return div(mul(rate, dt), buildTime);
}

export function fieldCap(soil: Fx): number {
  const t = clamp(div(sub(soil, FARM_MIN_FERTILITY), sub(FARM_SOIL_RICH, FARM_MIN_FERTILITY)), ZERO, ONE);
  return FARM_CAP_MIN + round(mul(t, integer(FARM_CAP_MAX - FARM_CAP_MIN)));
}

export function fieldGrowth(hands: number, cap: number, aura: number): number {
  const labour = floor(mul(integer(Math.max(cap, 0)), workStep(hands, integer(2), integer(60))));
  return Math.max(1, FARM_REGEN_IDLE + labour + Math.max(aura, 0));
}

export function harvestStanding(remaining: number, cap: number): boolean {
  return remaining * 2 >= Math.max(cap, 1);
}

export function lodgeLoss(cap: number): number {
  return Math.max(1, Number(BigInt(Math.max(cap, 0) + FARM_LODGE_DIVISOR - 1) / BigInt(FARM_LODGE_DIVISOR)));
}

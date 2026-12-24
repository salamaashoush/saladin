import { type Fx, ONE, ZERO, integer, add, sub, mul, div, min, max, clamp, ceil, round } from "./math";

export const SUPPLY_RADIUS = integer(34);
export const SUPPLY_SPAN = integer(34);
export const MAX_STRAIN = integer(3);
export const FIELD_RATION: Fx = 429496730n;
export const DESERT_RATION: Fx = 3650722202n;
export const DESERT_GRIT: Fx = 1503238554n;
export const STARVE_GRACE_TICKS = 5;
export const FAMINE_RATION: Fx = 2147483648n;
export const CAMPAIGN_TICKS = 90;
const ROUT_THRESHOLD: Fx = 1073741824n;

export function strain(distance: Fx): Fx {
  return clamp(div(sub(distance, SUPPLY_RADIUS), SUPPLY_SPAN), ZERO, MAX_STRAIN);
}
export function supplyBill(totalStrain: Fx): Fx { return mul(FIELD_RATION, max(totalStrain, ZERO)); }
export function ration(food: number, bill: Fx): Fx {
  return bill <= ZERO ? ONE : min(div(integer(Math.max(food, 0)), bill), ONE);
}
export function moraleCeiling(r: Fx): Fx {
  return add(ROUT_THRESHOLD, mul(sub(ONE, ROUT_THRESHOLD), clamp(r, ZERO, ONE)));
}
export function fatigueTicks(r: Fx): number {
  return round(mul(integer(3), max(sub(ONE, r), ZERO)));
}
export function forageYield(remaining: number): number { return Math.min(Math.max(remaining, 0), 3); }
export function deserts(morale: Fx, resolve: Fx, r: Fx): boolean {
  if (r >= DESERT_RATION) return false;
  return mul(max(morale, ZERO), max(resolve, FIELD_RATION)) < mul(DESERT_GRIT, sub(ONE, r));
}
export function campaignReserve(soldiers: number): number {
  return soldiers <= 0 ? 0 : round(mul(supplyBill(mul(MAX_STRAIN, integer(soldiers))), integer(CAMPAIGN_TICKS)));
}
export class SupplyResult {
  constructor(readonly food: number, readonly ration: Fx) {}
}
export function applySupply(food: number, bill: Fx): SupplyResult {
  const r = ration(food, bill);
  const drawn = Math.min(ceil(mul(bill, r)), Math.max(food, 0));
  return new SupplyResult(Math.max(food - drawn, 0), r);
}

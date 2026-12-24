import { ONE, ZERO, V2, Fnv1a, integer, add, sub, mul, div, sqrt, floor, ceil, round, stepToward } from "../sim/math";
import { Rng, hash2U32, mixSeed } from "../sim/rng";
import { fieldCap, fieldGrowth, harvestStanding, lodgeLoss } from "../sim/farming";
import { strain, supplyBill, applySupply, moraleCeiling, fatigueTicks, deserts, campaignReserve } from "../sim/supply";

const edges = [-9223372036854775808n, -9223372036854775807n, -4294967297n, -4294967296n, -2147483648n,
  -1n, 0n, 1n, 2147483648n, 4294967295n, 4294967296n, 9223372036854775807n];
for (const a of edges) {
  for (const b of edges) {
    console.log(`math ${a} ${b} ${add(a, b)} ${sub(a, b)} ${mul(a, b)}`);
    if (b !== ZERO) console.log(`div ${div(a, b)}`);
  }
  console.log(`sqrt ${a} ${sqrt(a)}`);
  if (a > -9223372036854775808n + ONE && a < 9223372036854775807n - ONE) {
    console.log(`round ${a} ${floor(a)} ${ceil(a)} ${round(a)}`);
  }
}
const rng = new Rng(0xfffffff0);
const hash = new Fnv1a();
let pos = new V2(ZERO, ZERO);
const step = 751619277n;
const eps = 214748365n;
for (let tick = 0; tick < 2048; tick++) {
  const word = rng.nextU32();
  const x = rng.range(-384, 384);
  const y = rng.range(-384, 384);
  const moved = stepToward(pos, new V2(integer(x), integer(y)), step, eps);
  pos = moved.pos;
  hash.writeV2(pos);
  hash.writeU64(BigInt(word));
  console.log(`tick ${tick} ${word} ${hash2U32(x, y, word)} ${mixSeed(word, tick)} ${pos.x} ${pos.y} ${moved.arrived} ${hash.value}`);
}
for (let n = -10; n <= 100; n++) {
  const cap = fieldCap(div(integer(n), integer(100)));
  for (let hands = -1; hands <= 10; hands++) {
    console.log(`farm ${n} ${hands} ${cap} ${fieldGrowth(hands, cap, 0)} ${fieldGrowth(hands, cap, 3)} ${lodgeLoss(cap)}`);
  }
  for (let rem = 0; rem <= cap; rem++) hash.writeU64(harvestStanding(rem, cap) ? 1n : 0n);
}
console.log(`harvest ${hash.value}`);
for (let distance = -1; distance <= 400; distance++) {
  const s = strain(integer(distance));
  const bill = supplyBill(mul(s, integer(20)));
  for (const food of [0, 1, 5, 500]) {
    const result = applySupply(food, bill);
    console.log(`supply ${distance} ${food} ${s} ${bill} ${result.food} ${result.ration} ${moraleCeiling(result.ration)} ${fatigueTicks(result.ration)} ${deserts(858993459n, 3435973837n, result.ration)}`);
  }
}
for (let soldiers = 0; soldiers < 100; soldiers++) console.log(`reserve ${soldiers} ${campaignReserve(soldiers)}`);

import { integer, add, mul, div } from "../sim/math";

const count = Number(process.argv[2] ?? "100000");
let value = integer(3);
const gain = 4290672329n;
const delta = 751619277n;
const scale = integer(7);
const start = performance.now();
for (let i = 0; i < count; i++) value = add(mul(value, gain), div(delta, scale));
const elapsed = performance.now() - start;
console.log(`fixed ${count} ${value} ${elapsed.toFixed(3)} ms`);

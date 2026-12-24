import { EntityTable, GameIds, I32Column, FxColumn } from "../sim/ecs";
import { Fnv1a } from "../sim/math";

function check(value: boolean, message: string): void {
  if (!value) throw new Error(message);
}

function world(): { table: EntityTable; hp: I32Column; x: FxColumn } {
  const table = new EntityTable();
  const hp = new I32Column();
  const x = new FxColumn();
  table.register(hp);
  table.register(x);
  return { table, hp, x };
}

function hash(table: EntityTable, hp: I32Column, x: FxColumn): bigint {
  const hash = new Fnv1a();
  for (let i = 0; i < table.length; i++) {
    if (!table.isAlive(i)) continue;
    hash.writeU64(table.idAt(i));
    hash.writeU64(BigInt(hp.values[i]!));
    hash.writeU64(x.values[i]!);
  }
  return hash.value;
}

const a = world();
const b = world();
const ids = new GameIds();
a.table.reserve(1024);
for (let i = 0; i < 513; i++) {
  const id = ids.allocate();
  for (const w of [a, b]) {
    const slot = w.table.insert(id);
    w.hp.values[slot] = 1000 - i;
    w.x.values[slot] = -(BigInt(i) << 32n) - 1n;
  }
}
check(hash(a.table, a.hp, a.x) === hash(b.table, b.hp, b.x), "Capacity changes altered the state");
for (let tick = 0; tick < 16; tick++) {
  for (let id = 1 + tick; id <= 513; id += 16) {
    a.table.remove(BigInt(id));
    b.table.remove(BigInt(id));
  }
  const before = hash(a.table, a.hp, a.x);
  a.table.compact();
  check(hash(a.table, a.hp, a.x) === before, "Compaction changed component values or ID order");
  check(hash(a.table, a.hp, a.x) === hash(b.table, b.hp, b.x), "Compaction timing changed the state");
  for (let slot = 0; slot < a.table.length; slot++) {
    const id = a.table.idAt(slot);
    check(a.table.slotOf(id) === slot, "Sparse index lost the moved entity");
    check(a.hp.values[slot] === 1001 - Number(id), "Component columns separated");
  }
}
b.table.compact();
check(a.table.size === 0 && b.table.size === 0, "Deleted entities survived");
check(!a.table.remove(1n) && a.table.slotOf(1n) === undefined, "Deleted ID was reused");
const slot = a.table.insert(ids.allocate());
check(slot === 0 && a.hp.values[slot] === 0 && a.x.values[slot] === 0n, "New entity inherited old components");
let refused = false;
try { a.table.insert(1n); } catch { refused = true; }
check(refused, "Recycled entity ID accepted");
console.log("ecs: stable IDs, growth, removal, compaction and cross-world hashes passed");

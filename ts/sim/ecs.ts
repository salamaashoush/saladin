export type GameId = bigint;

export class GameIds {
  private next = 1n;
  allocate(): GameId {
    if (this.next > 18446744073709551615n) throw new RangeError("GameId space exhausted");
    const id = this.next;
    this.next += 1n;
    return id;
  }
}

export interface Column {
  grow(capacity: number): void;
  copy(from: number, to: number): void;
  clear(at: number): void;
}

export class I32Column implements Column {
  values = new Int32Array(0);
  grow(capacity: number): void {
    const next = new Int32Array(capacity);
    next.set(this.values);
    this.values = next;
  }
  copy(from: number, to: number): void { this.values[to] = this.values[from]!; }
  clear(at: number): void { this.values[at] = 0; }
}

export class FxColumn implements Column {
  values = new BigInt64Array(0);
  grow(capacity: number): void {
    const next = new BigInt64Array(capacity);
    next.set(this.values);
    this.values = next;
  }
  copy(from: number, to: number): void { this.values[to] = this.values[from]!; }
  clear(at: number): void { this.values[at] = 0n; }
}

export class EntityTable {
  private ids = new BigUint64Array(0);
  private alive = new Uint8Array(0);
  private slots = new Map<GameId, number>();
  private columns: Column[] = [];
  private capacity = 0;
  private used = 0;
  private removed = 0;
  private lastId = 0n;

  get length(): number { return this.used; }
  get size(): number { return this.used - this.removed; }

  register(column: Column): void {
    if (this.used !== 0) throw new Error("Register columns before creating entities");
    if (this.columns.includes(column)) throw new Error("Column already registered");
    column.grow(this.capacity);
    this.columns.push(column);
  }

  reserve(capacity: number): void {
    if (!Number.isSafeInteger(capacity) || capacity < 0) throw new RangeError("Invalid entity capacity");
    if (capacity <= this.capacity) return;
    const ids = new BigUint64Array(capacity);
    const alive = new Uint8Array(capacity);
    ids.set(this.ids);
    alive.set(this.alive);
    for (const column of this.columns) column.grow(capacity);
    this.ids = ids;
    this.alive = alive;
    this.capacity = capacity;
  }

  insert(id: GameId): number {
    if (id <= this.lastId || id > 18446744073709551615n) {
      throw new RangeError("Entity IDs must be positive and strictly increasing");
    }
    if (this.used === this.capacity) this.reserve(Math.max(16, this.capacity * 2));
    const slot = this.used++;
    for (const column of this.columns) column.clear(slot);
    this.ids[slot] = id;
    this.alive[slot] = 1;
    this.slots.set(id, slot);
    this.lastId = id;
    return slot;
  }

  idAt(slot: number): GameId {
    if (!this.isAlive(slot)) throw new RangeError("No live entity at slot");
    return this.ids[slot]!;
  }

  slotOf(id: GameId): number | undefined { return this.slots.get(id); }
  isAlive(slot: number): boolean { return this.alive[slot] === 1 && slot < this.used; }

  remove(id: GameId): boolean {
    const slot = this.slots.get(id);
    if (slot === undefined) return false;
    this.alive[slot] = 0;
    this.slots.delete(id);
    this.removed++;
    return true;
  }

  compact(): void {
    if (this.removed === 0) return;
    let to = 0;
    for (let from = 0; from < this.used; from++) {
      if (this.alive[from] !== 1) continue;
      if (from !== to) {
        const id = this.ids[from]!;
        this.ids[to] = id;
        for (const column of this.columns) column.copy(from, to);
        this.slots.set(id, to);
      }
      this.alive[to++] = 1;
    }
    for (let i = to; i < this.used; i++) {
      this.ids[i] = 0n;
      this.alive[i] = 0;
      for (const column of this.columns) column.clear(i);
    }
    this.used = to;
    this.removed = 0;
  }
}

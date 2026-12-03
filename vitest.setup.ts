/**
 * Deterministic localStorage for tests: Node ≥22 ships a disabled `localStorage`
 * stub on globalThis (it only works with --localstorage-file) and the DOM
 * environments do not reliably override it. The api-client only uses the
 * standard Storage surface, so an in-memory implementation pinned onto
 * globalThis is fully sufficient and environment-proof.
 */
class MemoryStorage implements Storage {
  private store = new Map<string, string>();

  get length(): number {
    return this.store.size;
  }

  key(index: number): string | null {
    return [...this.store.keys()][index] ?? null;
  }

  getItem(key: string): string | null {
    return this.store.get(key) ?? null;
  }

  setItem(key: string, value: string): void {
    this.store.set(key, String(value));
  }

  removeItem(key: string): void {
    this.store.delete(key);
  }

  clear(): void {
    this.store.clear();
  }
}

const current = globalThis as unknown as { localStorage?: Storage | undefined };
if (!current.localStorage || typeof current.localStorage.getItem !== 'function') {
  Object.defineProperty(globalThis, 'localStorage', {
    value: new MemoryStorage(),
    configurable: true,
    writable: true,
  });
}

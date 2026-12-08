// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { decodeSnapshot, encodeSnapshot, publicView } from '../publicSnapshot';

const storage = vi.hoisted(() => new Map<string, string>());
vi.mock('@react-native-async-storage/async-storage', () => ({
  default: {
    getItem: async (key: string) => storage.get(key) ?? null,
    setItem: async (key: string, value: string) => { storage.set(key, value); },
  },
}));
vi.mock('expo-secure-store', () => ({}));

describe('public snapshot', () => {
  beforeEach(() => storage.clear());

  it('restores last successful shelters with the original update time on a new process', async () => {
    const updatedAt = Date.now() - 5000;
    const saved = { data: [{ id: 'shelter', capacity: 45 }], updatedAt };
    const { savePublicSnapshot } = await import('../storage');
    await savePublicSnapshot('shelters', saved, 50);
    vi.resetModules();
    const { readPublicSnapshot } = await import('../storage');
    const restored = await readPublicSnapshot('shelters');
    expect(restored).toEqual(saved);
    expect(publicView(null, restored, { offline: true, verifiedAfter: 0 }, false))
      .toEqual({ ...saved, stale: true });
    expect(await readPublicSnapshot('hazards')).toBeNull();
  });

  it('keeps old data stale until a successful response after reconnect', () => {
    const saved = { data: ['alert'], updatedAt: 100 };
    const connected = { offline: false, verifiedAfter: 200 };
    expect(publicView(saved, null, connected, false)).toEqual({ ...saved, stale: true });
    expect(publicView(null, null, connected, false).data).toBeUndefined();
    const fresh = { data: [], updatedAt: 300 };
    expect(publicView(fresh, saved, connected, false)).toEqual({ ...fresh, stale: false });
    expect(publicView(fresh, saved, connected, true).stale).toBe(true);
  });

  it('bounds each storage entry and rejects expired or malformed data', () => {
    const encoded = encodeSnapshot({ data: ['é'.repeat(450_000), 'one', 'two', 'three'], updatedAt: 100 }, 3);
    expect(decodeSnapshot(encoded, 105)?.data).toEqual(['one', 'two']);
    expect(decodeSnapshot(encoded, 8 * 24 * 60 * 60_000)).toBeNull();
    expect(decodeSnapshot('{"data":[]}', 105)).toBeNull();
  });
});

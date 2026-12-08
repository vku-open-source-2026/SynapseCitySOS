// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC

export interface PublicSnapshot<T> {
  data: T[];
  updatedAt: number;
}

const maxSnapshotChars = 420_000;
const maxSnapshotAge = 7 * 24 * 60 * 60_000;

export function encodeSnapshot<T>(snapshot: PublicSnapshot<T>, maxRecords: number): string {
  const records: string[] = [];
  let remaining = maxSnapshotChars;
  for (const record of snapshot.data.slice(0, maxRecords)) {
    const encoded = JSON.stringify(record);
    if (encoded.length + 1 > remaining) continue;
    records.push(encoded);
    remaining -= encoded.length + 1;
  }
  return `{"updatedAt":${snapshot.updatedAt},"data":[${records.join(',')}]}`;
}

export function decodeSnapshot<T>(raw: string | null, now = Date.now()): PublicSnapshot<T> | null {
  if (!raw || raw.length > maxSnapshotChars + 64) return null;
  try {
    const snapshot = JSON.parse(raw);
    if (!Number.isSafeInteger(snapshot?.updatedAt) || snapshot.updatedAt > now ||
        now - snapshot.updatedAt > maxSnapshotAge || !Array.isArray(snapshot.data)) return null;
    return snapshot;
  } catch {
    return null;
  }
}

export function publicView<T>(
  current: PublicSnapshot<T> | null,
  saved: PublicSnapshot<T> | null,
  connection: { offline: boolean; verifiedAfter: number },
  failed: boolean,
) {
  const snapshot = current ?? saved;
  const stale = !current || failed || connection.offline || current.updatedAt < connection.verifiedAfter;
  return { data: snapshot?.data, updatedAt: snapshot?.updatedAt, stale };
}

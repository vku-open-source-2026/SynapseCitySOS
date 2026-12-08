// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { useEffect, useRef, useState } from 'react';
import { AppState } from 'react-native';
import { useQueryClient } from '@tanstack/react-query';
import EventSource from 'react-native-sse';
import type { Hazard } from '../api/types';
import { API_BASE } from '../api/client';
import { queryKeys } from './useSosData';

type StreamState = 'connecting' | 'live' | 'degraded' | 'offline';

export function useHazardStream(enabled = true) {
  const queryClient = useQueryClient();
  const [state, setState] = useState<StreamState>('connecting');
  const [lastGoodAt, setLastGoodAt] = useState<string | null>(null);
  const sourceRef = useRef<EventSource<'hazards'> | null>(null);

  useEffect(() => {
    if (!enabled) return;
    let active = true;

    const connect = () => {
      sourceRef.current?.close();
      const source = new EventSource<'hazards'>(
        `${API_BASE}/emergency/stream/hazards`,
        { pollingInterval: 0, timeout: 0, debug: false },
      );
      sourceRef.current = source;
      source.addEventListener('open', () => {
        if (active) setState('live');
      });
      source.addEventListener('hazards', (event) => {
        if (!active || !event.data) return;
        try {
          const payload = JSON.parse(event.data) as {
            snapshot?: Hazard[];
            degraded?: boolean;
            last_good_at?: string;
          };
          const snapshot = payload.snapshot;
          const updatedAt = queryClient.getQueryState(queryKeys.hazards)?.dataUpdatedAt ?? 0;
          // Refresh the public REST projection instead of marking a merged,
          // potentially incomplete stream frame as the successful snapshot.
          if (Array.isArray(snapshot) && !payload.degraded && Date.now() - updatedAt > 15_000) {
            void queryClient.invalidateQueries({ queryKey: queryKeys.hazards }, { cancelRefetch: false });
          }
          if (payload.last_good_at) setLastGoodAt(payload.last_good_at);
          setState(payload.degraded ? 'degraded' : 'live');
        } catch {
          // Ignore a malformed frame; polling remains active.
        }
      });
      source.addEventListener('error', () => {
        if (active) setState('degraded');
      });
    };

    connect();
    const subscription = AppState.addEventListener('change', (appState) => {
      if (appState === 'active') connect();
      if (appState === 'background') {
        sourceRef.current?.close();
        sourceRef.current = null;
      }
    });

    return () => {
      active = false;
      subscription.remove();
      sourceRef.current?.close();
      sourceRef.current = null;
    };
  }, [enabled, queryClient]);

  return { state, lastGoodAt };
}

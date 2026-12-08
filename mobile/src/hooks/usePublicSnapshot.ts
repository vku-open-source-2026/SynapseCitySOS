// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { useEffect, useState } from 'react';
import { AppState } from 'react-native';
import * as Network from 'expo-network';
import { focusManager, onlineManager, type UseQueryResult } from '@tanstack/react-query';
import { publicView, type PublicSnapshot } from '../lib/publicSnapshot';
import { readPublicSnapshot, savePublicSnapshot } from '../lib/storage';

export function useConnection() {
  const [connection, setConnection] = useState({ offline: false, verifiedAfter: 0 });
  useEffect(() => {
    let listening = true;
    let receivedEvent = false;
    let offline = false;
    const update = (network: Network.NetworkState) => {
      if (network.isConnected === undefined && network.isInternetReachable === undefined) return;
      const nextOffline = network.isConnected === false || network.isInternetReachable === false;
      if (nextOffline !== offline) {
        offline = nextOffline;
        setConnection({ offline, verifiedAfter: Date.now() });
      }
      onlineManager.setOnline(!nextOffline);
    };
    const network = Network.addNetworkStateListener((state) => {
      receivedEvent = true;
      update(state);
    });
    void Network.getNetworkStateAsync().then((state) => {
      if (listening && !receivedEvent) update(state);
    }).catch(() => undefined);

    const app = AppState.addEventListener('change', (state) => focusManager.setFocused(state === 'active'));
    return () => {
      listening = false;
      network.remove();
      app.remove();
    };
  }, []);
  return connection;
}

export function usePublicSnapshot<T>(
  key: string,
  query: UseQueryResult<T[]>,
  connection: ReturnType<typeof useConnection>,
  limit: number,
) {
  const [saved, setSaved] = useState<PublicSnapshot<T> | null>(null);
  const { data, dataUpdatedAt } = query;

  useEffect(() => {
    let active = true;
    void readPublicSnapshot<T>(key).then((snapshot) => {
      if (active && snapshot) {
        setSaved((current) => !current || current.updatedAt <= snapshot.updatedAt ? snapshot : current);
      }
    });
    return () => { active = false; };
  }, [key]);

  useEffect(() => {
    if (data === undefined) return;
    const snapshot = { data, updatedAt: dataUpdatedAt };
    setSaved((current) => !current || current.updatedAt <= dataUpdatedAt ? snapshot : current);
    void savePublicSnapshot(key, snapshot, limit);
  }, [key, data, dataUpdatedAt, limit]);

  return publicView(
    data === undefined ? null : { data, updatedAt: dataUpdatedAt },
    saved,
    connection,
    query.isError || query.isPaused,
  );
}

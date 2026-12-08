// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { ApiError, asList, request } from './client';
import type {
  AuthResponse,
  FeedStatus,
  Hazard,
  MapConfig,
  ProductInfo,
  PublicEmergencyEvent,
  SheltersResponse,
  SosEvent,
} from './types';

function publicList<T>(value: unknown): T[] {
  if (!Array.isArray(value)) throw new ApiError(502, 'invalid_public_response');
  return value as T[];
}

export const sosApi = {
  getProductInfo: () => request<ProductInfo>('/sos'),

  getMapConfig: () => request<MapConfig>('/map/config'),

  getFeedStatus: () => request<FeedStatus>('/emergency/public/status'),

  listHazards: async (params?: { limit?: number; offset?: number }): Promise<Hazard[]> => {
    const query = new URLSearchParams();
    query.set('limit', String(params?.limit ?? 300));
    if (params?.offset) query.set('offset', String(params.offset));
    return publicList<Hazard>(await request(`/hazards?${query.toString()}`));
  },

  listRecentHazards: async (params?: { hours?: number; limit?: number }): Promise<Hazard[]> => {
    const query = new URLSearchParams();
    query.set('hours', String(params?.hours ?? 72));
    query.set('limit', String(params?.limit ?? 200));
    return asList<Hazard>(await request(`/hazards/recent?${query.toString()}`));
  },

  nearbyHazards: async (params: {
    lat: number;
    lng: number;
    radius_m?: number;
    limit?: number;
  }): Promise<Hazard[]> => {
    const query = new URLSearchParams({
      lat: String(params.lat),
      lng: String(params.lng),
      radius_m: String(params.radius_m ?? 100_000),
      limit: String(params.limit ?? 100),
    });
    return asList<Hazard>(await request(`/hazards/geo/near?${query.toString()}`));
  },

  listPublicEvents: async (params?: { limit?: number }): Promise<PublicEmergencyEvent[]> => {
    const query = new URLSearchParams();
    query.set('limit', String(params?.limit ?? 100));
    return publicList<PublicEmergencyEvent>(await request(`/emergency/public?${query.toString()}`));
  },

  nearbyShelters: async (params: {
    lat: number;
    lng: number;
    radius_m?: number;
    limit?: number;
  }): Promise<SheltersResponse> => {
    const query = new URLSearchParams({
      lat: String(params.lat),
      lng: String(params.lng),
      radius_m: String(params.radius_m ?? 50_000),
      limit: String(params.limit ?? 50),
    });
    const response = await request<SheltersResponse>(`/emergency/resources/shelters/near?${query.toString()}`);
    if (!Array.isArray(response?.shelters)) throw new ApiError(502, 'invalid_public_response');
    return response;
  },

  // The only supported session path is the SOS exchange endpoint. The caller
  // already holds a verified Tier-2 bearer from the SynapseDX workspace.
  exchangeTier2Token: (token: string) =>
    request<AuthResponse>('/auth/exchange', { method: 'POST', token }),

  listResponderEvents: async (token: string): Promise<SosEvent[]> =>
    asList<SosEvent>(await request('/emergency?limit=50', { token })),

  getDependencyHealth: () =>
    request<{ service: string; checked_at: string; dependencies: unknown[] }>('/emergency/health'),
};

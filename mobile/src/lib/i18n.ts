// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { useSyncExternalStore } from 'react';

export type MobileLocale = 'vi' | 'en';

let current: MobileLocale = 'vi';
const listeners = new Set<() => void>();

export function getMobileLocale(): MobileLocale {
  return current;
}

export function setMobileLocale(locale: MobileLocale): void {
  if (locale === current) return;
  current = locale;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function useMobileLocale(): MobileLocale {
  return useSyncExternalStore(subscribe, getMobileLocale, getMobileLocale);
}

const messages = {
  'tab.home': { vi: 'Tổng quan', en: 'Overview' },
  'tab.map': { vi: 'Bản đồ', en: 'Map' },
  'tab.alerts': { vi: 'Cảnh báo', en: 'Alerts' },
  'tab.shelters': { vi: 'Trú ẩn', en: 'Shelters' },
  'tab.account': { vi: 'Tài khoản', en: 'Account' },
  'settings.eyebrow': { vi: 'CÀI ĐẶT', en: 'SETTINGS' },
  'settings.language': { vi: 'Ngôn ngữ', en: 'Language' },
  'settings.languageBody': {
    vi: 'Chọn ngôn ngữ hiển thị cho các nhãn điều hướng và màn hình cài đặt.',
    en: 'Choose the display language for navigation labels and settings.',
  },
  'settings.alerts': { vi: 'Cảnh báo', en: 'Alerts' },
  'settings.notifications': { vi: 'Thông báo thiên tai', en: 'Disaster notifications' },
  'settings.notificationsBody': {
    vi: 'Thông báo khi nguồn tin có cảnh báo mới vượt ngưỡng.',
    en: 'Notify when a source publishes a new alert above your threshold.',
  },
  'settings.threshold': { vi: 'Ngưỡng', en: 'Threshold' },
  'settings.all': { vi: 'Tất cả', en: 'All' },
  'settings.high': { vi: 'Cao trở lên', en: 'High and above' },
  'settings.critical': { vi: 'Nghiêm trọng', en: 'Critical' },
  'settings.location': { vi: 'Vị trí', en: 'Location' },
  'settings.currentLocation': { vi: 'Vị trí hiện tại', en: 'Current location' },
  'settings.refreshLocation': { vi: 'Làm mới vị trí', en: 'Refresh location' },
  'settings.widget': { vi: 'Widget', en: 'Widget' },
  'settings.widgetLabel': { vi: 'Cách thêm widget SOS', en: 'How to add the SOS widget' },
  'settings.widgetBody': {
    vi: 'Cảnh báo mới nhất, sự kiện và bản đồ mini.',
    en: 'Latest alerts, events and a mini map.',
  },
  'settings.production': { vi: 'Production', en: 'Production' },
  'settings.api': { vi: 'API', en: 'API' },
  'settings.connection': { vi: 'Kết nối', en: 'Connection' },
  'settings.connected': { vi: 'ĐANG KẾT NỐI', en: 'CONNECTED' },
  'settings.disconnected': { vi: 'KHÔNG KẾT NỐI', en: 'DISCONNECTED' },
  'settings.links': { vi: 'Liên kết', en: 'Links' },
} as const;

export type MobileMessageKey = keyof typeof messages;

export function mt(locale: MobileLocale, key: MobileMessageKey): string {
  return messages[key][locale];
}

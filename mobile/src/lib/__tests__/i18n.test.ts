// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { describe, expect, it } from 'vitest';
import { getMobileLocale, mt, setMobileLocale } from '../i18n';

describe('mobile bilingual labels', () => {
  it('provides both languages for navigation and settings', () => {
    for (const key of ['tab.home', 'tab.map', 'settings.language', 'settings.notifications'] as const) {
      expect(mt('vi', key).trim().length).toBeGreaterThan(0);
      expect(mt('en', key).trim().length).toBeGreaterThan(0);
    }
    expect(mt('en', 'tab.home')).not.toBe(mt('vi', 'tab.home'));
  });

  it('switches the module locale', () => {
    setMobileLocale('en');
    expect(getMobileLocale()).toBe('en');
    setMobileLocale('vi');
    expect(getMobileLocale()).toBe('vi');
  });
});

// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { useEffect, useState, type ReactNode } from 'react';
import { ProductLanguageContext, type ProductLanguage } from '../lib/product-copy';

const key = 'synapsecitysos.lang';

function initialLanguage(): ProductLanguage {
  try {
    const selected = localStorage.getItem(key);
    if (selected === 'vi' || selected === 'en') return selected;
  } catch { /* Storage can be unavailable in private browsing. */ }
  return navigator.language.startsWith('vi') ? 'vi' : 'en';
}

export function ProductLanguageProvider({ children }: { children: ReactNode }) {
  const [lang, setLang] = useState(initialLanguage);
  useEffect(() => {
    document.documentElement.lang = lang;
    document.title = lang === 'vi' ? 'SynapseCity SOS · Chỉ huy ứng phó' : 'SynapseCity SOS · Emergency Command';
    try { localStorage.setItem(key, lang); } catch { /* Keep the in-memory language. */ }
  }, [lang]);
  return <ProductLanguageContext.Provider value={{ lang, toggleLanguage: () => setLang(current => current === 'vi' ? 'en' : 'vi') }}>
    {children}
  </ProductLanguageContext.Provider>;
}

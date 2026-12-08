// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { createContext, useContext, useEffect, useState, type ReactNode } from 'react';
import catalog from './product-copy.catalog.json';

export type ProductLanguage = 'vi' | 'en';

const key = 'synapsecitysos.lang';
const LanguageContext = createContext<{ lang: ProductLanguage; toggleLanguage: () => void }>({
  lang: 'vi', toggleLanguage: () => {},
});
const messages: Record<ProductLanguage, Record<string, string>> = catalog;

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
  return <LanguageContext.Provider value={{ lang, toggleLanguage: () => setLang(current => current === 'vi' ? 'en' : 'vi') }}>
    {children}
  </LanguageContext.Provider>;
}

export function useProductLanguage() {
  return useContext(LanguageContext);
}

export function productCopy(source: string, lang: ProductLanguage): string {
  const key = source.replace(/\s+/g, ' ').trim();
  return Object.hasOwn(messages[lang], key) ? messages[lang][key] : source;
}

export function useProductCopy() {
  const { lang } = useProductLanguage();
  return (source: string) => productCopy(source, lang);
}

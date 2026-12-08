// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { createContext, useContext } from 'react';
import catalog from './product-copy.catalog.json';

export type ProductLanguage = 'vi' | 'en';

export const ProductLanguageContext = createContext<{ lang: ProductLanguage; toggleLanguage: () => void }>({
  lang: 'vi', toggleLanguage: () => {},
});
const messages: Record<ProductLanguage, Record<string, string>> = catalog;

export function useProductLanguage() {
  return useContext(ProductLanguageContext);
}

export function productCopy(source: string, lang: ProductLanguage): string {
  const key = source.replace(/\s+/g, ' ').trim();
  return Object.hasOwn(messages[lang], key) ? messages[lang][key] : source;
}

export function useProductCopy() {
  const { lang } = useProductLanguage();
  return (source: string) => productCopy(source, lang);
}

/**
 * i18n bootstrap (spec 15.2): Arabic is the default UI language with RTL
 * layout; users may switch to English or French. Date/number/currency
 * formatting follows the selected locale.
 */

import i18next, { type i18n as I18n } from 'i18next';
import { initReactI18next } from 'react-i18next';
import { ar } from './ar';
import { en } from './en';
import { fr } from './fr';

export const LANGUAGES = ['ar', 'en', 'fr'] as const;
export type Language = (typeof LANGUAGES)[number];

export const RTL_LANGUAGES: Language[] = ['ar'];

export const resources = {
  ar: { translation: ar },
  en: { translation: en },
  fr: { translation: fr },
} as const;

const STORAGE_KEY = 'ros.locale';

export function detectLanguage(): Language {
  const stored = localStorage.getItem(STORAGE_KEY) as Language | null;
  if (stored && LANGUAGES.includes(stored)) return stored;
  return 'ar';
}

/**
 * Structural type — accepts any i18next instance (avoids duplicate-type
 * friction when several workspace packages resolve their own i18next copy).
 */
export interface LanguageChanger {
  changeLanguage: (lang: string) => Promise<unknown> | void;
}

export function setLanguage(i18n: LanguageChanger, lang: Language): void {
  applyDocumentLanguage(lang);
  localStorage.setItem(STORAGE_KEY, lang);
  // Keep dir/lang in sync even if the async change is still in flight: both
  // are derived from the requested language, not from i18next state.
  void Promise.resolve(i18n.changeLanguage(lang)).catch(() => {
    // A failed change leaves the previous dictionary active; nothing to do
    // beyond not pretending it succeeded (dir already follows `lang`).
  });
}

function applyDocumentLanguage(lang: Language): void {
  document.documentElement.dir = RTL_LANGUAGES.includes(lang) ? 'rtl' : 'ltr';
  document.documentElement.lang = lang;
}

let initialized = false;

/**
 * Initialize i18next exactly once. Calling it again returns the same
 * initialized instance instead of re-initializing (and discarding) it.
 */
export function createI18n(): I18n {
  const initial = detectLanguage();
  if (!initialized) {
    initialized = true;
    void i18next.use(initReactI18next).init({
      resources,
      lng: initial,
      // UI-DESIGN: fr/languages fall back to English. Arabic stays the
      // default language, but a missing en key never shows Arabic to an
      // English user.
      fallbackLng: 'en',
      supportedLngs: [...LANGUAGES],
      nonExplicitSupportedLngs: true,
      load: 'languageOnly',
      interpolation: { escapeValue: false },
      returnEmptyString: false,
    });
  }
  applyDocumentLanguage(initial);
  return i18next;
}

// ---------------------------------------------------------------------------
// Formatters (spec 15.2: date, time, number and currency per locale)
// ---------------------------------------------------------------------------

export function formatMoney(value: string | number, currency = 'SAR', lang: string = 'ar'): string {
  const num = typeof value === 'string' ? parseFloat(value) : value;
  try {
    return new Intl.NumberFormat(lang === 'ar' ? 'ar-SA-u-nu-latn' : lang, {
      style: 'currency',
      currency,
      maximumFractionDigits: 2,
    }).format(num);
  } catch {
    return `${num.toFixed(2)} ${currency}`;
  }
}

export function formatDateTime(iso: string, lang: string = 'ar'): string {
  try {
    return new Intl.DateTimeFormat(lang === 'ar' ? 'ar-SA-u-nu-latn-ca-gregory' : lang, {
      dateStyle: 'short',
      timeStyle: 'short',
    }).format(new Date(iso));
  } catch {
    return iso;
  }
}

export function formatNumber(value: number, lang: string = 'ar'): string {
  return new Intl.NumberFormat(lang === 'ar' ? 'ar-SA-u-nu-latn' : lang).format(value);
}

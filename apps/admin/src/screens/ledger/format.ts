/** Pure helpers shared by the ledger screen and its cards. */
import type { JournalEntry } from '@ros/types';

/** Local calendar date as YYYY-MM-DD (never shifted by the UTC offset). */
export function localIso(date: Date): string {
  const shifted = new Date(date.getTime() - date.getTimezoneOffset() * 60_000);
  return shifted.toISOString().slice(0, 10);
}

export const CURRENT_MONTH = (() => {
  const now = new Date();
  return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}`;
})();

/** i18n key of each journal source type. */
export const SOURCE_KEY: Record<JournalEntry['source_type'], string> = {
  payment: 'payment',
  invoice: 'invoice',
  purchase_receipt: 'purchaseReceipt',
  manual: 'manual',
  reversal: 'reversal',
};

export function accountName(a: { name_ar: string; name_en: string }, lang: string): string {
  return lang === 'ar' ? a.name_ar : a.name_en;
}

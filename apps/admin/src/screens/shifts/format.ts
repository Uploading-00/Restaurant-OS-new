/** Shared formatting for the shifts screen and its parts. */

/** Server money is a decimal string; null/undefined means "not computed yet". */
export function amount(value: string | null | undefined): string {
  if (value === null || value === undefined) return '—';
  const n = Number.parseFloat(value);
  if (!Number.isFinite(n)) return value;
  return n.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

/** Helpers shared by the report cards: local dates and locale-aware money. */

/** Local calendar date as YYYY-MM-DD (never shifted by the UTC offset). */
export function localIso(date: Date): string {
  const shifted = new Date(date.getTime() - date.getTimezoneOffset() * 60_000);
  return shifted.toISOString().slice(0, 10);
}

/** Formats a server decimal string in the report's currency (spec 15.2). */
export type Money = (value: string) => string;

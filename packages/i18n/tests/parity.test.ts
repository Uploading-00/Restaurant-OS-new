/**
 * ar/en/fr must stay in exact key parity: a screen can only translate what
 * every dictionary has. This test locks it — a new key added to one language
 * fails CI until all three carry it.
 */
import { describe, expect, it } from 'vitest';
import { ar } from '../src/ar';
import { en } from '../src/en';
import { fr } from '../src/fr';

function keyPaths(obj: unknown, prefix = ''): string[] {
  return Object.entries(obj as Record<string, unknown>).flatMap(([k, v]) =>
    v !== null && typeof v === 'object'
      ? keyPaths(v, `${prefix}${k}.`)
      : [`${prefix}${k}`],
  );
}

describe('i18n dictionary parity', () => {
  const enKeys = new Set(keyPaths(en));

  it('every ar key exists in en and vice versa', () => {
    const arKeys = keyPaths(ar);
    const missingInAr = [...enKeys].filter((k) => !arKeys.includes(k));
    const extraInAr = arKeys.filter((k) => !enKeys.has(k));
    expect(missingInAr).toEqual([]);
    expect(extraInAr).toEqual([]);
  });

  it('every fr key exists in en and vice versa', () => {
    const frKeys = keyPaths(fr);
    const missingInFr = [...enKeys].filter((k) => !frKeys.includes(k));
    const extraInFr = frKeys.filter((k) => !enKeys.has(k));
    expect(missingInFr).toEqual([]);
    expect(extraInFr).toEqual([]);
  });

  it('French is actually translated, not a copy of English', () => {
    // Spot-check distinctive strings: a deep-copy regression fails here.
    expect(fr.login.invalid).not.toBe(en.login.invalid);
    expect(fr.nav.logout).not.toBe(en.nav.logout);
    expect(fr.kds.title).not.toBe(en.kds.title);
    expect(fr.ledger.trialBalance).not.toBe(en.ledger.trialBalance);
    // And the seats plural interpolates the count in every language.
    expect(en.tables.seats_other).toContain('{{count}}');
    expect(ar.tables.seats_few).toContain('{{count}}');
    expect(fr.tables.seats_one).toContain('{{count}}');
  });
});

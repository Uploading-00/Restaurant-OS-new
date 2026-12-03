/**
 * French resources — scaffolded per spec 15.2. Strings fall back to English
 * until translated in a later phase; the language switch is already wired.
 *
 * This is a DEEP COPY, not the shared `en` object: mutating one dictionary at
 * runtime must never silently change the other, and French-specific plural
 * rules can be added later without touching English.
 */
import { en } from './en';

export const fr: typeof en = JSON.parse(JSON.stringify(en)) as typeof en;

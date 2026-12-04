/** Display helpers for the kitchen board: elapsed minutes and clock times. */
import { detectLanguage } from '@ros/i18n';

/** Whole minutes since `iso`, never negative (clock skew on a wall display). */
export function elapsedMinutes(iso: string, now: number): number {
  return Math.max(0, Math.floor((now - new Date(iso).getTime()) / 60000));
}

/** HH:MM in the detected UI locale. */
export function clockTime(date: Date): string {
  return date.toLocaleTimeString(detectLanguage(), { hour: '2-digit', minute: '2-digit' });
}

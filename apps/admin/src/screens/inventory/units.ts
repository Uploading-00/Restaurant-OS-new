/** Inventory units and the low-stock rule, shared by the screen and its table. */
import type { InventoryItem } from '@ros/types';

export const UNITS = ['g', 'kg', 'ml', 'l', 'pcs'] as const;
export type InventoryUnit = (typeof UNITS)[number];

/** The server keeps quantities as decimals in the item's unit. */
export function isLow(item: InventoryItem): boolean {
  return parseFloat(item.current_qty) <= parseFloat(item.reorder_level);
}

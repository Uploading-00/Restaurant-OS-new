/** Types shared by the purchasing screen and its dialogs. */
import type { PurchaseOrder, PurchaseOrderLine } from '@ros/types';

/** GET /purchase-orders/:id — the order plus the lines to receive. */
export interface PoDetail {
  order: PurchaseOrder;
  lines: PurchaseOrderLine[];
}

/** One editable row of the create-PO form (strings, as typed). */
export interface PoLineDraft {
  inventory_item_id: string;
  quantity: string;
  unit_cost: string;
}

/** Display helpers shared by the purchase-order list and dialogs. */
import type { PurchaseOrder } from '@ros/types';
import type { BadgeTone } from '@ros/ui';

/** The public document number, zero-padded to six digits (PO-000012). */
export function poNumber(po: PurchaseOrder): string {
  return `PO-${String(po.po_number).padStart(6, '0')}`;
}

/** Badge colour per status; drafts are the neutral-but-pending case. */
export function statusTone(status: PurchaseOrder['status']): BadgeTone {
  return status === 'received'
    ? 'success'
    : status === 'sent'
      ? 'primary'
      : status === 'cancelled'
        ? 'danger'
        : 'warning';
}

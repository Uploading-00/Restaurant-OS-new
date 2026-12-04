/** Props the catalog screen hands to every dialog it opens. */
export type Shell = { open: boolean; onClose: () => void };

/** A product being created in the dialog. */
export type ProductDraft = { sku: string; name: string; price: string; category_id: string };

export const EMPTY_DRAFT: ProductDraft = { sku: '', name: '', price: '', category_id: '' };

/** One ingredient link row: an inventory item and how much of it one sale uses. */
export type IngLink = { inventory_item_id: string; quantity: string };

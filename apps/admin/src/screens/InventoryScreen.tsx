/**
 * Inventory (Phase 5, inventory.view / inventory.manage): items with live
 * balances, low-stock highlighting, recount/waste actions, the full
 * movements ledger, and per-product ingredient links (consumption source).
 *
 * Since migration 0012 stock is warehouse-scoped: adds, recounts, waste and
 * transfers choose a warehouse, the table shows the **global** total, and
 * "Stock by warehouse" breaks it down (D-23).
 *
 * This screen owns the data and every write; the table and the six dialogs in
 * `./inventory/` are presentational and take typed props.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { TriangleAlert } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import type { InventoryItem, ItemStock, StockMovement, Warehouse } from '@ros/types';
import { Button, EmptyState, ErrorState, Input, Spinner, useToast } from '@ros/ui';
import { AddItemDialog, type AddItemForm } from './inventory/AddItemDialog';
import { InventoryTable } from './inventory/InventoryTable';
import { MovementsDialog } from './inventory/MovementsDialog';
import { RecountDialog } from './inventory/RecountDialog';
import { StockDialog } from './inventory/StockDialog';
import { TransferDialog } from './inventory/TransferDialog';
import { WasteDialog } from './inventory/WasteDialog';

const EMPTY_ADD_FORM: AddItemForm = {
  sku: '',
  name: '',
  unit: 'kg',
  reorder: '0',
  cost: '0',
  opening: '0',
};

export function InventoryScreen() {
  const { t } = useTranslation();
  const toast = useToast();
  const errorText = (e: unknown) =>
    e instanceof ApiClientError ? e.message : t('errors.network');
  const [items, setItems] = useState<InventoryItem[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [lowOnly, setLowOnly] = useState(false);
  const [query, setQuery] = useState('');

  // dialogs
  const [addOpen, setAddOpen] = useState(false);
  const [adjustTarget, setAdjustTarget] = useState<InventoryItem | null>(null);
  const [wasteTarget, setWasteTarget] = useState<InventoryItem | null>(null);
  const [movementsFor, setMovementsFor] = useState<InventoryItem | null>(null);
  const [movements, setMovements] = useState<StockMovement[]>([]);

  // Warehouses (migration 0012) — the target of every balance change.
  const [warehouses, setWarehouses] = useState<Warehouse[]>([]);
  const [warehouseId, setWarehouseId] = useState('');
  const [stockFor, setStockFor] = useState<InventoryItem | null>(null);
  const [stock, setStock] = useState<ItemStock | null>(null);
  const [transferTarget, setTransferTarget] = useState<InventoryItem | null>(null);
  const [fromWh, setFromWh] = useState('');
  const [toWh, setToWh] = useState('');
  const [transferQty, setTransferQty] = useState('');

  // form state
  const [addForm, setAddForm] = useState<AddItemForm>(EMPTY_ADD_FORM);
  const [countedQty, setCountedQty] = useState('');
  const [wasteQty, setWasteQty] = useState('');
  const [note, setNote] = useState('');
  const [busy, setBusy] = useState(false);

  const [page, setPage] = useState(1);
  const [hasMore, setHasMore] = useState(false);
  // Debounced query: the server should not see one request per keystroke.
  const [debouncedQuery, setDebouncedQuery] = useState(query);
  useEffect(() => {
    const timer = setTimeout(() => setDebouncedQuery(query), 300);
    return () => clearTimeout(timer);
  }, [query]);

  const load = useCallback(
    async (nextPage: number) => {
      setError(null);
      try {
        const params = new URLSearchParams({ page_size: '100', page: String(nextPage) });
        if (lowOnly) params.set('low_only', 'true');
        if (debouncedQuery.trim()) params.set('q', debouncedQuery.trim());
        const data = await api.get<{ items: InventoryItem[] }>(`/inventory?${params}`);
        setItems((prev) => (nextPage > 1 && prev ? [...prev, ...data.items] : data.items));
        setHasMore(data.items.length === 100);
        setPage(nextPage);
      } catch (e) {
        setError(e instanceof ApiClientError ? e.message : t('errors.network'));
      }
    },
    [lowOnly, debouncedQuery, t],
  );

  useEffect(() => {
    void load(1);
  }, [load]);

  const loadWarehouses = useCallback(async () => {
    try {
      const data = await api.get<{ items: Warehouse[] }>('/warehouses');
      setWarehouses(data.items);
    } catch {
      /* the warehouse list is auxiliary; the item list reports the error */
    }
  }, []);

  useEffect(() => {
    void loadWarehouses();
  }, [loadWarehouses]);

  // Default to the single default warehouse (MAIN) until the user picks one.
  useEffect(() => {
    if (!warehouseId) {
      const def = warehouses.find((w) => w.is_default);
      if (def) setWarehouseId(def.id);
    }
  }, [warehouses, warehouseId]);

  const createItem = async () => {
    setBusy(true);
    try {
      await api.post('/inventory', {
        sku: addForm.sku.trim(),
        name: addForm.name.trim(),
        unit: addForm.unit,
        reorder_level: addForm.reorder,
        cost_per_unit: addForm.cost,
        opening_qty: addForm.opening,
        warehouse_id: warehouseId || undefined,
      });
      toast(`${t('inventory.addItem')} ✓`, 'success');
      setAddOpen(false);
      setAddForm((f) => ({ ...f, sku: '', name: '', reorder: '0', cost: '0', opening: '0' }));
      await load(page);
    } catch (e) {
      toast(errorText(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const recount = async () => {
    if (!adjustTarget) return;
    setBusy(true);
    try {
      await api.post(`/inventory/${adjustTarget.id}/adjust`, {
        counted_qty: countedQty,
        warehouse_id: warehouseId || undefined,
        note: note || undefined,
      });
      toast(t('inventory.adjust') + ' ✓', 'success');
      setAdjustTarget(null);
      setCountedQty('');
      setNote('');
      await load(page);
    } catch (e) {
      toast(errorText(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const waste = async () => {
    if (!wasteTarget) return;
    setBusy(true);
    try {
      await api.post(`/inventory/${wasteTarget.id}/waste`, {
        quantity: wasteQty,
        warehouse_id: warehouseId || undefined,
        note: note || undefined,
      });
      toast(t('inventory.waste') + ' ✓', 'success');
      setWasteTarget(null);
      setWasteQty('');
      setNote('');
      await load(page);
    } catch (e) {
      toast(errorText(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const openMovements = async (item: InventoryItem) => {
    setMovementsFor(item);
    setMovements([]);
    try {
      const data = await api.get<{ items: StockMovement[] }>(
        `/inventory/movements?item_id=${item.id}&page_size=100`,
      );
      setMovements(data.items);
    } catch (e) {
      toast(errorText(e), 'error');
    }
  };

  const openStock = async (item: InventoryItem) => {
    setStockFor(item);
    setStock(null);
    try {
      setStock(await api.get<ItemStock>(`/inventory/${item.id}/stock`));
    } catch (e) {
      toast(errorText(e), 'error');
    }
  };

  const openTransfer = (item: InventoryItem) => {
    setTransferTarget(item);
    setTransferQty('');
    setFromWh(warehouseId || warehouses.find((w) => w.is_default)?.id || '');
    setToWh('');
  };

  // Transfers write two movements with one ref; the server refuses
  // shipping more than the source warehouse holds (D-23).
  const transferStock = async () => {
    if (!transferTarget) return;
    setBusy(true);
    try {
      await api.post('/inventory/transfers', {
        inventory_item_id: transferTarget.id,
        from_warehouse_id: fromWh,
        to_warehouse_id: toWh,
        quantity: transferQty,
        note: note || undefined,
      });
      toast(t('inventory.transferred') + ' ✓', 'success');
      setTransferTarget(null);
      setTransferQty('');
      setNote('');
      await load(page);
    } catch (e) {
      toast(errorText(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  if (error) return <ErrorState message={error} onRetry={() => void load(1)} />;

  return (
    <div className="ros-anim-in">
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14, flexWrap: 'wrap' }}>
        <h1 className="ros-page-title" style={{ margin: 0 }}>
          {t('inventory.title')}
        </h1>
        <div className="ros-row" style={{ flexWrap: 'wrap' }}>
          <Input
            placeholder={'SKU / …'}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            style={{ width: 160 }}
          />
          <Button className={lowOnly ? 'ros-btn--primary' : ''} onClick={() => setLowOnly((v) => !v)}>
            <TriangleAlert size={14} style={{ marginInlineEnd: 6 }} />
            {t('inventory.lowOnly')}
          </Button>
          <Button variant="primary" onClick={() => setAddOpen(true)}>
            + {t('inventory.addItem')}
          </Button>
        </div>
      </div>

      <div className="ros-kpi__label" style={{ marginBottom: 12 }}>
        {t('inventory.consumptionNote')}
      </div>

      {items === null ? (
        <Spinner />
      ) : items.length === 0 ? (
        <EmptyState message={t('inventory.title')} />
      ) : (
        <InventoryTable
          items={items}
          hasMore={hasMore}
          onAdjust={setAdjustTarget}
          onWaste={setWasteTarget}
          onTransfer={openTransfer}
          onStock={(item) => void openStock(item)}
          onMovements={(item) => void openMovements(item)}
          onLoadMore={() => void load(page + 1)}
        />
      )}

      <AddItemDialog
        open={addOpen}
        onClose={() => setAddOpen(false)}
        warehouses={warehouses}
        warehouseId={warehouseId}
        onWarehouseChange={setWarehouseId}
        form={addForm}
        onChange={(patch) => setAddForm((f) => ({ ...f, ...patch }))}
        busy={busy}
        onCreate={() => void createItem()}
      />

      <RecountDialog
        target={adjustTarget}
        onClose={() => setAdjustTarget(null)}
        warehouses={warehouses}
        warehouseId={warehouseId}
        onWarehouseChange={setWarehouseId}
        countedQty={countedQty}
        onCountedQtyChange={setCountedQty}
        note={note}
        onNoteChange={setNote}
        busy={busy}
        onConfirm={() => void recount()}
      />

      <WasteDialog
        target={wasteTarget}
        onClose={() => setWasteTarget(null)}
        warehouses={warehouses}
        warehouseId={warehouseId}
        onWarehouseChange={setWarehouseId}
        wasteQty={wasteQty}
        onWasteQtyChange={setWasteQty}
        note={note}
        onNoteChange={setNote}
        busy={busy}
        onConfirm={() => void waste()}
      />

      <MovementsDialog
        item={movementsFor}
        movements={movements}
        warehouses={warehouses}
        onClose={() => setMovementsFor(null)}
      />

      <StockDialog item={stockFor} stock={stock} onClose={() => setStockFor(null)} />

      <TransferDialog
        target={transferTarget}
        onClose={() => setTransferTarget(null)}
        warehouses={warehouses}
        fromWh={fromWh}
        onFromChange={setFromWh}
        toWh={toWh}
        onToChange={setToWh}
        qty={transferQty}
        onQtyChange={setTransferQty}
        note={note}
        onNoteChange={setNote}
        busy={busy}
        onConfirm={() => void transferStock()}
      />
    </div>
  );
}

/**
 * Inventory (Phase 5, inventory.view / inventory.manage): items with live
 * balances, low-stock highlighting, recount/waste actions, the full
 * movements ledger, and per-product ingredient links (consumption source).
 *
 * Since migration 0012 stock is warehouse-scoped: adds, recounts, waste and
 * transfers choose a warehouse, the table shows the **global** total, and
 * "Stock by warehouse" breaks it down (D-23).
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ArrowRightLeft, TriangleAlert } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import type { InventoryItem, ItemStock, StockMovement, Warehouse } from '@ros/types';
import { Badge, Button, Card, Dialog, EmptyState, ErrorState, Field, Input, Select, Spinner, useToast } from '@ros/ui';

const UNITS = ['g', 'kg', 'ml', 'l', 'pcs'] as const;

export function InventoryScreen() {
  const { t } = useTranslation();
  const toast = useToast();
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
  const [sku, setSku] = useState('');
  const [name, setName] = useState('');
  const [unit, setUnit] = useState<(typeof UNITS)[number]>('kg');
  const [reorder, setReorder] = useState('0');
  const [cost, setCost] = useState('0');
  const [opening, setOpening] = useState('0');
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
        sku: sku.trim(),
        name: name.trim(),
        unit,
        reorder_level: reorder,
        cost_per_unit: cost,
        opening_qty: opening,
        warehouse_id: warehouseId || undefined,
      });
      toast(`${t('inventory.addItem')} ✓`, 'success');
      setAddOpen(false);
      setSku(''); setName(''); setReorder('0'); setCost('0'); setOpening('0');
      await load(page);
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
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
      setAdjustTarget(null); setCountedQty(''); setNote('');
      await load(page);
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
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
      setWasteTarget(null); setWasteQty(''); setNote('');
      await load(page);
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  const openMovements = async (item: InventoryItem) => {
    setMovementsFor(item);
    setMovements([]);
    try {
      const data = await api.get<{ items: StockMovement[] }>(`/inventory/movements?item_id=${item.id}&page_size=100`);
      setMovements(data.items);
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    }
  };

  const openStock = async (item: InventoryItem) => {
    setStockFor(item);
    setStock(null);
    try {
      setStock(await api.get<ItemStock>(`/inventory/${item.id}/stock`));
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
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
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  const warehouseCode = (id: string) =>
    warehouses.find((w) => w.id === id)?.code ?? '—';

  const warehouseField = (
    <Field label={t('inventory.warehouse')}>
      <Select value={warehouseId} onChange={(e) => setWarehouseId(e.target.value)}>
        {warehouses.map((w) => (
          <option key={w.id} value={w.id}>
            {w.code} · {w.name}
          </option>
        ))}
      </Select>
    </Field>
  );

  const isLow = (i: InventoryItem) => parseFloat(i.current_qty) <= parseFloat(i.reorder_level);

  if (error) return <ErrorState message={error} onRetry={() => void load(1)} />;

  return (
    <div className="ros-anim-in">
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14, flexWrap: 'wrap' }}>
        <h1 className="ros-page-title" style={{ margin: 0 }}>{t('inventory.title')}</h1>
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
        <Card>
          <div style={{ overflowX: 'auto' }}>
            <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 13.5 }}>
              <thead>
                <tr style={{ color: 'var(--ros-text-muted)', textAlign: 'start' }}>
                  <th style={{ padding: '8px 10px' }}>{t('inventory.name')}</th>
                  <th style={{ padding: '8px 10px' }}>{t('inventory.sku')}</th>
                  <th style={{ padding: '8px 10px' }}>{t('inventory.current')}</th>
                  <th style={{ padding: '8px 10px' }}>{t('inventory.reorderLevel')}</th>
                  <th style={{ padding: '8px 10px' }}>{t('inventory.costPerUnit')}</th>
                  <th style={{ padding: '8px 10px' }} />
                </tr>
              </thead>
              <tbody>
                {items.map((i) => (
                  <tr key={i.id} style={{ borderTop: '1px solid var(--ros-border)' }}>
                    <td style={{ padding: '10px' }}>
                      <strong>{i.name}</strong>
                      {isLow(i) && (
                        <Badge tone="danger">{t('inventory.lowStock')}</Badge>
                      )}
                    </td>
                    <td style={{ padding: '10px', color: 'var(--ros-text-muted)' }}>{i.sku}</td>
                    <td className="ros-num" style={{ padding: '10px', fontWeight: 700 }}>
                      {parseFloat(i.current_qty).toLocaleString()} {t(`inventory.units.${i.unit}`)}
                    </td>
                    <td className="ros-num" style={{ padding: '10px', color: 'var(--ros-text-muted)' }}>
                      {parseFloat(i.reorder_level).toLocaleString()}
                    </td>
                    <td className="ros-num" style={{ padding: '10px' }}>{i.cost_per_unit}</td>
                    <td style={{ padding: '10px' }}>
                      <div className="ros-row" style={{ gap: 6, justifyContent: 'flex-end', flexWrap: 'wrap' }}>
                        <Button className="ros-btn--sm" onClick={() => setAdjustTarget(i)}>{t('inventory.adjust')}</Button>
                        <Button className="ros-btn--sm" onClick={() => setWasteTarget(i)}>{t('inventory.waste')}</Button>
                        <Button className="ros-btn--sm" onClick={() => openTransfer(i)}>{t('inventory.transfer')}</Button>
                        <Button className="ros-btn--sm" onClick={() => void openStock(i)}>{t('inventory.stockByWarehouse')}</Button>
                        <Button className="ros-btn--sm" onClick={() => void openMovements(i)}>{t('inventory.movements')}</Button>
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {hasMore && (
            <div style={{ display: 'grid', placeItems: 'center', padding: '10px 0 4px' }}>
              <Button onClick={() => void load(page + 1)}>{t('app.loadMore')}</Button>
            </div>
          )}
        </Card>
      )}

      {/* Add item */}
      <Dialog open={addOpen} onClose={() => setAddOpen(false)} title={t('inventory.addItem')}>
        {warehouseField}
        <Field label={t('inventory.sku')}>
          <Input value={sku} onChange={(e) => setSku(e.target.value)} placeholder="BEEF-01" />
        </Field>
        <Field label={t('inventory.name')}>
          <Input value={name} onChange={(e) => setName(e.target.value)} />
        </Field>
        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
          <Field label={t('inventory.unit')}>
            <Select value={unit} onChange={(e) => setUnit(e.target.value as (typeof UNITS)[number])}>
              {UNITS.map((u) => (
                <option key={u} value={u}>{t(`inventory.units.${u}`)}</option>
              ))}
            </Select>
          </Field>
          <Field label={t('inventory.costPerUnit')}>
            <Input type="number" step="0.0001" value={cost} onChange={(e) => setCost(e.target.value)} />
          </Field>
          <Field label={t('inventory.reorderLevel')}>
            <Input type="number" step="0.001" value={reorder} onChange={(e) => setReorder(e.target.value)} />
          </Field>
          <Field label={t('inventory.current')}>
            <Input type="number" step="0.001" value={opening} onChange={(e) => setOpening(e.target.value)} />
          </Field>
        </div>
        <Button variant="primary" style={{ width: '100%' }} disabled={busy || !sku.trim() || !name.trim()} onClick={() => void createItem()}>
          {t('app.create')}
        </Button>
      </Dialog>

      {/* Recount */}
      <Dialog open={Boolean(adjustTarget)} onClose={() => setAdjustTarget(null)} title={`${t('inventory.adjust')} — ${adjustTarget?.name ?? ''}`}>
        {warehouseField}
        <Field label={`${t('inventory.countedQty')} (${adjustTarget ? t(`inventory.units.${adjustTarget.unit}`) : ''})`}>
          <Input type="number" step="0.001" value={countedQty} onChange={(e) => setCountedQty(e.target.value)} />
        </Field>
        <Field label={t('inventory.note')}>
          <Input value={note} onChange={(e) => setNote(e.target.value)} />
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={busy || !countedQty} onClick={() => void recount()}>
          {t('app.confirm')}
        </Button>
      </Dialog>

      {/* Waste */}
      <Dialog open={Boolean(wasteTarget)} onClose={() => setWasteTarget(null)} title={`${t('inventory.waste')} — ${wasteTarget?.name ?? ''}`}>
        {warehouseField}
        <Field label={t('inventory.wasteQty')}>
          <Input type="number" step="0.001" value={wasteQty} onChange={(e) => setWasteQty(e.target.value)} />
        </Field>
        <Field label={t('inventory.note')}>
          <Input value={note} onChange={(e) => setNote(e.target.value)} />
        </Field>
        <Button variant="danger" style={{ width: '100%' }} disabled={busy || !wasteQty} onClick={() => void waste()}>
          {t('app.confirm')}
        </Button>
      </Dialog>

      {/* Movements ledger */}
      <Dialog open={Boolean(movementsFor)} onClose={() => setMovementsFor(null)} title={`${t('inventory.movements')} — ${movementsFor?.name ?? ''}`} wide>
        <div style={{ maxHeight: 420, overflowY: 'auto' }}>
          {movements.map((m) => (
            <div key={m.id} className="ros-row ros-row--spread" style={{ padding: '8px 0', borderBottom: '1px solid var(--ros-border)' }}>
              <div className="ros-row" style={{ gap: 8 }}>
                <Badge tone={m.direction === 'in' ? 'success' : m.direction === 'out' ? 'danger' : 'warning'}>
                  {t(`inventory.${m.direction}`)}
                </Badge>
                <span className="ros-num" style={{ fontWeight: 600 }}>{parseFloat(m.quantity).toLocaleString()}</span>
                <span className="ros-muted" style={{ fontSize: 12 }}>{t(`inventory.${m.ref_type}`)}</span>
                <span className="ros-muted" style={{ fontSize: 12 }}>{warehouseCode(m.warehouse_id)}</span>
              </div>
              <span className="ros-muted ros-num" style={{ fontSize: 12 }}>
                {new Date(m.created_at).toLocaleString()}
              </span>
            </div>
          ))}
          {movements.length === 0 && <EmptyState message={t('inventory.movements')} />}
        </div>
      </Dialog>

      {/* Stock by warehouse (global total is the item's current_qty) */}
      <Dialog
        open={Boolean(stockFor)}
        onClose={() => setStockFor(null)}
        title={`${t('inventory.stockByWarehouse')} — ${stockFor?.name ?? ''}`}
        wide
      >
        {!stock ? (
          <Spinner />
        ) : (
          <>
            {stock.warehouses.map((w) => (
              <div
                key={w.warehouse_id}
                className="ros-row ros-row--spread"
                style={{ padding: '8px 0', borderBottom: '1px solid var(--ros-border)' }}
              >
                <span style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                  {w.code} · {w.name}
                  {w.is_default && <Badge>{t('warehouses.defaultWarehouse')}</Badge>}
                </span>
                <span className="ros-num" style={{ fontWeight: 700 }}>
                  {parseFloat(w.quantity).toLocaleString()}{' '}
                  {stockFor ? t(`inventory.units.${stockFor.unit}`) : ''}
                </span>
              </div>
            ))}
            <div className="ros-row ros-row--spread" style={{ paddingTop: 10, fontWeight: 700 }}>
              <span>{t('inventory.globalTotal')}</span>
              <span className="ros-num">
                {parseFloat(stock.total).toLocaleString()}{' '}
                {stockFor ? t(`inventory.units.${stockFor.unit}`) : ''}
              </span>
            </div>
          </>
        )}
      </Dialog>

      {/* Inter-warehouse transfer */}
      <Dialog
        open={Boolean(transferTarget)}
        onClose={() => setTransferTarget(null)}
        title={`${t('inventory.transferStock')} — ${transferTarget?.name ?? ''}`}
      >
        <Field label={t('inventory.fromWarehouse')}>
          <Select value={fromWh} onChange={(e) => setFromWh(e.target.value)}>
            {warehouses.map((w) => (
              <option key={w.id} value={w.id}>{w.code} · {w.name}</option>
            ))}
          </Select>
        </Field>
        <Field label={t('inventory.toWarehouse')}>
          <Select value={toWh} onChange={(e) => setToWh(e.target.value)}>
            <option value="">—</option>
            {warehouses
              .filter((w) => w.id !== fromWh)
              .map((w) => (
                <option key={w.id} value={w.id}>{w.code} · {w.name}</option>
              ))}
          </Select>
        </Field>
        <Field label={`${t('inventory.transferQty')} (${transferTarget ? t(`inventory.units.${transferTarget.unit}`) : ''})`}>
          <Input type="number" step="0.001" value={transferQty} onChange={(e) => setTransferQty(e.target.value)} />
        </Field>
        <Field label={t('inventory.note')}>
          <Input value={note} onChange={(e) => setNote(e.target.value)} />
        </Field>
        <Button
          variant="primary"
          style={{ width: '100%' }}
          disabled={busy || !fromWh || !toWh || !transferQty || parseFloat(transferQty) <= 0}
          onClick={() => void transferStock()}
        >
          <ArrowRightLeft size={14} style={{ marginInlineEnd: 6 }} />
          {t('app.confirm')}
        </Button>
      </Dialog>
    </div>
  );
}

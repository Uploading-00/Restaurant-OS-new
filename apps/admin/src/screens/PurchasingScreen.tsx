/**
 * Purchasing (Phase 5, purchasing.view / purchasing.manage): suppliers and
 * purchase orders with the full draft → sent → received lifecycle. Receiving
 * posts stock in-movements server-side; the UI only captures quantities.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { InventoryItem, PurchaseOrder, PurchaseOrderLine, Supplier } from '@ros/types';
import { Badge, Button, Card, Dialog, EmptyState, ErrorState, Field, Input, Select, Spinner, useToast } from '@ros/ui';

type Tab = 'pos' | 'suppliers';

interface PoDetail {
  order: PurchaseOrder;
  lines: PurchaseOrderLine[];
}

export function PurchasingScreen() {
  const { t } = useTranslation();
  const toast = useToast();
  const [tab, setTab] = useState<Tab>('pos');
  const [pos, setPos] = useState<PurchaseOrder[] | null>(null);
  const [suppliers, setSuppliers] = useState<Supplier[]>([]);

  // PO creation
  const [createOpen, setCreateOpen] = useState(false);
  const [supplierId, setSupplierId] = useState('');
  const [notes, setNotes] = useState('');
  const [lines, setLines] = useState<{ inventory_item_id: string; quantity: string; unit_cost: string }[]>([]);
  const [items, setItems] = useState<InventoryItem[]>([]);

  // Receive dialog
  const [detail, setDetail] = useState<PoDetail | null>(null);
  const [receiveQty, setReceiveQty] = useState<Record<string, string>>({});

  // Supplier dialog
  const [supplierOpen, setSupplierOpen] = useState(false);
  const [sName, setSName] = useState('');
  const [sPhone, setSPhone] = useState('');
  const [sEmail, setSEmail] = useState('');
  const [busy, setBusy] = useState(false);

  const [loadError, setLoadError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [poData, supData, itemData] = await Promise.all([
        api.get<{ items: PurchaseOrder[] }>('/purchase-orders?page_size=100'),
        api.get<{ items: Supplier[] }>('/suppliers'),
        api.get<{ items: InventoryItem[] }>('/inventory?page_size=200'),
      ]);
      setPos(poData.items);
      setSuppliers(supData.items);
      setItems(itemData.items.filter((i) => i.is_active));
      setLoadError(null);
    } catch (e) {
      // A failed initial fetch must not leave the screen on a spinner
      // forever — surface the error with a retry.
      setLoadError(e instanceof ApiClientError ? e.message : t('errors.network'));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const openDetail = async (po: PurchaseOrder) => {
    try {
      const data = await api.get<PoDetail>(`/purchase-orders/${po.id}`);
      setDetail(data);
      setReceiveQty({});
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    }
  };

  const createPo = async () => {
    setBusy(true);
    try {
      await api.post('/purchase-orders', {
        supplier_id: supplierId,
        notes: notes || undefined,
        items: lines.map((l) => ({
          inventory_item_id: l.inventory_item_id,
          quantity: l.quantity,
          unit_cost: l.unit_cost,
        })),
      });
      toast(`${t('purchasing.newPo')} ✓`, 'success');
      setCreateOpen(false);
      setLines([]);
      setNotes('');
      setSupplierId('');
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  const sendPo = async (po: PurchaseOrder) => {
    try {
      await api.post(`/purchase-orders/${po.id}/send`, {});
      await load();
      toast(t('purchasing.sendPo') + ' ✓', 'success');
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    }
  };

  const cancelPo = async (po: PurchaseOrder) => {
    try {
      await api.post(`/purchase-orders/${po.id}/cancel`, { reason: 'cancelled from admin UI' });
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    }
  };

  const receivePo = async () => {
    if (!detail) return;
    const payload = detail.lines
      .filter((l) => parseFloat(receiveQty[l.id] ?? '0') > 0)
      .map((l) => ({ po_item_id: l.id, quantity: receiveQty[l.id] }));
    if (payload.length === 0) {
      toast(t('inventory.quantity'), 'error');
      return;
    }
    setBusy(true);
    try {
      await api.post(`/purchase-orders/${detail.order.id}/receive`, { lines: payload });
      toast(t('purchasing.receive') + ' ✓', 'success');
      setDetail(null);
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  const createSupplier = async () => {
    setBusy(true);
    try {
      await api.post('/suppliers', { name: sName.trim(), phone: sPhone || undefined, email: sEmail || undefined });
      toast(`${t('purchasing.addSupplier')} ✓`, 'success');
      setSupplierOpen(false);
      setSName(''); setSPhone(''); setSEmail('');
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  const statusTone = (s: PurchaseOrder['status']) =>
    s === 'received' ? 'success' : s === 'sent' ? 'primary' : s === 'cancelled' ? 'danger' : 'warning';

  return (
    <div className="ros-anim-in">
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14, flexWrap: 'wrap' }}>
        <h1 className="ros-page-title" style={{ margin: 0 }}>{t('purchasing.title')}</h1>
        <div className="ros-row">
          <Button className={tab === 'pos' ? 'ros-btn--primary' : ''} onClick={() => setTab('pos')}>
            {t('purchasing.pos')}
          </Button>
          <Button className={tab === 'suppliers' ? 'ros-btn--primary' : ''} onClick={() => setTab('suppliers')}>
            {t('purchasing.suppliers')}
          </Button>
          {tab === 'pos' ? (
            <Button variant="primary" onClick={() => setCreateOpen(true)}>
              + {t('purchasing.newPo')}
            </Button>
          ) : (
            <Button variant="primary" onClick={() => setSupplierOpen(true)}>
              + {t('purchasing.addSupplier')}
            </Button>
          )}
        </div>
      </div>

      <div className="ros-kpi__label" style={{ marginBottom: 12 }}>
        {t('purchasing.costNote')}
      </div>

      {loadError && pos === null ? (
        <ErrorState message={loadError} onRetry={() => void load()} retryLabel={t('app.retry')} />
      ) : pos === null ? (
        <Spinner />
      ) : tab === 'pos' ? (
        pos.length === 0 ? (
          <EmptyState message={t('purchasing.pos')} />
        ) : (
          <Card>
            {pos.map((po) => (
              <div key={po.id} className="ros-row ros-row--spread" style={{ padding: '12px 0', borderBottom: '1px solid var(--ros-border)' }}>
                <div style={{ cursor: 'pointer' }} onClick={() => void openDetail(po)}>
                  <strong className="ros-num">PO-{String(po.po_number).padStart(6, '0')}</strong>
                  <span style={{ marginInlineStart: 10 }}>{po.supplier_name}</span>
                  <div className="ros-muted ros-num" style={{ fontSize: 12, marginTop: 2 }}>
                    {parseFloat(po.total).toFixed(2)} SAR · {new Date(po.created_at).toLocaleDateString()}
                  </div>
                </div>
                <div className="ros-row" style={{ gap: 6 }}>
                  <Badge tone={statusTone(po.status)}>{t(`purchasing.${po.status}`)}</Badge>
                  {po.status === 'draft' && <Button className="ros-btn--sm" variant="primary" onClick={() => void sendPo(po)}>{t('purchasing.sendPo')}</Button>}
                  {po.status === 'sent' && <Button className="ros-btn--sm" variant="success" onClick={() => void openDetail(po)}>{t('purchasing.receive')}</Button>}
                  {(po.status === 'draft' || po.status === 'sent') && (
                    <Button className="ros-btn--sm ros-btn--danger" onClick={() => void cancelPo(po)}>{t('purchasing.cancelPo')}</Button>
                  )}
                </div>
              </div>
            ))}
          </Card>
        )
      ) : (
        <Card>
          {suppliers.length === 0 ? (
            <EmptyState message={t('purchasing.suppliers')} />
          ) : (
            suppliers.map((s) => (
              <div key={s.id} className="ros-row ros-row--spread" style={{ padding: '12px 0', borderBottom: '1px solid var(--ros-border)' }}>
                <div>
                  <strong>{s.name}</strong>
                  <div className="ros-muted" style={{ fontSize: 12 }}>
                    {s.phone} {s.email ? ` · ${s.email}` : ''}
                  </div>
                </div>
                <Badge tone={s.is_active ? 'success' : 'danger'}>{s.is_active ? '✓' : '✕'}</Badge>
              </div>
            ))
          )}
        </Card>
      )}

      {/* Create PO */}
      <Dialog open={createOpen} onClose={() => setCreateOpen(false)} title={t('purchasing.newPo')} wide>
        <Field label={t('purchasing.selectSupplier')}>
          <Select value={supplierId} onChange={(e) => setSupplierId(e.target.value)}>
            <option value="">—</option>
            {suppliers.map((s) => (
              <option key={s.id} value={s.id}>{s.name}</option>
            ))}
          </Select>
        </Field>
        <Field label={t('inventory.note')}>
          <Input value={notes} onChange={(e) => setNotes(e.target.value)} />
        </Field>

        <div className="ros-kpi__label" style={{ margin: '10px 0 6px' }}>{t('purchasing.lines')}</div>
        {lines.map((l, idx) => (
          <div key={idx} className="ros-row" style={{ gap: 8, marginBottom: 8, flexWrap: 'wrap' }}>
            <Select
              value={l.inventory_item_id}
              onChange={(e) => setLines((ls) => ls.map((x, i) => (i === idx ? { ...x, inventory_item_id: e.target.value } : x)))}
              style={{ flex: 2, minWidth: 160 }}
            >
              <option value="">—</option>
              {items.map((i) => (
                <option key={i.id} value={i.id}>{i.name}</option>
              ))}
            </Select>
            <Input
              type="number"
              step="0.001"
              placeholder={t('inventory.quantity')}
              value={l.quantity}
              onChange={(e) => setLines((ls) => ls.map((x, i) => (i === idx ? { ...x, quantity: e.target.value } : x)))}
              style={{ flex: 1, minWidth: 100 }}
            />
            <Input
              type="number"
              step="0.0001"
              placeholder={t('inventory.costPerUnit')}
              value={l.unit_cost}
              onChange={(e) => setLines((ls) => ls.map((x, i) => (i === idx ? { ...x, unit_cost: e.target.value } : x)))}
              style={{ flex: 1, minWidth: 110 }}
            />
            <Button className="ros-btn--sm ros-btn--danger" onClick={() => setLines((ls) => ls.filter((_, i) => i !== idx))}>✕</Button>
          </div>
        ))}
        <Button style={{ marginBottom: 12 }} onClick={() => setLines((ls) => [...ls, { inventory_item_id: '', quantity: '1', unit_cost: '0' }])}>
          + {t('purchasing.addItemLine')}
        </Button>

        <Button
          variant="primary"
          style={{ width: '100%' }}
          disabled={busy || !supplierId || lines.length === 0 || lines.some((l) => !l.inventory_item_id)}
          onClick={() => void createPo()}
        >
          {t('app.create')}
        </Button>
      </Dialog>

      {/* PO detail + receive */}
      <Dialog open={Boolean(detail)} onClose={() => setDetail(null)} title={detail ? `PO-${String(detail.order.po_number).padStart(6, '0')}` : ''} wide>
        {detail && (
          <>
            <div className="ros-row" style={{ gap: 10, marginBottom: 12 }}>
              <Badge tone={statusTone(detail.order.status)}>{t(`purchasing.${detail.order.status}`)}</Badge>
              <span>{detail.order.supplier_name}</span>
              <span className="ros-num ros-muted">{parseFloat(detail.order.total).toFixed(2)} SAR</span>
            </div>
            <div style={{ maxHeight: 320, overflowY: 'auto' }}>
              {detail.lines.map((l) => (
                <div key={l.id} className="ros-row ros-row--spread" style={{ padding: '8px 0', borderBottom: '1px solid var(--ros-border)', flexWrap: 'wrap' }}>
                  <div>
                    <strong>{l.item_name}</strong>
                    <div className="ros-muted ros-num" style={{ fontSize: 12 }}>
                      {t('purchasing.ordered')}: {parseFloat(l.quantity).toLocaleString()} {l.unit} · {t('purchasing.receivedQty')}: {parseFloat(l.received_quantity).toLocaleString()} · {l.unit_cost}
                    </div>
                  </div>
                  {detail.order.status === 'sent' && parseFloat(l.received_quantity) < parseFloat(l.quantity) && (
                    <Input
                      type="number"
                      step="0.001"
                      placeholder={t('purchasing.receiveQty')}
                      value={receiveQty[l.id] ?? ''}
                      onChange={(e) => setReceiveQty((q) => ({ ...q, [l.id]: e.target.value }))}
                      style={{ width: 130 }}
                    />
                  )}
                </div>
              ))}
            </div>
            {detail.order.status === 'sent' && (
              <Button variant="success" style={{ width: '100%', marginTop: 12 }} disabled={busy} onClick={() => void receivePo()}>
                {t('purchasing.receive')}
              </Button>
            )}
          </>
        )}
      </Dialog>

      {/* Supplier */}
      <Dialog open={supplierOpen} onClose={() => setSupplierOpen(false)} title={t('purchasing.addSupplier')}>
        <Field label={t('purchasing.supplierName')}>
          <Input value={sName} onChange={(e) => setSName(e.target.value)} />
        </Field>
        <Field label={t('purchasing.phone')}>
          <Input value={sPhone} onChange={(e) => setSPhone(e.target.value)} />
        </Field>
        <Field label={t('purchasing.email')}>
          <Input value={sEmail} onChange={(e) => setSEmail(e.target.value)} />
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={busy || !sName.trim()} onClick={() => void createSupplier()}>
          {t('app.create')}
        </Button>
      </Dialog>
    </div>
  );
}

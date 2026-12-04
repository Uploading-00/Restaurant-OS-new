/**
 * Purchasing (Phase 5, purchasing.view / purchasing.manage): suppliers and
 * purchase orders with the full draft → sent → received lifecycle. Receiving
 * posts stock in-movements server-side; the UI only captures quantities.
 *
 * This screen owns every fetch, every write and the form state; the lists and
 * the three dialogs in `./purchasing/` are presentational and take typed props.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { InventoryItem, PurchaseOrder, Supplier } from '@ros/types';
import { Button, EmptyState, ErrorState, Spinner, useToast } from '@ros/ui';
import { AddSupplierDialog } from './purchasing/AddSupplierDialog';
import { CreatePurchaseOrderDialog } from './purchasing/CreatePurchaseOrderDialog';
import { PurchaseOrderList } from './purchasing/PurchaseOrderList';
import { ReceivePurchaseOrderDialog } from './purchasing/ReceivePurchaseOrderDialog';
import { SupplierList } from './purchasing/SupplierList';
import type { PoDetail, PoLineDraft } from './purchasing/types';

type Tab = 'pos' | 'suppliers';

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
  const [lines, setLines] = useState<PoLineDraft[]>([]);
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
  const errorText = (e: unknown) =>
    e instanceof ApiClientError ? e.message : t('errors.network');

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
      toast(errorText(e), 'error');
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
      toast(errorText(e), 'error');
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
      toast(errorText(e), 'error');
    }
  };

  const cancelPo = async (po: PurchaseOrder) => {
    try {
      await api.post(`/purchase-orders/${po.id}/cancel`, { reason: 'cancelled from admin UI' });
      await load();
    } catch (e) {
      toast(errorText(e), 'error');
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
      toast(errorText(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const createSupplier = async () => {
    setBusy(true);
    try {
      await api.post('/suppliers', {
        name: sName.trim(),
        phone: sPhone || undefined,
        email: sEmail || undefined,
      });
      toast(`${t('purchasing.addSupplier')} ✓`, 'success');
      setSupplierOpen(false);
      setSName('');
      setSPhone('');
      setSEmail('');
      await load();
    } catch (e) {
      toast(errorText(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="ros-anim-in">
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14, flexWrap: 'wrap' }}>
        <h1 className="ros-page-title" style={{ margin: 0 }}>{t('purchasing.title')}</h1>
        <div className="ros-row">
          <Button className={tab === 'pos' ? 'ros-btn--primary' : ''} onClick={() => setTab('pos')}>
            {t('purchasing.pos')}
          </Button>
          <Button
            className={tab === 'suppliers' ? 'ros-btn--primary' : ''}
            onClick={() => setTab('suppliers')}
          >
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
          <PurchaseOrderList
            orders={pos}
            onOpen={(po) => void openDetail(po)}
            onSend={(po) => void sendPo(po)}
            onCancel={(po) => void cancelPo(po)}
          />
        )
      ) : (
        <SupplierList suppliers={suppliers} />
      )}

      <CreatePurchaseOrderDialog
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        suppliers={suppliers}
        items={items}
        supplierId={supplierId}
        onSupplierIdChange={setSupplierId}
        notes={notes}
        onNotesChange={setNotes}
        lines={lines}
        onLinesChange={setLines}
        busy={busy}
        onCreate={() => void createPo()}
      />

      <ReceivePurchaseOrderDialog
        detail={detail}
        onClose={() => setDetail(null)}
        receiveQty={receiveQty}
        onReceiveQtyChange={setReceiveQty}
        busy={busy}
        onConfirm={() => void receivePo()}
      />

      <AddSupplierDialog
        open={supplierOpen}
        onClose={() => setSupplierOpen(false)}
        name={sName}
        onNameChange={setSName}
        phone={sPhone}
        onPhoneChange={setSPhone}
        email={sEmail}
        onEmailChange={setSEmail}
        busy={busy}
        onCreate={() => void createSupplier()}
      />
    </div>
  );
}

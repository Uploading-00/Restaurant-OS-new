/**
 * Order editor (POS core): menu grid, cart with quantities and kitchen
 * notes, discounts (permission-gated), hold/resume, submit, split, merge,
 * transfer and checkout with idempotent payments (financial-integrity skill).
 *
 * This screen owns the order, the reference data, every write and the dialog
 * state; the panels and dialogs in `./order/` are presentational.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type {
  Category,
  Invoice,
  Modifier,
  Order,
  OrderItem,
  OrderStatus,
  PaymentMethod,
  Product,
  TableRow,
} from '@ros/types';
import { Badge, Button, useToast } from '@ros/ui';
import { formatMoney } from '@ros/i18n';
import { CancelDialog } from './order/CancelDialog';
import { CartPanel } from './order/CartPanel';
import { CheckoutDialog } from './order/CheckoutDialog';
import { DiscountDialog } from './order/DiscountDialog';
import { MenuPanel } from './order/MenuPanel';
import { MergeDialog } from './order/MergeDialog';
import { ModifierDialog } from './order/ModifierDialog';
import { NoteDialog } from './order/NoteDialog';
import { OrderActions } from './order/OrderActions';
import { ReceiptCard } from './order/ReceiptCard';
import { SplitDialog } from './order/SplitDialog';
import { STATUS_TONE } from './order/format';
import { TransferDialog } from './order/TransferDialog';

interface Props {
  order: Order;
  onOrderChanged: (order: Order) => void;
  onBack: () => void;
  /** Permissions from the server session; the UI only mirrors them. */
  permissions: string[];
}

export function OrderScreen({ order: initial, onOrderChanged, onBack, permissions }: Props) {
  const { t, i18n } = useTranslation();
  const toast = useToast();
  const can = (permission: string) => permissions.includes(permission);

  const [order, setOrder] = useState<Order>(initial);
  const [categories, setCategories] = useState<Category[]>([]);
  const [products, setProducts] = useState<Product[]>([]);
  const [tables, setTables] = useState<TableRow[]>([]);
  const [methods, setMethods] = useState<PaymentMethod[]>([]);
  const [activeCategory, setActiveCategory] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [lastInvoice, setLastInvoice] = useState<Invoice | null>(null);

  // dialogs
  const [discountOpen, setDiscountOpen] = useState(false);
  const [discountType, setDiscountType] = useState<'percentage' | 'fixed_amount'>('percentage');
  const [discountValue, setDiscountValue] = useState('');
  const [transferOpen, setTransferOpen] = useState(false);
  const [transferTarget, setTransferTarget] = useState('');
  const [splitOpen, setSplitOpen] = useState(false);
  const [splitQty, setSplitQty] = useState<Record<string, number>>({});
  const [mergeOpen, setMergeOpen] = useState(false);
  const [mergeSource, setMergeSource] = useState('');
  const [checkoutOpen, setCheckoutOpen] = useState(false);
  const [checkoutMethod, setCheckoutMethod] = useState<string>('');
  const [checkoutAmount, setCheckoutAmount] = useState('');
  // One idempotency key per checkout dialog: a double tap replays the same
  // payment instead of charging the guest twice (partial payments included).
  const paymentKey = useRef<string | null>(null);
  const [cancelOpen, setCancelOpen] = useState(false);
  const [cancelReason, setCancelReason] = useState('');
  const [noteItem, setNoteItem] = useState<OrderItem | null>(null);
  const [noteValue, setNoteValue] = useState('');

  useEffect(() => setOrder(initial), [initial]);

  useEffect(() => {
    void (async () => {
      try {
        const [cats, prods, tbls, pays] = await Promise.all([
          api.get<{ items: Category[] }>('/categories'),
          api.get<{ items: Product[] }>('/products?page_size=200'),
          api.get<{ items: TableRow[] }>('/tables'),
          api.get<{ items: PaymentMethod[] }>('/payment-methods'),
        ]);
        setCategories(cats.items.filter((c) => c.is_active));
        setProducts(prods.items.filter((p) => p.is_active));
        setTables(tbls.items);
        setMethods(pays.items);
        if (pays.items[0]) setCheckoutMethod(pays.items[0].id);
      } catch (e) {
        toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
      }
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const reload = useCallback(
    async () => {
      try {
        const fresh = await api.get<Order>(`/orders/${order.id}`);
        setOrder(fresh);
        onOrderChanged(fresh);
      } catch (e) {
        toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
      }
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [order.id],
  );

  useEffect(() => {
    const onRefresh = () => void reload();
    window.addEventListener('ros-refresh', onRefresh);
    return () => window.removeEventListener('ros-refresh', onRefresh);
  }, [reload]);

  const guard = (e: unknown): string => (e instanceof ApiClientError ? e.message : t('errors.network'));

  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      const msg = guard(e);
      toast(msg, 'error');
      if (e instanceof ApiClientError && e.code === 'STALE_VERSION') {
        await reload();
        toast(t('order.versionConflict'), 'info');
      }
    } finally {
      setBusy(false);
    }
  };

  // Modifier picker: products with modifiers ask before landing in the cart.
  // Details are cached per product so repeated taps stay one request.
  const [modProduct, setModProduct] = useState<Product | null>(null);
  const [modOptions, setModOptions] = useState<Modifier[]>([]);
  const [modPick, setModPick] = useState<Record<string, boolean>>({});
  const detailCache = useRef<Map<string, Modifier[]>>(new Map());

  const fetchProductModifiers = async (productId: string): Promise<Modifier[]> => {
    const cached = detailCache.current.get(productId);
    if (cached) return cached;
    const detail = await api.get<{ product: Product; modifiers: Modifier[] }>(
      `/products/${productId}`,
    );
    detailCache.current.set(productId, detail.modifiers);
    return detail.modifiers;
  };

  const postItem = async (productId: string, modifierIds: string[]) => {
    await run(async () => {
      const fresh = await api.post<Order>(`/orders/${order.id}/items`, {
        items: [{ product_id: productId, quantity: 1, modifier_ids: modifierIds }],
        expected_version: order.version,
      });
      setOrder(fresh);
      onOrderChanged(fresh);
    });
  };

  const addItem = (product: Product) => {
    if (busy) return;
    void (async () => {
      let options: Modifier[];
      try {
        options = (await fetchProductModifiers(product.id)).filter((m) => m.is_active);
      } catch {
        options = []; // degrade to plain add; the server still validates
      }
      if (options.length === 0) {
        await postItem(product.id, []);
        return;
      }
      setModPick(Object.fromEntries(options.map((m) => [m.id, false])));
      setModOptions(options);
      setModProduct(product);
    })();
  };

  const confirmModifiers = (product: Product) => {
    const modifierIds = modOptions.filter((m) => modPick[m.id]).map((m) => m.id);
    setModProduct(null);
    void postItem(product.id, modifierIds);
  };

  // Stable identity for memoized cards: the latest addItem without breaking
  // React.memo prop equality across re-renders.
  const addItemRef = useRef(addItem);
  addItemRef.current = addItem;
  const addItemStable = useCallback((p: Product) => addItemRef.current(p), []);

  const changeQty = (itemId: string, delta: number) => {
    if (busy) return;
    void run(async () => {
      const item = order.items.find((i) => i.id === itemId);
      if (!item) return;
      const newQty = item.quantity + delta;
      if (newQty <= 0) return;
      const fresh = await api.patch<Order>(`/orders/${order.id}/items/${itemId}`, {
        quantity: newQty,
        expected_version: order.version,
      });
      setOrder(fresh);
      onOrderChanged(fresh);
    });
  };

  const transition = (action: 'submit' | 'hold' | 'resume' | 'complete') => {
    void run(async () => {
      const fresh = await api.post<Order>(`/orders/${order.id}/${action}`, { expected_version: order.version });
      setOrder(fresh);
      onOrderChanged(fresh);
    });
  };

  const applyDiscount = () => {
    const value = Number(discountValue);
    if (!Number.isFinite(value) || value <= 0) return;
    if (discountType === 'percentage' && value > 100) return;
    if (discountType === 'fixed_amount' && value > parseFloat(order.due_total)) return;
    void run(async () => {
      await api.post(
        `/orders/${order.id}/discounts`,
        { discount_type: discountType, value: discountValue, name: discountType === 'percentage' ? t('order.percentage') : t('order.fixed') },
        undefined,
      );
      await reload();
      setDiscountOpen(false);
      setDiscountValue('');
      toast(t('order.applyDiscount') + ' ✓', 'success');
    });
  };

  const doTransfer = () => {
    void run(async () => {
      await api.post(`/orders/${order.id}/transfer`, { to_table_id: transferTarget, expected_version: order.version });
      await reload();
      setTransferOpen(false);
      toast(t('order.transfer') + ' ✓', 'success');
    });
  };

  const doSplit = () => {
    const items = Object.entries(splitQty)
      .filter(([, qty]) => qty > 0)
      .map(([order_item_id, quantity]) => ({ order_item_id, quantity }));
    if (items.length === 0) return;
    void run(async () => {
      await api.post(`/orders/${order.id}/split`, { items });
      await reload();
      setSplitOpen(false);
      toast(t('order.split') + ' ✓', 'success');
    });
  };

  const doMerge = () => {
    void run(async () => {
      await api.post(`/orders/${order.id}/merge`, { source_order_id: mergeSource });
      await reload();
      setMergeOpen(false);
      toast(t('order.merge') + ' ✓', 'success');
    });
  };

  const voidItem = (item: OrderItem) => {
    if (!window.confirm(`${t('order.voidItem')} — ${item.product_name}?`)) return;
    void run(async () => {
      await api.post(`/orders/${order.id}/items/${item.id}/void`);
      await reload();
      toast(t('order.voided'), 'success');
    });
  };

  const openNote = (item: OrderItem) => {
    setNoteItem(item);
    setNoteValue(item.notes ?? '');
  };

  const saveNote = () => {
    if (!noteItem) return;
    void run(async () => {
      const fresh = await api.patch<Order>(`/orders/${order.id}/items/${noteItem.id}`, {
        notes: noteValue.trim(),
        expected_version: order.version,
      });
      setOrder(fresh);
      onOrderChanged(fresh);
      setNoteItem(null);
      toast(t('order.notesSaved'), 'success');
    });
  };

  const doCancel = () => {
    setCancelOpen(false);
    void run(async () => {
      await api.post(`/orders/${order.id}/cancel`, { reason: cancelReason, expected_version: order.version });
      toast(t('order.cancelled'), 'success');
      onBack();
    });
  };

  const openCheckout = () => {
    paymentKey.current = crypto.randomUUID();
    setCheckoutAmount(order.due_total);
    setCheckoutOpen(true);
  };

  const closeCheckout = () => {
    setCheckoutOpen(false);
    paymentKey.current = null;
  };

  const confirmPayment = () => {
    if (busy) return;
    if (!paymentKey.current) paymentKey.current = crypto.randomUUID();
    void run(async () => {
      const result = await api.post<{
        invoice_id: string | null;
        invoice_number: string | null;
        order_status: OrderStatus;
        replayed: boolean;
      }>(`/orders/${order.id}/payments`, {
        payment_method_id: checkoutMethod,
        amount: checkoutAmount,
        idempotency_key: paymentKey.current,
      });
      if (result.invoice_id && result.invoice_number) {
        const invoice = await api.get<Invoice>(`/invoices/${result.invoice_id}`);
        setLastInvoice(invoice);
      }
      await reload();
      closeCheckout();
      toast(
        result.replayed
          ? t('checkout.alreadyPaid')
          : result.order_status === 'completed'
            ? t('checkout.paidFully')
            : t('checkout.partial'),
        'success',
      );
    });
  };

  const dueAmount = useMemo(() => parseFloat(order.due_total || '0'), [order.due_total]);
  const [productQuery, setProductQuery] = useState('');
  const searchRef = useRef<HTMLInputElement>(null);
  const filteredProducts = useMemo(() => {
    const base = activeCategory ? products.filter((p) => p.category_id === activeCategory) : products;
    const q = productQuery.trim().toLowerCase();
    if (!q) return base;
    return base.filter((p) => p.name.toLowerCase().includes(q) || p.sku.toLowerCase().includes(q));
  }, [products, activeCategory, productQuery]);

  // "/" focuses the product search (POS keyboard path for cashiers).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === '/' && document.activeElement?.tagName !== 'INPUT') {
        e.preventDefault();
        searchRef.current?.focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
  // Follow the active locale: the i18n default ('ar') applied Arabic-locale
  // formatting even for English users.
  const money = (v: string) => formatMoney(v, order.currency, i18n.language);
  const editable = order.status === 'draft' || order.status === 'held' || order.status === 'submitted';

  return (
    <div style={{ display: 'grid', gridTemplateColumns: '1fr 360px', gap: 14, padding: '20px 20px 64px' }}>
      {/* ---------------------------- Menu ------------------------------ */}
      <div>
        <div className="ros-row ros-row--spread" style={{ marginBottom: 10 }}>
          <div className="ros-row">
            <Button className="ros-btn--ghost" onClick={onBack}>←</Button>
            <h2 style={{ margin: 0 }}>{t('order.title', { number: order.order_number })}</h2>
            <Badge tone={STATUS_TONE[order.status]}>{t(`order.${order.status}`)}</Badge>
          </div>
        </div>

        <MenuPanel
          categories={categories}
          activeCategory={activeCategory}
          onCategory={setActiveCategory}
          products={filteredProducts}
          productQuery={productQuery}
          onProductQuery={setProductQuery}
          searchRef={searchRef}
          money={money}
          editable={editable}
          busy={busy}
          onPick={addItemStable}
        />

        <ModifierDialog
          product={modProduct}
          options={modOptions}
          picked={modPick}
          onToggle={(id, checked) => setModPick({ ...modPick, [id]: checked })}
          onClose={() => setModProduct(null)}
          money={money}
          busy={busy}
          onConfirm={() => modProduct && confirmModifiers(modProduct)}
        />
      </div>

      {/* ---------------------------- Cart ------------------------------ */}
      <div style={{ position: 'sticky', top: 12, alignSelf: 'start' }}>
        <CartPanel
          order={order}
          editable={editable}
          busy={busy}
          can={can}
          money={money}
          onChangeQty={changeQty}
          onOpenNote={openNote}
          onVoidItem={voidItem}
        />

        <OrderActions
          order={order}
          busy={busy}
          can={can}
          money={money}
          onTransition={transition}
          onCheckout={openCheckout}
          onDiscount={() => setDiscountOpen(true)}
          onSplit={() => setSplitOpen(true)}
          onTransfer={() => setTransferOpen(true)}
          onMerge={() => setMergeOpen(true)}
          onCancel={() => setCancelOpen(true)}
        />

        {lastInvoice && (
          <ReceiptCard
            invoice={lastInvoice}
            onPrint={() => window.print()}
            onPrintServer={() => {
              void api
                .post('/print/jobs', { kind: 'receipt', invoice_id: lastInvoice.id, order_id: order.id })
                .then(() => toast(t('printing.sent'), 'success'))
                .catch((e) => toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error'));
            }}
          />
        )}
      </div>

      {/* --------------------------- Dialogs ---------------------------- */}
      <DiscountDialog
        open={discountOpen}
        onClose={() => setDiscountOpen(false)}
        type={discountType}
        onType={setDiscountType}
        value={discountValue}
        onValue={setDiscountValue}
        busy={busy}
        onApply={applyDiscount}
      />

      <TransferDialog
        open={transferOpen}
        onClose={() => setTransferOpen(false)}
        tables={tables}
        currentTableId={order.table_id}
        target={transferTarget}
        onTarget={setTransferTarget}
        onConfirm={doTransfer}
      />

      <SplitDialog
        open={splitOpen}
        onClose={() => setSplitOpen(false)}
        order={order}
        splitQty={splitQty}
        onSplitQty={setSplitQty}
        onConfirm={doSplit}
      />

      <MergeDialog
        open={mergeOpen}
        onClose={() => setMergeOpen(false)}
        source={mergeSource}
        onSource={setMergeSource}
        onConfirm={doMerge}
      />

      <CheckoutDialog
        open={checkoutOpen}
        onClose={closeCheckout}
        methods={methods}
        method={checkoutMethod}
        onMethod={setCheckoutMethod}
        amount={checkoutAmount}
        onAmount={setCheckoutAmount}
        dueTotal={order.due_total}
        dueAmount={dueAmount}
        money={money}
        busy={busy}
        onConfirm={confirmPayment}
      />

      <NoteDialog
        open={Boolean(noteItem)}
        onClose={() => setNoteItem(null)}
        value={noteValue}
        onValue={setNoteValue}
        busy={busy}
        onSave={saveNote}
      />

      <CancelDialog
        open={cancelOpen}
        onClose={() => setCancelOpen(false)}
        reason={cancelReason}
        onReason={setCancelReason}
        onConfirm={doCancel}
      />
    </div>
  );
}

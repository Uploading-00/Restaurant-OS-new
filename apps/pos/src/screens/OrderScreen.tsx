/**
 * Order editor (POS core): menu grid, cart with quantities and kitchen
 * notes, discounts (permission-gated), hold/resume, submit, split, merge,
 * transfer and checkout with idempotent payments (financial-integrity skill).
 */
import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { Category, Invoice, Modifier, Order, OrderItem, OrderStatus, PaymentMethod, Product, TableRow } from '@ros/types';
import { Badge, Button, Card, Dialog, EmptyState, Field, Input, Select, Textarea, useToast } from '@ros/ui';
import { formatMoney } from '@ros/i18n';

interface Props {
  order: Order;
  onOrderChanged: (order: Order) => void;
  onBack: () => void;
  /** Permissions from the server session; the UI only mirrors them. */
  permissions: string[];
}

const STATUS_TONE: Record<OrderStatus, 'default' | 'warning' | 'primary' | 'success' | 'danger'> = {
  draft: 'default',
  held: 'warning',
  submitted: 'primary',
  completed: 'success',
  cancelled: 'danger',
};

/** Memoized menu tile: with ~200 products, parent re-renders (dialogs, cart
 *  ticks) must not re-render every card. `price` is precomputed; `onPick`
 *  stays stable via a ref at the call site. */
const ProductCard = React.memo(function ProductCard({ product, price, disabled, onPick }: {
  product: Product;
  price: string;
  disabled: boolean;
  onPick: (p: Product) => void;
}) {
  return (
    <button
      className="ros-card"
      style={{ cursor: 'pointer', textAlign: 'start', padding: 12 }}
      disabled={disabled}
      onClick={() => onPick(product)}
    >
      <div style={{ fontWeight: 600 }}>{product.name}</div>
      <div style={{ color: 'var(--ros-primary)', marginTop: 4 }}>{price}</div>
    </button>
  );
});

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

        <div className="ros-row" style={{ flexWrap: 'wrap', marginBottom: 12 }}>
          <button className={`ros-btn ros-btn--sm ${!activeCategory ? 'ros-btn--primary' : ''}`} onClick={() => setActiveCategory(null)}>
            {t('app.all')}
          </button>
          {categories.map((c) => (
            <button
              key={c.id}
              className={`ros-btn ros-btn--sm ${activeCategory === c.id ? 'ros-btn--primary' : ''}`}
              onClick={() => setActiveCategory(c.id)}
            >
              {c.name}
            </button>
          ))}
          <Input
            ref={searchRef}
            placeholder={`${t('app.search')} — /`}
            aria-label={t('app.search')}
            value={productQuery}
            onChange={(e) => setProductQuery(e.target.value)}
            style={{ marginInlineStart: 'auto', maxWidth: 220 }}
          />
        </div>

        <div className="ros-grid" style={{ gridTemplateColumns: 'repeat(auto-fill, minmax(140px, 1fr))' }}>
          {filteredProducts.map((p) => (
            <ProductCard
              key={p.id}
              product={p}
              price={money(p.price)}
              disabled={!editable || busy}
              onPick={addItemStable}
            />
          ))}
        </div>

        {/* Modifier picker: shown before the item lands in the cart */}
        <Dialog
          open={modProduct !== null}
          onClose={() => setModProduct(null)}
          title={modProduct?.name ?? ''}
        >
          {modOptions.map((m) => (
            <label
              key={m.id}
              className="ros-row ros-row--spread"
              style={{ padding: '8px 0', borderBottom: '1px solid var(--ros-border)', fontSize: 15 }}
            >
              <span className="ros-row" style={{ gap: 10 }}>
                <input
                  type="checkbox"
                  checked={Boolean(modPick[m.id])}
                  onChange={(e) => setModPick({ ...modPick, [m.id]: e.target.checked })}
                />
                {m.name}
              </span>
              <span className="ros-num" style={{ color: 'var(--ros-primary)' }}>
                +{money(m.price)}
              </span>
            </label>
          ))}
          <Button
            variant="primary"
            style={{ width: '100%', marginTop: 14 }}
            disabled={busy || !modProduct}
            onClick={() => modProduct && confirmModifiers(modProduct)}
          >
            {t('order.addItem')}
          </Button>
        </Dialog>
      </div>

      {/* ---------------------------- Cart ------------------------------ */}
      <div style={{ position: 'sticky', top: 12, alignSelf: 'start' }}>
        <Card style={{ maxHeight: 'calc(100vh - 210px)', overflowY: 'auto' }}>
          {order.items.length === 0 && <EmptyState message={t('order.empty')} />}
          {order.items.map((item) => (
            <div key={item.id} className="ros-row ros-row--spread" style={{ padding: '6px 0', borderBottom: '1px solid var(--ros-border)' }}>
              <div>
                <div style={{ fontWeight: 600 }}>{item.product_name}</div>
                <div style={{ color: 'var(--ros-text-muted)', fontSize: 12 }}>
                  {money(item.unit_price)} × {item.quantity} = {money(item.line_total)}
                </div>
                {item.modifiers && item.modifiers.length > 0 && (
                  <div style={{ color: 'var(--ros-primary)', fontSize: 11.5 }}>
                    {item.modifiers.map((m) => `+ ${m.name} (${money(m.price)})`).join(' · ')}
                  </div>
                )}
                {item.notes && (
                  <div style={{ color: 'var(--ros-warning)', fontSize: 11.5 }}>✎ {item.notes}</div>
                )}
              </div>
              {editable && (
                <div className="ros-row">
                  <Button size="sm" onClick={() => changeQty(item.id, -1)} disabled={busy}>−</Button>
                  <strong style={{ minWidth: 22, textAlign: 'center' }}>{item.quantity}</strong>
                  <Button size="sm" onClick={() => changeQty(item.id, +1)} disabled={busy}>+</Button>
                  <Button
                    size="sm"
                    aria-label={`${t('order.notes')} ${item.product_name}`}
                    title={t('order.notes')}
                    onClick={() => openNote(item)}
                  >
                    ✎
                  </Button>
                  {can('orders.edit') &&
                    (item.status !== 'sent' || can('orders.void')) && (
                      <Button
                        size="sm"
                        className="ros-btn--danger"
                        aria-label={`${t('order.voidItem')} ${item.product_name}`}
                        title={t('order.voidItem')}
                        onClick={() => voidItem(item)}
                        disabled={busy}
                      >
                        🗑
                      </Button>
                    )}
                </div>
              )}
            </div>
          ))}

          <div style={{ marginTop: 12, fontSize: 13 }}>
            <div className="ros-row ros-row--spread"><span>{t('order.subtotal')}</span><span>{money(order.subtotal)}</span></div>
            {parseFloat(order.discount_total) > 0 && (
              <div className="ros-row ros-row--spread" style={{ color: 'var(--ros-warning)' }}>
                <span>{t('order.discountTotal')}</span><span>− {money(order.discount_total)}</span>
              </div>
            )}
            {parseFloat(order.tax_total) > 0 && (
              <div className="ros-row ros-row--spread"><span>{t('order.tax')}</span><span>{money(order.tax_total)}</span></div>
            )}
            <div className="ros-row ros-row--spread" style={{ fontSize: 16, fontWeight: 700, marginTop: 6 }}>
              <span>{t('order.total')}</span><span>{money(order.total)}</span>
            </div>
            {parseFloat(order.paid_total) > 0 && (
              <>
                <div className="ros-row ros-row--spread" style={{ color: 'var(--ros-success)' }}>
                  <span>{t('order.paid')}</span><span>{money(order.paid_total)}</span>
                </div>
                <div className="ros-row ros-row--spread">
                  <span>{t('order.due')}</span><span>{money(order.due_total)}</span>
                </div>
              </>
            )}
          </div>
        </Card>

        {/* Actions */}
        <Card style={{ marginTop: 12 }}>
          <div className="ros-grid" style={{ gridTemplateColumns: '1fr 1fr' }}>
            {order.status === 'held' ? (
              <Button variant="primary" onClick={() => transition('resume')}>{t('order.resume')}</Button>
            ) : (
              order.status === 'draft' && (
                <Button onClick={() => transition('hold')} disabled={busy}>{t('order.hold')}</Button>
              )
            )}
            {(order.status === 'draft' || order.status === 'held') && (
              <Button variant="primary" onClick={() => transition('submit')} disabled={busy || order.items.length === 0}>
                {t('order.submit')} →
              </Button>
            )}
            {order.status === 'submitted' && (
              <Button variant="success" style={{ gridColumn: '1 / -1' }} onClick={openCheckout}>
                💳 {t('order.checkout')} · {money(order.due_total)}
              </Button>
            )}
            {editable && (
              <>
                {can('orders.discount') && (
                  <Button onClick={() => setDiscountOpen(true)}>{t('order.discount')}</Button>
                )}
                {can('orders.edit') && (
                  <>
                    <Button onClick={() => setSplitOpen(true)}>{t('order.split')}</Button>
                    <Button onClick={() => setTransferOpen(true)} disabled={!order.table_id}>{t('order.transfer')}</Button>
                    <Button onClick={() => setMergeOpen(true)}>{t('order.merge')}</Button>
                  </>
                )}
                {can('orders.cancel') && (
                  <Button variant="danger" style={{ gridColumn: '1 / -1' }} onClick={() => setCancelOpen(true)}>
                    {t('order.cancelOrder')}
                  </Button>
                )}
              </>
            )}
          </div>
        </Card>

        {/* Receipt / last invoice */}
        {lastInvoice && (
          <Card title={`${t('checkout.receipt')} ${lastInvoice.invoice_number}`} style={{ marginTop: 12 }}>
            <div className="ros-print-area" style={{ fontSize: 12 }}>
              {lastInvoice.items.map((it, idx) => (
                <div key={idx} className="ros-row ros-row--spread">
                  <span>{it.quantity} × {it.name}</span>
                  <span>{it.line_total}</span>
                </div>
              ))}
              <hr />
              <div className="ros-row ros-row--spread"><strong>{t('order.total')}</strong><strong>{lastInvoice.total}</strong></div>
            </div>
            <div className="ros-row" style={{ gap: 8, marginTop: 10 }}>
              <Button className="ros-btn--sm" onClick={() => window.print()}>
                🖨 {t('checkout.print')}
              </Button>
              {/* Phase 4: server-side ESC/POS receipt job (spool or LAN printer). */}
              <Button
                className="ros-btn--sm"
                variant="primary"
                onClick={() => {
                  void api
                    .post('/print/jobs', { kind: 'receipt', invoice_id: lastInvoice.id, order_id: order.id })
                    .then(() => toast(t('printing.sent'), 'success'))
                    .catch((e) => toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error'));
                }}
              >
                ⏚ {t('printing.printReceipt')}
              </Button>
            </div>
          </Card>
        )}
      </div>

      {/* --------------------------- Dialogs ---------------------------- */}
      <Dialog open={discountOpen} onClose={() => setDiscountOpen(false)} title={t('order.discount')}>
        <Field label={t('order.discountType')}>
          <Select value={discountType} onChange={(e) => setDiscountType(e.target.value as 'percentage' | 'fixed_amount')}>
            <option value="percentage">{t('order.percentage')} %</option>
            <option value="fixed_amount">{t('order.fixed')}</option>
          </Select>
        </Field>
        <Field label={t('order.value')}>
          <Input inputMode="decimal" value={discountValue} onChange={(e) => setDiscountValue(e.target.value)} />
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={busy || !discountValue} onClick={applyDiscount}>
          {t('order.applyDiscount')}
        </Button>
      </Dialog>

      <Dialog open={transferOpen} onClose={() => setTransferOpen(false)} title={t('order.transfer')}>
        <Field label={t('nav.tables')}>
          <Select value={transferTarget} onChange={(e) => setTransferTarget(e.target.value)}>
            <option value="">—</option>
            {tables
              .filter((tb) => tb.id !== order.table_id && tb.status !== 'occupied' && tb.status !== 'out_of_service')
              .map((tb) => (
                <option key={tb.id} value={tb.id}>{tb.name}</option>
              ))}
          </Select>
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={!transferTarget} onClick={doTransfer}>
          {t('order.transfer')}
        </Button>
      </Dialog>

      <Dialog open={splitOpen} onClose={() => setSplitOpen(false)} title={t('order.split')} wide>
        {order.items.map((item) => (
          <div key={item.id} className="ros-row ros-row--spread" style={{ marginBottom: 8 }}>
            <span>{item.product_name} <span style={{ color: 'var(--ros-text-muted)' }}>({item.quantity})</span></span>
            <Input
              type="number"
              min={0}
              max={item.quantity}
              value={splitQty[item.id] ?? 0}
              onChange={(e) => setSplitQty({ ...splitQty, [item.id]: Math.min(item.quantity, Number(e.target.value)) })}
              style={{ width: 90 }}
            />
          </div>
        ))}
        <Button variant="primary" style={{ width: '100%' }} onClick={doSplit}>{t('order.split')}</Button>
      </Dialog>

      <Dialog open={mergeOpen} onClose={() => setMergeOpen(false)} title={t('order.merge')}>
        <Field label={t('order.mergeSource')}>
          <Input value={mergeSource} onChange={(e) => setMergeSource(e.target.value)} placeholder="order id" />
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={!mergeSource} onClick={doMerge}>
          {t('order.merge')}
        </Button>
      </Dialog>

      <Dialog open={checkoutOpen} onClose={closeCheckout} title={t('checkout.title')}>
        <Field label={t('checkout.method')}>
          <Select value={checkoutMethod} onChange={(e) => setCheckoutMethod(e.target.value)}>
            {methods.map((m) => (
              <option key={m.id} value={m.id}>{m.name}</option>
            ))}
          </Select>
        </Field>
        <Field label={`${t('checkout.amount')} (${money(order.due_total)})`}>
          <Input inputMode="decimal" value={checkoutAmount} onChange={(e) => setCheckoutAmount(e.target.value)} />
        </Field>
        {parseFloat(checkoutAmount || '0') > dueAmount && (
          <div style={{ color: 'var(--ros-danger)', fontSize: 12, marginBottom: 8 }}>{t('checkout.overpay')}</div>
        )}
        <Button
          variant="success"
          size="lg"
          style={{ width: '100%' }}
          disabled={
            busy ||
            !checkoutMethod ||
            parseFloat(checkoutAmount || '0') <= 0 ||
            parseFloat(checkoutAmount || '0') > dueAmount
          }
          onClick={confirmPayment}
        >
          {busy ? t('app.loading') : t('checkout.confirmPayment')}
        </Button>
      </Dialog>

      <Dialog open={Boolean(noteItem)} onClose={() => setNoteItem(null)} title={t('order.kitchenNotes')}>
        <Field label={t('order.notes')}>
          <Textarea value={noteValue} onChange={(e) => setNoteValue(e.target.value)} rows={3} />
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={busy} onClick={saveNote}>
          {t('app.save')}
        </Button>
      </Dialog>

      <Dialog open={cancelOpen} onClose={() => setCancelOpen(false)} title={t('order.cancelOrder')}>
        <Field label={t('order.cancelReason')}>
          <Textarea value={cancelReason} onChange={(e) => setCancelReason(e.target.value)} />
        </Field>
        <Button variant="danger" style={{ width: '100%' }} disabled={!cancelReason.trim()} onClick={doCancel}>
          {t('order.cancelOrder')}
        </Button>
      </Dialog>
    </div>
  );
}

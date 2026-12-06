/**
 * Restaurant OS — QR Menu (Product Scope v1.1, Workstream 2).
 *
 * Customer order channel: scan → browse the menu → build a cart (with
 * modifiers and notes) → submit ONE unpaid order to the unified order lane →
 * see the reference + live status. NO payment here — collection happens at
 * the POS/cashier (approved decision, scope §1).
 *
 * Channel context rides on the QR code URL (flexible for the pending owner
 * decision, scope §2.4):
 *   ?server=http://host:8080  — server address (baked into the code)
 *   &table=<uuid>             — per-table binding (mode A); absent = general
 */
import { StrictMode, useEffect, useMemo, useState, type ReactNode } from 'react';
import ReactDOM from 'react-dom/client';
import { useTranslation } from 'react-i18next';
// The screens style themselves with the shared "Showake" classes (ros-card,
// ros-btn, …) — the stylesheet itself must be imported explicitly or the
// built bundle ships unstyled HTML.
import '@ros/ui/styles.css';
import { createI18n, detectLanguage, formatMoney, setLanguage, type Language } from '@ros/i18n';
import {
  createDeviceOrder,
  devicePending,
  ensureDevice,
  loadMenu,
  orderStatus,
  serverUrl,
  type MenuBundle,
  type MenuItem,
} from './device-client';

const i18n = createI18n();
setLanguage(i18n, detectLanguage());

interface CartLine {
  productId: string;
  name: string;
  unitBase: string;
  quantity: number;
  notes?: string;
  modifiers: { id: string; name: string; price: string }[];
}

const STAGE = {
  loading: 'loading',
  pending: 'pending',
  menu: 'menu',
  done: 'done',
  error: 'error',
} as const;
type Stage = (typeof STAGE)[keyof typeof STAGE];

function lineTotal(line: CartLine): number {
  const mods = line.modifiers.reduce((sum, m) => sum + parseFloat(m.price || '0'), 0);
  return (parseFloat(line.unitBase) + mods) * line.quantity;
}

function App() {
  const { t, i18n } = useTranslation();
  const [stage, setStage] = useState<Stage>(STAGE.loading);
  const [bundle, setBundle] = useState<MenuBundle | null>(null);
  const [activeCategory, setActiveCategory] = useState<string | null>(null);
  const [cart, setCart] = useState<CartLine[]>([]);
  const [detail, setDetail] = useState<MenuItem | null>(null);
  const [detailMods, setDetailMods] = useState<string[]>([]);
  const [note, setNote] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [placed, setPlaced] = useState<{ id: string; orderNumber: number; status: string } | null>(null);
  const tableId = useMemo(() => new URLSearchParams(location.search).get('table'), []);

  useEffect(() => {
    (async () => {
      try {
        if (!serverUrl()) {
          setStage(STAGE.error);
          setError(t('qr.noServer'));
          return;
        }
        await ensureDevice();
        if (devicePending()) {
          setStage(STAGE.pending);
          return;
        }
        setBundle(await loadMenu());
        setStage(STAGE.menu);
      } catch (e) {
        setStage(STAGE.error);
        setError(e instanceof Error ? e.message : String(e));
      }
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Escape closes the product detail overlay (keyboard + screen-reader users).
  // Declared before any early return — hooks must run unconditionally.
  useEffect(() => {
    if (!detail) return;
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && setDetail(null);
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [detail]);

  const addToCart = (product: MenuItem, modifiers: string[], notes?: string) => {
    const mods = (bundle?.modifiers ?? [])
      .filter((m) => modifiers.includes(m.id))
      .map((m) => ({ id: m.id, name: m.name, price: m.price }));
    setCart((lines) => [
      ...lines,
      {
        productId: product.id,
        name: product.name,
        unitBase: product.price,
        quantity: 1,
        modifiers: mods,
        notes: notes?.trim() || undefined,
      },
    ]);
    setDetail(null);
    setDetailMods([]);
    setNote('');
  };

  const changeQty = (index: number, delta: number) => {
    setCart((lines) =>
      lines
        .map((line, i) => (i === index ? { ...line, quantity: line.quantity + delta } : line))
        .filter((line) => line.quantity > 0),
    );
  };

  const total = cart.reduce((sum, line) => sum + lineTotal(line), 0);
  // Server truth: format prices with the restaurant's base currency.
  const money = (v: string | number) => formatMoney(v, bundle?.currency ?? 'SAR', i18n.language);

  const submit = async () => {
    if (submitting || cart.length === 0) return;
    setSubmitting(true);
    setError(null);
    try {
      const result = await createDeviceOrder({
        client_ref: crypto.randomUUID(),
        order_type: 'takeaway',
        table_id: tableId ?? undefined,
        items: cart.map((line) => ({
          product_id: line.productId,
          quantity: line.quantity,
          modifier_ids: line.modifiers.map((m) => m.id),
          notes: line.notes,
        })),
      });
      setPlaced({ id: result.id, orderNumber: result.order_number, status: result.status });
      setCart([]);
      setStage(STAGE.done);
    } catch (e) {
      setError(e instanceof Error ? e.message : t('errors.network'));
    } finally {
      setSubmitting(false);
    }
  };

  if (stage === STAGE.loading) {
    return (
      <Center>
        <p>{t('app.loading')}</p>
      </Center>
    );
  }

  if (stage === STAGE.pending) {
    return (
      <Center>
        <div className="ros-card" style={{ textAlign: 'center', maxWidth: 420 }}>
          <h2>⏳ {t('qr.pendingTitle')}</h2>
          <p className="ros-muted">{t('qr.pendingNote')}</p>
          <button className="ros-btn" onClick={() => location.reload()}>
            {t('app.retry')}
          </button>
        </div>
      </Center>
    );
  }

  if (stage === STAGE.error) {
    return (
      <Center>
        <div className="ros-card" style={{ textAlign: 'center', maxWidth: 420 }}>
          <h2>⚠</h2>
          <p style={{ color: 'var(--ros-danger)' }}>{error}</p>
          <button className="ros-btn" onClick={() => location.reload()}>
            {t('app.retry')}
          </button>
          <p className="ros-muted" style={{ fontSize: 12, marginTop: 10 }}>
            {t('qr.serverHint')} <code>{serverUrl() || '—'}</code>
          </p>
        </div>
      </Center>
    );
  }

  if (stage === STAGE.done && placed) {
    return <PlacedScreen placed={placed} onNewOrder={() => { setPlaced(null); setStage(STAGE.menu); }} />;
  }

  const categories = (bundle?.categories ?? []).filter((c) => c.is_active);
  const products = (bundle?.products ?? []).filter(
    (p) => p.is_active && (!activeCategory || p.category_id === activeCategory),
  );
  const detailModifierIds = (bundle?.product_modifiers ?? [])
    .filter((l) => l.product_id === detail?.id)
    .map((l) => l.modifier_id);
  const detailAvailableMods = (bundle?.modifiers ?? []).filter(
    (m) => detailModifierIds.includes(m.id) && m.is_active,
  );

  return (
    <div style={{ maxWidth: 560, margin: '0 auto', padding: '12px 12px 130px' }}>
      <div className="ros-row ros-row--spread" style={{ alignItems: 'center' }}>
        <h1 style={{ fontSize: 20, margin: 0 }}>🍽 {t('qr.title')}</h1>
        <select
          value={i18n.language}
          onChange={(e) => setLanguage(i18n, e.target.value as Language)}
          aria-label={t('settings.language')}
          style={{ padding: '4px 8px' }}
        >
          {(['ar', 'fr', 'en'] as Language[]).map((l) => (
            <option key={l} value={l}>
              {l === 'ar' ? 'العربية' : l === 'fr' ? 'Français' : 'English'}
            </option>
          ))}
        </select>
      </div>
      {tableId && (
        <p className="ros-muted" style={{ fontSize: 12 }}>
          {t('qr.tableBound')}
        </p>
      )}

      {error && (
        <div className="ros-card" role="alert" style={{ borderColor: 'var(--ros-danger)', padding: 10, margin: '8px 0' }}>
          {error}
        </div>
      )}

      <div className="ros-row" style={{ flexWrap: 'wrap', gap: 6, margin: '10px 0' }}>
        <button
          className={`ros-btn ros-btn--sm ${!activeCategory ? 'ros-btn--primary' : ''}`}
          onClick={() => setActiveCategory(null)}
        >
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
      </div>

      <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
        {products.map((p) => (
          <button
            key={p.id}
            className="ros-card"
            style={{ textAlign: 'start', padding: 12 }}
            onClick={() => {
              setDetail(p);
              setDetailMods([]);
              setNote('');
            }}
          >
            <div style={{ fontWeight: 700 }}>{p.name}</div>
            {p.description && <div className="ros-muted" style={{ fontSize: 11.5 }}>{p.description}</div>}
            <div style={{ color: 'var(--ros-primary)', marginTop: 4 }}>{money(p.price)}</div>
          </button>
        ))}
      </div>

      {cart.length > 0 && (
        <div className="ros-card" style={{ position: 'fixed', insetInline: 12, bottom: 12, padding: 12, zIndex: 10 }}>
          {cart.map((line, i) => (
            <div key={i} className="ros-row ros-row--spread" style={{ padding: '4px 0', fontSize: 13 }}>
              <span>
                {line.name} × {line.quantity}
                {line.modifiers.length > 0 && (
                  <span className="ros-muted"> + {line.modifiers.map((m) => m.name).join(', ')}</span>
                )}
                {line.notes && <span style={{ color: 'var(--ros-warning)' }}> ✎ {line.notes}</span>}
              </span>
              <span className="ros-row" style={{ gap: 6 }}>
                <span className="ros-num">{money(lineTotal(line))}</span>
                <button className="ros-btn ros-btn--sm" onClick={() => changeQty(i, -1)}>−</button>
                <button className="ros-btn ros-btn--sm" onClick={() => changeQty(i, +1)}>+</button>
              </span>
            </div>
          ))}
          <div className="ros-row ros-row--spread" style={{ borderTop: '1px solid var(--ros-border)', paddingTop: 8 }}>
            <strong>{t('order.total')}</strong>
            <strong className="ros-num">{money(total)}</strong>
          </div>
          <button
            className="ros-btn ros-btn--primary"
            style={{ width: '100%', marginTop: 8 }}
            disabled={submitting}
            onClick={() => void submit()}
          >
            {submitting ? t('app.loading') : t('qr.submit')}
          </button>
        </div>
      )}

      {detail && (
        <div
          className="ros-overlay"
          style={{ position: 'fixed', inset: 0, zIndex: 20 }}
          role="dialog"
          aria-modal="true"
          aria-label={detail.name}
          onMouseDown={(e) => e.target === e.currentTarget && setDetail(null)}
        >
          <div className="ros-card" style={{ margin: '60px auto', maxWidth: 420 }}>
            <h3 style={{ marginTop: 0 }}>{detail.name}</h3>
            {detail.description && <p className="ros-muted">{detail.description}</p>}
            {detailAvailableMods.map((m) => (
              <label key={m.id} className="ros-row ros-row--spread" style={{ padding: '6px 0', fontSize: 14 }}>
                <span className="ros-row" style={{ gap: 8 }}>
                  <input
                    type="checkbox"
                    checked={detailMods.includes(m.id)}
                    onChange={(e) =>
                      setDetailMods((ids) => (e.target.checked ? [...ids, m.id] : ids.filter((x) => x !== m.id)))
                    }
                  />
                  {m.name}
                </span>
                <span className="ros-num">+{money(m.price)}</span>
              </label>
            ))}
            <input
              className="ros-input"
              style={{ marginTop: 10 }}
              placeholder={t('qr.notesPlaceholder')}
              value={note}
              onChange={(e) => setNote(e.target.value)}
            />
            <button
              className="ros-btn ros-btn--primary"
              style={{ width: '100%', marginTop: 10 }}
              onClick={() => addToCart(detail, detailMods, note)}
            >
              {t('qr.addItem')}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

function PlacedScreen({ placed, onNewOrder }: {
  placed: { id: string; orderNumber: number; status: string };
  onNewOrder: () => void;
}) {
  const { t } = useTranslation();
  const [status, setStatus] = useState(placed.status);

  // Best-effort polling: the cashier lane moves the order (draft → submitted
  // → completed); the customer sees the live status while waiting.
  useEffect(() => {
    const timer = setInterval(async () => {
      try {
        const st = await orderStatus(placed.id);
        setStatus(st.status);
      } catch {
        /* polling is best-effort */
      }
    }, 6000);
    return () => clearInterval(timer);
  }, [placed.id]);

  return (
    <Center>
      <div className="ros-card" style={{ textAlign: 'center', maxWidth: 420 }}>
        <h2>✅ {t('qr.placedTitle')}</h2>
        <p style={{ fontSize: 30, fontWeight: 700 }} className="ros-num">
          #{placed.orderNumber}
        </p>
        <p className="ros-muted">{t('qr.placedNote')}</p>
        <p style={{ fontWeight: 600 }}>{t(`order.${status}`)}</p>
        <p className="ros-muted" style={{ fontSize: 12 }}>
          {t('qr.noPaymentNote')}
        </p>
        <button className="ros-btn ros-btn--primary" onClick={onNewOrder}>
          {t('qr.newOrder')}
        </button>
      </div>
    </Center>
  );
}

function Center({ children }: { children: ReactNode }) {
  return (
    <div style={{ display: 'grid', placeItems: 'center', minHeight: '100vh', padding: 16 }}>{children}</div>
  );
}

ReactDOM.createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);

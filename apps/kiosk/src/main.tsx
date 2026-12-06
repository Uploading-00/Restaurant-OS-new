/**
 * Restaurant OS — Basic Self-Service Kiosk (Product Scope v1.1, W3).
 *
 * Full-screen touch channel: browse → cart → submit ONE unpaid order → show
 * the reference → AUTO-RESET to the start screen (after a dwell or idle
 * timeout) so the next customer starts clean. Payment happens ONLY at the
 * cashier (approved decision, scope §1). Service mode (dine-in / takeaway /
 * both) rides on the kiosk URL (?mode=dinein|takeaway|both) and stays
 * flexible until the owner decision is finalized (scope §3.4).
 *
 * URL params: ?server=http://host:8080 [&mode=…]
 */
import { StrictMode, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import ReactDOM from 'react-dom/client';
import { useTranslation } from 'react-i18next';
// Shared "Showake" classes (ros-card, ros-btn, …) style these screens — the
// stylesheet must be imported explicitly or the build ships unstyled HTML.
import '@ros/ui/styles.css';
import { createI18n, detectLanguage, formatMoney, setLanguage, type Language } from '@ros/i18n';
import {
  createDeviceOrder,
  devicePending,
  ensureDevice,
  loadMenu,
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

type ServiceMode = 'dinein' | 'takeaway' | 'both';
function serviceModeFromUrl(): ServiceMode {
  const m = new URLSearchParams(location.search).get('mode');
  return m === 'dinein' || m === 'takeaway' ? m : 'both';
}

const IDLE_RESET_MS = 90_000;      // untouched cart → clean start screen
const DONE_DWELL_MS = 20_000;      // confirmation screen → clean start

function lineTotal(line: CartLine): number {
  const mods = line.modifiers.reduce((sum, m) => sum + parseFloat(m.price || '0'), 0);
  return (parseFloat(line.unitBase) + mods) * line.quantity;
}

function KioskApp() {
  const { t, i18n } = useTranslation();
  const [stage, setStage] = useState<Stage>(STAGE.loading);
  const [bundle, setBundle] = useState<MenuBundle | null>(null);
  const [activeCategory, setActiveCategory] = useState<string | null>(null);
  const [cart, setCart] = useState<CartLine[]>([]);
  const [detail, setDetail] = useState<MenuItem | null>(null);
  const [detailMods, setDetailMods] = useState<string[]>([]);
  const [note, setNote] = useState('');
  const [serviceChoice, setServiceChoice] = useState<'dine_in' | 'takeaway'>('dine_in');
  const [submitting, setSubmitting] = useState(false);
  const [placed, setPlaced] = useState<{ orderNumber: number; status: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const mode = useMemo(serviceModeFromUrl, []);
  const resetTimers = useRef<ReturnType<typeof setTimeout>[]>([]);

  const resetAll = useCallback(() => {
    setCart([]);
    setDetail(null);
    setDetailMods([]);
    setNote('');
    setPlaced(null);
    setStage(STAGE.menu);
  }, []);

  // Session reset: confirmation dwell + idle timeout (scope §3.3).
  const scheduleReset = useCallback((ms: number) => {
    resetTimers.current.forEach(clearTimeout);
    resetTimers.current = [setTimeout(() => resetAll(), ms)];
  }, [resetAll]);

  useEffect(() => {
    (async () => {
      try {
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
  }, []);

  // Idle reset while ordering: any cart state untouched for 90s resets.
  useEffect(() => {
    if (stage !== STAGE.menu || cart.length === 0) return;
    scheduleReset(IDLE_RESET_MS);
    return () => resetTimers.current.forEach(clearTimeout);
  }, [stage, cart, scheduleReset]);

  // Escape closes the product detail overlay (keyboard + screen-reader users).
  // Declared before any early return — hooks must run unconditionally.
  useEffect(() => {
    if (!detail) return;
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && setDetail(null);
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [detail]);

  // Reset after the confirmation screen dwell.
  useEffect(() => {
    if (stage !== STAGE.done) return;
    scheduleReset(DONE_DWELL_MS);
    return () => resetTimers.current.forEach(clearTimeout);
  }, [stage, scheduleReset, resetAll]);

  // Server truth: format prices with the restaurant's base currency.
  const money = (v: string | number) => formatMoney(v, bundle?.currency ?? 'SAR', i18n.language);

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

  const submit = async () => {
    if (submitting || cart.length === 0) return;
    setSubmitting(true);
    try {
      const result = await createDeviceOrder({
        client_ref: crypto.randomUUID(),
        order_type: mode === 'takeaway' ? 'takeaway' : serviceChoice === 'takeaway' ? 'takeaway' : 'dine_in',
        items: cart.map((line) => ({
          product_id: line.productId,
          quantity: line.quantity,
          modifier_ids: line.modifiers.map((m) => m.id),
          notes: line.notes,
        })),
      });
      setPlaced({ orderNumber: result.order_number, status: result.status });
      setCart([]);
      setStage(STAGE.done);
    } catch (e) {
      setError(e instanceof Error ? e.message : t('errors.network'));
    } finally {
      setSubmitting(false);
    }
  };

  if (stage === STAGE.loading) {
    return <Full><p style={{ fontSize: 22 }}>{t('app.loading')}</p></Full>;
  }

  if (stage === STAGE.pending) {
    return (
      <Full>
        <div className="ros-card" style={{ textAlign: 'center', padding: 24, maxWidth: 480 }}>
          <h2>⏳ {t('qr.pendingTitle')}</h2>
          <p className="ros-muted">{t('qr.pendingNote')}</p>
          <button className="ros-btn ros-btn--primary" onClick={() => location.reload()}>
            {t('app.retry')}
          </button>
        </div>
      </Full>
    );
  }

  if (stage === STAGE.error) {
    return (
      <Full>
        <div className="ros-card" style={{ textAlign: 'center', padding: 24, maxWidth: 520 }}>
          <h2>⚠</h2>
          <p style={{ color: 'var(--ros-danger)' }}>{error}</p>
          <button className="ros-btn ros-btn--primary" onClick={() => location.reload()}>
            {t('app.retry')}
          </button>
          <p className="ros-muted" style={{ fontSize: 12, marginTop: 10 }}>
            {t('qr.serverHint')} <code>{serverUrl() || '—'}</code>
          </p>
        </div>
      </Full>
    );
  }

  if (stage === STAGE.done && placed) {
    return (
      <Full>
        <div className="ros-card" style={{ textAlign: 'center', padding: 32, maxWidth: 520 }}>
          <h2 style={{ fontSize: 26 }}>✅ {t('qr.placedTitle')}</h2>
          <p style={{ fontSize: 44, fontWeight: 800 }} className="ros-num">
            #{placed.orderNumber}
          </p>
          <p style={{ fontSize: 18, fontWeight: 600 }}>{t(`order.${placed.status}`)}</p>
          <p className="ros-muted">{t('kiosk.resetNote')}</p>
          <button className="ros-btn ros-btn--primary" style={{ fontSize: 18, padding: '10px 24px' }} onClick={resetAll}>
            {t('qr.newOrder')}
          </button>
        </div>
      </Full>
    );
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
    <Full>
      <div style={{ display: 'flex', flexDirection: 'column', height: '100vh', padding: 16 }}>
        <div className="ros-row ros-row--spread" style={{ alignItems: 'center' }}>
          <h1 style={{ fontSize: 24, margin: 0 }}>🍽 {t('kiosk.title')}</h1>
          <select
            value={i18n.language}
            onChange={(e) => setLanguage(i18n, e.target.value as Language)}
            aria-label={t('settings.language')}
            style={{ padding: '6px 10px', fontSize: 16 }}
          >
            {(['ar', 'fr', 'en'] as Language[]).map((l) => (
              <option key={l} value={l}>
                {l === 'ar' ? 'العربية' : l === 'fr' ? 'Français' : 'English'}
              </option>
            ))}
          </select>
        </div>

        {/* Service mode chooser — visible only in 'both' deployments; other
            modes are locked by the URL (scope §3.4 decision pending). */}
        {mode === 'both' && (
          <div className="ros-row" style={{ gap: 10, margin: '12px 0' }}>
            {(['dine_in', 'takeaway'] as const).map((m) => (
              <button
                key={m}
                className={`ros-btn ${serviceChoice === m ? 'ros-btn--primary' : ''}`}
                style={{ fontSize: 17, padding: '10px 22px' }}
                onClick={() => setServiceChoice(m)}
              >
                {t(`tables.${m === 'dine_in' ? 'dineIn' : 'takeaway'}`)}
              </button>
            ))}
          </div>
        )}

        <div className="ros-row" style={{ flexWrap: 'wrap', gap: 8, margin: '8px 0' }}>
          <button
            className={`ros-btn ros-btn--sm ${!activeCategory ? 'ros-btn--primary' : ''}`}
            style={{ fontSize: 16, padding: '10px 18px' }}
            onClick={() => setActiveCategory(null)}
          >
            {t('app.all')}
          </button>
          {categories.map((c) => (
            <button
              key={c.id}
              className={`ros-btn ros-btn--sm ${activeCategory === c.id ? 'ros-btn--primary' : ''}`}
              style={{ fontSize: 16, padding: '10px 18px' }}
              onClick={() => setActiveCategory(c.id)}
            >
              {c.name}
            </button>
          ))}
        </div>

        {error && (
          <div className="ros-card" role="alert" style={{ borderColor: 'var(--ros-danger)', padding: 12, margin: '8px 0' }}>
            {error}
          </div>
        )}

        <div
          style={{
            flex: 1,
            overflowY: 'auto',
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fill, minmax(220px, 1fr))',
            gap: 12,
            alignContent: 'start',
          }}
        >
          {products.map((p) => (
            <button
              key={p.id}
              className="ros-card"
              style={{ textAlign: 'start', padding: 16, fontSize: 17 }}
              onClick={() => {
                setDetail(p);
                setDetailMods([]);
                setNote('');
              }}
            >
              <div style={{ fontWeight: 700 }}>{p.name}</div>
              {p.description && <div className="ros-muted" style={{ fontSize: 13 }}>{p.description}</div>}
              <div style={{ color: 'var(--ros-primary)', marginTop: 6, fontSize: 18 }}>{money(p.price)}</div>
            </button>
          ))}
        </div>

        {cart.length > 0 && (
          <div className="ros-card" style={{ padding: 14, marginTop: 12 }}>
            {cart.map((line, i) => (
              <div key={i} className="ros-row ros-row--spread" style={{ padding: '5px 0', fontSize: 16 }}>
                <span>
                  {line.name} × {line.quantity}
                  {line.modifiers.length > 0 && (
                    <span className="ros-muted"> + {line.modifiers.map((m) => m.name).join(', ')}</span>
                  )}
                </span>
                <span className="ros-row" style={{ gap: 10 }}>
                  <span className="ros-num">{money(lineTotal(line))}</span>
                  <button className="ros-btn" style={{ fontSize: 18 }} onClick={() => changeQty(i, -1)}>−</button>
                  <button className="ros-btn" style={{ fontSize: 18 }} onClick={() => changeQty(i, +1)}>+</button>
                </span>
              </div>
            ))}
            <div className="ros-row ros-row--spread" style={{ borderTop: '1px solid var(--ros-border)', paddingTop: 10, marginTop: 6 }}>
              <strong style={{ fontSize: 18 }}>{t('order.total')}</strong>
              <strong className="ros-num" style={{ fontSize: 20 }}>{money(total)}</strong>
            </div>
            <button
              className="ros-btn ros-btn--primary"
              style={{ width: '100%', marginTop: 10, fontSize: 20, padding: 14 }}
              disabled={submitting}
              onClick={() => void submit()}
            >
              {submitting ? t('app.loading') : t('qr.submit')}
            </button>
          </div>
        )}
      </div>

      {detail && (
        <div
          className="ros-overlay"
          style={{ position: 'fixed', inset: 0, zIndex: 20 }}
          role="dialog"
          aria-modal="true"
          aria-label={detail.name}
          onMouseDown={(e) => e.target === e.currentTarget && setDetail(null)}
        >
          <div className="ros-card" style={{ margin: '60px auto', maxWidth: 480, padding: 20 }}>
            <h3 style={{ marginTop: 0, fontSize: 22 }}>{detail.name}</h3>
            {detail.description && <p className="ros-muted">{detail.description}</p>}
            {detailAvailableMods.map((m) => (
              <label key={m.id} className="ros-row ros-row--spread" style={{ padding: '8px 0', fontSize: 17 }}>
                <span className="ros-row" style={{ gap: 10 }}>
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
              style={{ marginTop: 12, fontSize: 16 }}
              placeholder={t('qr.notesPlaceholder')}
              value={note}
              onChange={(e) => setNote(e.target.value)}
            />
            <button
              className="ros-btn ros-btn--primary"
              style={{ width: '100%', marginTop: 12, fontSize: 18, padding: 12 }}
              onClick={() => addToCart(detail, detailMods, note)}
            >
              {t('qr.addItem')}
            </button>
          </div>
        </div>
      )}
    </Full>
  );
}

function Full({ children }: { children: ReactNode }) {
  return <div style={{ minHeight: '100vh', background: 'var(--ros-bg)' }}>{children}</div>;
}

ReactDOM.createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <KioskApp />
  </StrictMode>,
);

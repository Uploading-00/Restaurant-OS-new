/**
 * Catalog management: categories and products (products.* permissions).
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Layers3, Tags } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import type { Category, InventoryItem, Modifier, Product, ProductIngredient } from '@ros/types';
import { Badge, Button, Card, DataTable, Dialog, Field, Input, Select, useToast } from '@ros/ui';

export function CatalogScreen({ initialView = 'items' }: { initialView?: 'items' | 'categories' | 'add' }) {
  const { t } = useTranslation();
  const toast = useToast();
  const [categories, setCategories] = useState<Category[]>([]);
  const [products, setProducts] = useState<Product[]>([]);
  const [catOpen, setCatOpen] = useState(false);
  const [prodOpen, setProdOpen] = useState(initialView === 'add');
  const [catName, setCatName] = useState('');
  const [prod, setProd] = useState({ sku: '', name: '', price: '', category_id: '' });
  const [busy, setBusy] = useState(false);

  // Phase 5 ingredient editor (consumption source for order completion).
  const [ingTarget, setIngTarget] = useState<Product | null>(null);
  const [ingLinks, setIngLinks] = useState<{ inventory_item_id: string; quantity: string }[]>([]);
  const [ingItems, setIngItems] = useState<InventoryItem[]>([]);
  const [ingBusy, setIngBusy] = useState(false);

  // Modifiers (Phase 3 contract): what the POS offers when ordering a product.
  const [modTarget, setModTarget] = useState<Product | null>(null);
  const [modSelected, setModSelected] = useState<string[]>([]);
  const [modList, setModList] = useState<Modifier[]>([]);
  const [modBusy, setModBusy] = useState(false);
  const [modNewName, setModNewName] = useState('');
  const [modNewPrice, setModNewPrice] = useState('');

  const load = useCallback(async () => {
    try {
      const [c, p] = await Promise.all([
        api.get<{ items: Category[] }>('/categories'),
        api.get<{ items: Product[] }>('/products?page_size=200&include_inactive=true'),
      ]);
      setCategories(c.items);
      setProducts(p.items);
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const guard = (e: unknown) => (e instanceof ApiClientError ? e.message : t('errors.network'));

  const openIngredients = async (p: Product) => {
    setIngTarget(p);
    setIngLinks([]);
    try {
      const [links, inv] = await Promise.all([
        api.get<{ items: ProductIngredient[] }>(`/products/${p.id}/ingredients`),
        api.get<{ items: InventoryItem[] }>('/inventory?page_size=200'),
      ]);
      setIngItems(inv.items.filter((i) => i.is_active));
      setIngLinks(links.items.map((l) => ({ inventory_item_id: l.inventory_item_id, quantity: l.quantity })));
    } catch (e) {
      toast(guard(e), 'error');
    }
  };

  const saveIngredients = async () => {
    if (!ingTarget) return;
    setIngBusy(true);
    try {
      await api.put(`/products/${ingTarget.id}/ingredients`, {
        links: ingLinks
          .filter((l) => l.inventory_item_id && parseFloat(l.quantity) > 0)
          .map((l) => ({ inventory_item_id: l.inventory_item_id, quantity: l.quantity })),
      });
      toast(t('inventory.setIngredients') + ' ✓', 'success');
      setIngTarget(null);
    } catch (e) {
      toast(guard(e), 'error');
    } finally {
      setIngBusy(false);
    }
  };

  const openModifiers = async (p: Product) => {
    setModTarget(p);
    setModSelected([]);
    try {
      const [detail, all] = await Promise.all([
        api.get<{ product: Product; modifiers: Modifier[] }>(`/products/${p.id}`),
        api.get<{ items: Modifier[] }>('/modifiers'),
      ]);
      setModSelected(detail.modifiers.map((m) => m.id));
      setModList(all.items);
    } catch (e) {
      toast(guard(e), 'error');
    }
  };

  const saveModifiers = async () => {
    if (!modTarget) return;
    setModBusy(true);
    try {
      await api.put(`/products/${modTarget.id}/modifiers`, { modifier_ids: modSelected });
      toast(t('modifiers.saved'), 'success');
      setModTarget(null);
    } catch (e) {
      toast(guard(e), 'error');
    } finally {
      setModBusy(false);
    }
  };

  const createModifier = async () => {
    if (!modNewName.trim() || !modNewPrice) return;
    setModBusy(true);
    try {
      await api.post('/modifiers', { name: modNewName.trim(), price: modNewPrice });
      setModNewName('');
      setModNewPrice('');
      const all = await api.get<{ items: Modifier[] }>('/modifiers');
      setModList(all.items);
    } catch (e) {
      toast(guard(e), 'error');
    } finally {
      setModBusy(false);
    }
  };

  const createCategory = async () => {
    setBusy(true);
    try {
      await api.post('/categories', { name: catName });
      setCatOpen(false);
      setCatName('');
      await load();
      toast(t('products.saved'), 'success');
    } catch (e) {
      toast(guard(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const createProduct = async () => {
    setBusy(true);
    try {
      await api.post('/products', {
        sku: prod.sku,
        name: prod.name,
        price: prod.price,
        category_id: prod.category_id || undefined,
      });
      setProdOpen(false);
      setProd({ sku: '', name: '', price: '', category_id: '' });
      await load();
      toast(t('products.saved'), 'success');
    } catch (e) {
      toast(guard(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const toggleProduct = async (p: Product) => {
    try {
      await api.patch(`/products/${p.id}`, { is_active: !p.is_active });
      await load();
    } catch (e) {
      toast(guard(e), 'error');
    }
  };

  const deleteProduct = async (p: Product) => {
    if (!window.confirm(`${t('app.delete')} — ${p.name}?`)) return;
    try {
      await api.delete(`/products/${p.id}`);
      await load();
    } catch (e) {
      toast(guard(e), 'error');
    }
  };

  const categoriesCard = (
    <Card
      title={t('nav.categories')}
      actions={
        <Button className="ros-btn--sm" onClick={() => setCatOpen(true)}>
          + {t('app.create')}
        </Button>
      }
    >
      <div className="ros-row" style={{ flexWrap: 'wrap' }}>
        {categories.map((c) => (
          <span key={c.id} className="ros-badge" style={{ marginInlineEnd: 6 }}>
            {c.name}
            {!c.is_active && ' (✕)'}
          </span>
        ))}
        {categories.length === 0 && <span style={{ color: 'var(--ros-text-muted)' }}>—</span>}
      </div>
    </Card>
  );

  const productsCard = (
    <Card
      title={t('nav.products')}
      actions={
        <Button className="ros-btn--sm" variant="primary" onClick={() => setProdOpen(true)}>
          + {t('app.create')}
        </Button>
      }
    >
      <DataTable
        rows={products}
        rowKey={(p) => p.id}
        columns={[
          { key: 'sku', header: t('products.sku'), render: (p) => p.sku },
          { key: 'name', header: t('products.name'), render: (p) => <strong>{p.name}</strong> },
          { key: 'cat', header: t('products.category'), render: (p) => categories.find((c) => c.id === p.category_id)?.name ?? '—' },
          { key: 'price', header: t('products.price'), render: (p) => <span className="ros-num">{p.price}</span> },
          {
            key: 'active',
            header: t('products.active'),
            render: (p) => (p.is_active ? <Badge tone="success">{t('products.active')}</Badge> : <Badge tone="danger">{t('products.inactive')}</Badge>),
          },
          {
            key: 'actions',
            header: '',
            render: (p) => (
              <div className="ros-row">
                <Button className="ros-btn--sm" aria-label={`${t('inventory.ingredients')} ${p.name}`} onClick={() => void openIngredients(p)} title={t('inventory.ingredients')}>
                  <Layers3 size={13} />
                </Button>
                <Button className="ros-btn--sm" aria-label={`${t('modifiers.manage')} ${p.name}`} onClick={() => void openModifiers(p)} title={t('modifiers.manage')}>
                  <Tags size={13} />
                </Button>
                <Button
                  className="ros-btn--sm"
                  aria-label={`${p.is_active ? t('products.inactive') : t('products.active')} ${p.name}`}
                  title={p.is_active ? t('products.inactive') : t('products.active')}
                  onClick={() => void toggleProduct(p)}
                >
                  {p.is_active ? '⛔' : '✅'}
                </Button>
                <Button
                  className="ros-btn--sm ros-btn--danger"
                  aria-label={`${t('app.delete')} ${p.name}`}
                  title={t('app.delete')}
                  onClick={() => void deleteProduct(p)}
                >
                  🗑
                </Button>
              </div>
            ),
          },
        ]}
      />
    </Card>
  );

  return (
    <div>
      <h2 style={{ marginTop: 0 }}>{t('nav.products')}</h2>

      {initialView === 'categories' ? (
        <>
          {categoriesCard}
          <div style={{ marginTop: 14 }}>{productsCard}</div>
        </>
      ) : (
        <>
          {productsCard}
          <div style={{ marginTop: 14 }}>{categoriesCard}</div>
        </>
      )}

      <Dialog open={catOpen} onClose={() => setCatOpen(false)} title={t('nav.categories')}>
        <Field label={t('products.name')}>
          <Input value={catName} onChange={(e) => setCatName(e.target.value)} />
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={busy || !catName.trim()} onClick={() => void createCategory()}>
          {t('app.create')}
        </Button>
      </Dialog>

      <Dialog open={prodOpen} onClose={() => setProdOpen(false)} title={t('products.name')}>
        <Field label={t('products.sku')}>
          <Input value={prod.sku} onChange={(e) => setProd({ ...prod, sku: e.target.value })} />
        </Field>
        <Field label={t('products.name')}>
          <Input value={prod.name} onChange={(e) => setProd({ ...prod, name: e.target.value })} />
        </Field>
        <Field label={t('products.price')}>
          <Input inputMode="decimal" value={prod.price} onChange={(e) => setProd({ ...prod, price: e.target.value })} />
        </Field>
        <Field label={t('products.category')}>
          <Select value={prod.category_id} onChange={(e) => setProd({ ...prod, category_id: e.target.value })}>
            <option value="">—</option>
            {categories.filter((c) => c.is_active).map((c) => (
              <option key={c.id} value={c.id}>{c.name}</option>
            ))}
          </Select>
        </Field>
        <Button
          variant="primary"
          style={{ width: '100%' }}
          disabled={busy || !prod.sku.trim() || !prod.name.trim() || !prod.price}
          onClick={() => void createProduct()}
        >
          {t('app.create')}
        </Button>
      </Dialog>

      {/* Ingredient links (Phase 5): deduct stock when this product is sold */}
      <Dialog
        open={Boolean(ingTarget)}
        onClose={() => setIngTarget(null)}
        title={`${t('inventory.ingredients')} — ${ingTarget?.name ?? ''}`}
        wide
      >
        {ingLinks.length === 0 && (
          <p style={{ color: 'var(--ros-text-muted)', fontSize: 13 }}>{t('inventory.noIngredients')}</p>
        )}
        {ingLinks.map((l, idx) => (
          <div key={idx} className="ros-row" style={{ gap: 8, marginBottom: 8, flexWrap: 'wrap' }}>
            <Select
              value={l.inventory_item_id}
              onChange={(e) => setIngLinks((ls) => ls.map((x, i) => (i === idx ? { ...x, inventory_item_id: e.target.value } : x)))}
              style={{ flex: 2, minWidth: 180 }}
            >
              <option value="">—</option>
              {ingItems.map((i) => (
                <option key={i.id} value={i.id}>{i.name}</option>
              ))}
            </Select>
            <Input
              type="number"
              step="0.001"
              placeholder={t('inventory.ingredientQty')}
              value={l.quantity}
              onChange={(e) => setIngLinks((ls) => ls.map((x, i) => (i === idx ? { ...x, quantity: e.target.value } : x)))}
              style={{ flex: 1, minWidth: 120 }}
            />
            <Button className="ros-btn--sm ros-btn--danger" onClick={() => setIngLinks((ls) => ls.filter((_, i) => i !== idx))}>✕</Button>
          </div>
        ))}
        <div className="ros-row" style={{ gap: 8, margin: '10px 0 14px' }}>
          <Button onClick={() => setIngLinks((ls) => [...ls, { inventory_item_id: '', quantity: '1' }])}>
            + {t('inventory.ingredients')}
          </Button>
        </div>
        <Button variant="primary" style={{ width: '100%' }} disabled={ingBusy} onClick={() => void saveIngredients()}>
          {t('inventory.setIngredients')}
        </Button>
      </Dialog>

      {/* Modifier pick list (Phase 3): what the POS offers when this product is ordered */}
      <Dialog
        open={Boolean(modTarget)}
        onClose={() => setModTarget(null)}
        title={t('modifiers.forProduct', { name: modTarget?.name ?? '' })}
        wide
      >
        <p style={{ color: 'var(--ros-text-muted)', fontSize: 13, marginTop: 0 }}>{t('modifiers.note')}</p>
        {modList.filter((m) => m.is_active).length === 0 && (
          <p style={{ color: 'var(--ros-text-muted)', fontSize: 13 }}>{t('modifiers.empty')}</p>
        )}
        <div style={{ maxHeight: '34vh', overflowY: 'auto', marginBottom: 10 }}>
          {modList
            .filter((m) => m.is_active)
            .map((m) => (
              <label
                key={m.id}
                className="ros-row ros-row--spread"
                style={{ padding: '5px 0', borderBottom: '1px solid var(--ros-border)', fontSize: 13 }}
              >
                <span className="ros-row" style={{ gap: 8 }}>
                  <input
                    type="checkbox"
                    checked={modSelected.includes(m.id)}
                    onChange={(e) =>
                      setModSelected((ids) =>
                        e.target.checked ? [...ids, m.id] : ids.filter((id) => id !== m.id),
                      )
                    }
                  />
                  {m.name}
                </span>
                <span className="ros-num">{m.price}</span>
              </label>
            ))}
        </div>

        {/* Create a new modifier inline */}
        <div className="ros-row" style={{ gap: 8, margin: '10px 0 14px', flexWrap: 'wrap' }}>
          <Input
            placeholder={t('modifiers.name')}
            value={modNewName}
            onChange={(e) => setModNewName(e.target.value)}
            style={{ flex: 2, minWidth: 160 }}
          />
          <Input
            inputMode="decimal"
            placeholder={t('modifiers.price')}
            value={modNewPrice}
            onChange={(e) => setModNewPrice(e.target.value)}
            style={{ flex: 1, minWidth: 100 }}
          />
          <Button
            disabled={modBusy || !modNewName.trim() || !modNewPrice}
            onClick={() => void createModifier()}
          >
            + {t('modifiers.add')}
          </Button>
        </div>

        <Button
          variant="primary"
          style={{ width: '100%' }}
          disabled={modBusy}
          onClick={() => void saveModifiers()}
        >
          {t('app.save')}
        </Button>
      </Dialog>
    </div>
  );
}

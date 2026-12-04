/**
 * Catalog management: categories and products (products.* permissions).
 *
 * The screen owns the data and every write; `catalog/` renders it.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { Category, InventoryItem, Modifier, Product, ProductIngredient } from '@ros/types';
import { useToast } from '@ros/ui';
import { CategoriesCard } from './catalog/CategoriesCard';
import { IngredientsDialog } from './catalog/IngredientsDialog';
import { ModifiersDialog } from './catalog/ModifiersDialog';
import { CategoryDialog, ProductDialog } from './catalog/ProductDialogs';
import { ProductsCard } from './catalog/ProductsCard';
import { EMPTY_DRAFT, type IngLink, type ProductDraft } from './catalog/types';

export function CatalogScreen({ initialView = 'items' }: { initialView?: 'items' | 'categories' | 'add' }) {
  const { t } = useTranslation();
  const toast = useToast();
  const [categories, setCategories] = useState<Category[]>([]);
  const [products, setProducts] = useState<Product[]>([]);
  const [catOpen, setCatOpen] = useState(false);
  const [prodOpen, setProdOpen] = useState(initialView === 'add');
  const [catName, setCatName] = useState('');
  const [prod, setProd] = useState<ProductDraft>(EMPTY_DRAFT);
  const [busy, setBusy] = useState(false);

  // Phase 5 ingredient editor (consumption source for order completion).
  const [ingTarget, setIngTarget] = useState<Product | null>(null);
  const [ingLinks, setIngLinks] = useState<IngLink[]>([]);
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
      setProd(EMPTY_DRAFT);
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
    <CategoriesCard categories={categories} onCreate={() => setCatOpen(true)} />
  );

  const productsCard = (
    <ProductsCard
      products={products}
      categories={categories}
      onCreate={() => setProdOpen(true)}
      onOpenIngredients={(p) => void openIngredients(p)}
      onOpenModifiers={(p) => void openModifiers(p)}
      onToggle={(p) => void toggleProduct(p)}
      onDelete={(p) => void deleteProduct(p)}
    />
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

      <CategoryDialog
        open={catOpen}
        onClose={() => setCatOpen(false)}
        name={catName}
        onName={setCatName}
        busy={busy}
        onCreate={() => void createCategory()}
      />

      <ProductDialog
        open={prodOpen}
        onClose={() => setProdOpen(false)}
        draft={prod}
        onDraft={(patch) => setProd((p) => ({ ...p, ...patch }))}
        categories={categories}
        busy={busy}
        onCreate={() => void createProduct()}
      />

      <IngredientsDialog
        target={ingTarget}
        onClose={() => setIngTarget(null)}
        links={ingLinks}
        onLinks={setIngLinks}
        items={ingItems}
        busy={ingBusy}
        onSave={() => void saveIngredients()}
      />

      <ModifiersDialog
        target={modTarget}
        onClose={() => setModTarget(null)}
        list={modList}
        selected={modSelected}
        onSelected={setModSelected}
        newName={modNewName}
        onNewName={setModNewName}
        newPrice={modNewPrice}
        onNewPrice={setModNewPrice}
        busy={modBusy}
        onCreate={() => void createModifier()}
        onSave={() => void saveModifiers()}
      />
    </div>
  );
}

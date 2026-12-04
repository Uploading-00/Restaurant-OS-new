/** The two cards the catalog screen renders: products and category chips. */
import { useTranslation } from 'react-i18next';
import { Layers3, Tags } from 'lucide-react';
import type { Category, Product } from '@ros/types';
import { Badge, Button, Card, DataTable } from '@ros/ui';

export function ProductsCard({
  products,
  categories,
  onCreate,
  onOpenIngredients,
  onOpenModifiers,
  onToggle,
  onDelete,
}: {
  products: Product[];
  categories: Category[];
  onCreate: () => void;
  onOpenIngredients: (product: Product) => void;
  onOpenModifiers: (product: Product) => void;
  onToggle: (product: Product) => void;
  onDelete: (product: Product) => void;
}) {
  const { t } = useTranslation();

  return (
    <Card
      title={t('nav.products')}
      actions={
        <Button className="ros-btn--sm" variant="primary" onClick={onCreate}>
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
          {
            key: 'cat',
            header: t('products.category'),
            render: (p) => categories.find((c) => c.id === p.category_id)?.name ?? '—',
          },
          {
            key: 'price',
            header: t('products.price'),
            render: (p) => <span className="ros-num">{p.price}</span>,
          },
          {
            key: 'active',
            header: t('products.active'),
            render: (p) =>
              p.is_active ? (
                <Badge tone="success">{t('products.active')}</Badge>
              ) : (
                <Badge tone="danger">{t('products.inactive')}</Badge>
              ),
          },
          {
            key: 'actions',
            header: '',
            render: (p) => (
              <div className="ros-row">
                <Button
                  className="ros-btn--sm"
                  aria-label={`${t('inventory.ingredients')} ${p.name}`}
                  onClick={() => onOpenIngredients(p)}
                  title={t('inventory.ingredients')}
                >
                  <Layers3 size={13} />
                </Button>
                <Button
                  className="ros-btn--sm"
                  aria-label={`${t('modifiers.manage')} ${p.name}`}
                  onClick={() => onOpenModifiers(p)}
                  title={t('modifiers.manage')}
                >
                  <Tags size={13} />
                </Button>
                <Button
                  className="ros-btn--sm"
                  aria-label={`${p.is_active ? t('products.inactive') : t('products.active')} ${p.name}`}
                  title={p.is_active ? t('products.inactive') : t('products.active')}
                  onClick={() => onToggle(p)}
                >
                  {p.is_active ? '⛔' : '✅'}
                </Button>
                <Button
                  className="ros-btn--sm ros-btn--danger"
                  aria-label={`${t('app.delete')} ${p.name}`}
                  title={t('app.delete')}
                  onClick={() => onDelete(p)}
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
}

export function CategoriesCard({
  categories,
  onCreate,
}: {
  categories: Category[];
  onCreate: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Card
      title={t('nav.categories')}
      actions={
        <Button className="ros-btn--sm" onClick={onCreate}>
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
}

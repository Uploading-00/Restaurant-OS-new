/** Category filter, product search and the menu grid. */
import type { RefObject } from 'react';
import { useTranslation } from 'react-i18next';
import type { Category, Product } from '@ros/types';
import { Input } from '@ros/ui';
import { ProductCard } from './ProductCard';

export function MenuPanel({
  categories,
  activeCategory,
  onCategory,
  products,
  productQuery,
  onProductQuery,
  searchRef,
  money,
  editable,
  busy,
  onPick,
}: {
  categories: Category[];
  activeCategory: string | null;
  onCategory: (id: string | null) => void;
  products: Product[];
  productQuery: string;
  onProductQuery: (value: string) => void;
  searchRef: RefObject<HTMLInputElement>;
  money: (value: string) => string;
  editable: boolean;
  busy: boolean;
  onPick: (product: Product) => void;
}) {
  const { t } = useTranslation();

  return (
    <>
      <div className="ros-row" style={{ flexWrap: 'wrap', marginBottom: 12 }}>
        <button
          className={`ros-btn ros-btn--sm ${!activeCategory ? 'ros-btn--primary' : ''}`}
          onClick={() => onCategory(null)}
        >
          {t('app.all')}
        </button>
        {categories.map((c) => (
          <button
            key={c.id}
            className={`ros-btn ros-btn--sm ${activeCategory === c.id ? 'ros-btn--primary' : ''}`}
            onClick={() => onCategory(c.id)}
          >
            {c.name}
          </button>
        ))}
        <Input
          ref={searchRef}
          placeholder={`${t('app.search')} — /`}
          aria-label={t('app.search')}
          value={productQuery}
          onChange={(e) => onProductQuery(e.target.value)}
          style={{ marginInlineStart: 'auto', maxWidth: 220 }}
        />
      </div>

      <div className="ros-grid" style={{ gridTemplateColumns: 'repeat(auto-fill, minmax(140px, 1fr))' }}>
        {products.map((p) => (
          <ProductCard
            key={p.id}
            product={p}
            price={money(p.price)}
            disabled={!editable || busy}
            onPick={onPick}
          />
        ))}
      </div>
    </>
  );
}

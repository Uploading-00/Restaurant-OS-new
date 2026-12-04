/** Memoized menu tile: with ~200 products, parent re-renders (dialogs, cart
 *  ticks) must not re-render every card. `price` is precomputed; `onPick`
 *  stays stable via a ref at the call site. */
import React from 'react';
import type { Product } from '@ros/types';

export const ProductCard = React.memo(function ProductCard({
  product,
  price,
  disabled,
  onPick,
}: {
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

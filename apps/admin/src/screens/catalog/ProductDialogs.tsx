/** The two create dialogs: a category name, and a new product. */
import { useTranslation } from 'react-i18next';
import type { Category } from '@ros/types';
import { Button, Dialog, Field, Input, Select } from '@ros/ui';

/** A product being created in the dialog. */
export type ProductDraft = { sku: string; name: string; price: string; category_id: string };

export const EMPTY_DRAFT: ProductDraft = { sku: '', name: '', price: '', category_id: '' };

export function CategoryDialog({
  open,
  onClose,
  name,
  onName,
  busy,
  onCreate,
}: {
  open: boolean;
  onClose: () => void;
  name: string;
  onName: (value: string) => void;
  busy: boolean;
  onCreate: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onClose={onClose} title={t('nav.categories')}>
      <Field label={t('products.name')}>
        <Input value={name} onChange={(e) => onName(e.target.value)} />
      </Field>
      <Button
        variant="primary"
        style={{ width: '100%' }}
        disabled={busy || !name.trim()}
        onClick={onCreate}
      >
        {t('app.create')}
      </Button>
    </Dialog>
  );
}

export function ProductDialog({
  open,
  onClose,
  draft,
  onDraft,
  categories,
  busy,
  onCreate,
}: {
  open: boolean;
  onClose: () => void;
  draft: ProductDraft;
  onDraft: (patch: Partial<ProductDraft>) => void;
  categories: Category[];
  busy: boolean;
  onCreate: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onClose={onClose} title={t('products.name')}>
      <Field label={t('products.sku')}>
        <Input value={draft.sku} onChange={(e) => onDraft({ sku: e.target.value })} />
      </Field>
      <Field label={t('products.name')}>
        <Input value={draft.name} onChange={(e) => onDraft({ name: e.target.value })} />
      </Field>
      <Field label={t('products.price')}>
        <Input
          inputMode="decimal"
          value={draft.price}
          onChange={(e) => onDraft({ price: e.target.value })}
        />
      </Field>
      <Field label={t('products.category')}>
        <Select
          value={draft.category_id}
          onChange={(e) => onDraft({ category_id: e.target.value })}
        >
          <option value="">—</option>
          {categories
            .filter((c) => c.is_active)
            .map((c) => (
              <option key={c.id} value={c.id}>{c.name}</option>
            ))}
        </Select>
      </Field>
      <Button
        variant="primary"
        style={{ width: '100%' }}
        disabled={busy || !draft.sku.trim() || !draft.name.trim() || !draft.price}
        onClick={onCreate}
      >
        {t('app.create')}
      </Button>
    </Dialog>
  );
}

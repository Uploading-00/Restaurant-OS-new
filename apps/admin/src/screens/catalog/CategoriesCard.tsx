/** Category chips with the create button. */
import { useTranslation } from 'react-i18next';
import type { Category } from '@ros/types';
import { Button, Card } from '@ros/ui';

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

/** Suppliers, read-only: name, contact and the active flag. */
import { useTranslation } from 'react-i18next';
import type { Supplier } from '@ros/types';
import { Badge, Card, EmptyState } from '@ros/ui';

export function SupplierList({ suppliers }: { suppliers: Supplier[] }) {
  const { t } = useTranslation();

  return (
    <Card>
      {suppliers.length === 0 ? (
        <EmptyState message={t('purchasing.suppliers')} />
      ) : (
        suppliers.map((s) => (
          <div
            key={s.id}
            className="ros-row ros-row--spread"
            style={{ padding: '12px 0', borderBottom: '1px solid var(--ros-border)' }}
          >
            <div>
              <strong>{s.name}</strong>
              <div className="ros-muted" style={{ fontSize: 12 }}>
                {s.phone} {s.email ? ` · ${s.email}` : ''}
              </div>
            </div>
            <Badge tone={s.is_active ? 'success' : 'danger'}>{s.is_active ? '✓' : '✕'}</Badge>
          </div>
        ))
      )}
    </Card>
  );
}

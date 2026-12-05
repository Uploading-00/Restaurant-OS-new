/** The customer book: one row per profile with its row actions. */
import { useTranslation } from 'react-i18next';
import { Pencil, Trash2 } from 'lucide-react';
import type { Customer } from '@ros/types';
import { Badge, Button, Card, DataTable, EmptyState } from '@ros/ui';

export function CustomersTable({
  customers,
  onEdit,
  onDelete,
}: {
  customers: Customer[];
  onEdit: (customer: Customer) => void;
  onDelete: (customer: Customer) => void;
}) {
  const { t } = useTranslation();

  if (customers.length === 0) {
    return (
      <Card>
        <EmptyState message={t('customers.empty')} />
      </Card>
    );
  }

  return (
    <Card>
      <DataTable<Customer>
        rows={customers}
        rowKey={(customer) => customer.id}
        columns={[
          {
            key: 'name',
            header: t('customers.fullName'),
            render: (customer) => <b>{customer.full_name}</b>,
          },
          {
            key: 'phone',
            header: t('customers.phone'),
            render: (customer) => <span className="ros-num">{customer.phone ?? '—'}</span>,
          },
          {
            key: 'email',
            header: t('customers.email'),
            render: (customer) => customer.email ?? '—',
          },
          {
            key: 'notes',
            header: t('customers.notes'),
            render: (customer) => (
              <span style={{ color: 'var(--ros-text-muted)' }}>{customer.notes ?? '—'}</span>
            ),
          },
          {
            key: 'status',
            header: t('customers.status'),
            render: (customer) => (
              <Badge tone={customer.is_active ? 'success' : 'danger'}>
                {customer.is_active ? t('customers.active') : t('customers.inactive')}
              </Badge>
            ),
          },
          {
            key: 'actions',
            header: '',
            render: (customer) => (
              <div className="ros-row" style={{ gap: 6, justifyContent: 'flex-end' }}>
                <Button
                  size="sm"
                  aria-label={`${t('customers.edit')} ${customer.full_name}`}
                  title={t('customers.edit')}
                  onClick={() => onEdit(customer)}
                >
                  <Pencil size={13} />
                </Button>
                <Button
                  size="sm"
                  variant="danger"
                  aria-label={`${t('customers.delete')} ${customer.full_name}`}
                  title={t('customers.delete')}
                  onClick={() => onDelete(customer)}
                >
                  <Trash2 size={13} />
                </Button>
              </div>
            ),
          },
        ]}
      />
    </Card>
  );
}

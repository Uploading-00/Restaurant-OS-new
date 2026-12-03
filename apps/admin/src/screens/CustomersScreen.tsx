/**
 * Customers (Phase 7, customers.view / customers.manage): basic profiles only.
 * Loyalty points are explicitly out of scope (spec 24), so this screen stores
 * a name, a phone, an email and free-text notes — nothing financial.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Pencil, Plus, Trash2 } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import type { Customer, Paged } from '@ros/types';
import {
  Badge,
  Button,
  Card,
  ConfirmDialog,
  DataTable,
  Dialog,
  EmptyState,
  ErrorState,
  Field,
  Input,
  Spinner,
  Textarea,
  useToast,
} from '@ros/ui';

interface FormState {
  full_name: string;
  phone: string;
  email: string;
  notes: string;
}

const EMPTY: FormState = { full_name: '', phone: '', email: '', notes: '' };

export function CustomersScreen() {
  const { t } = useTranslation();
  const toast = useToast();
  const [items, setItems] = useState<Customer[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<Customer | null>(null);
  const [form, setForm] = useState<FormState>(EMPTY);
  const [busy, setBusy] = useState(false);
  const [toDelete, setToDelete] = useState<Customer | null>(null);

  const load = useCallback(async () => {
    setError(null);
    try {
      const data = await api.get<Paged<Customer>>('/customers?page_size=100');
      setItems(data.items);
    } catch (e) {
      setError(e instanceof ApiClientError ? e.message : t('errors.network'));
    } finally {
      setLoading(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const openCreate = () => {
    setEditing(null);
    setForm(EMPTY);
    setDialogOpen(true);
  };

  const openEdit = (customer: Customer) => {
    setEditing(customer);
    setForm({
      full_name: customer.full_name,
      phone: customer.phone ?? '',
      email: customer.email ?? '',
      notes: customer.notes ?? '',
    });
    setDialogOpen(true);
  };

  const save = async () => {
    setBusy(true);
    const payload = {
      full_name: form.full_name.trim(),
      phone: form.phone.trim() || null,
      email: form.email.trim() || null,
      notes: form.notes.trim() || null,
    };
    try {
      if (editing) {
        await api.patch(`/customers/${editing.id}`, payload);
      } else {
        await api.post('/customers', payload);
      }
      toast(t('customers.saved'), 'success');
      setDialogOpen(false);
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    if (!toDelete) return;
    setBusy(true);
    try {
      await api.delete(`/customers/${toDelete.id}`);
      setToDelete(null);
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  if (loading) return <Spinner />;
  if (error) return <ErrorState message={error} onRetry={() => void load()} />;

  return (
    <div className="ros-anim-in">
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14, flexWrap: 'wrap' }}>
        <h1 className="ros-page-title" style={{ margin: 0 }}>{t('customers.title')}</h1>
        <Button variant="primary" onClick={openCreate}>
          <Plus size={15} style={{ marginInlineEnd: 6 }} />
          {t('customers.add')}
        </Button>
      </div>
      <div className="ros-kpi__label" style={{ marginBottom: 12 }}>{t('customers.note')}</div>

      <Card>
        {items.length === 0 ? (
          <EmptyState message={t('customers.empty')} />
        ) : (
          <DataTable<Customer>
            rows={items}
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
                    <Button size="sm" onClick={() => openEdit(customer)} title={t('customers.edit')}>
                      <Pencil size={13} />
                    </Button>
                    <Button size="sm" variant="danger" onClick={() => setToDelete(customer)} title={t('customers.delete')}>
                      <Trash2 size={13} />
                    </Button>
                  </div>
                ),
              },
            ]}
          />
        )}
      </Card>

      <Dialog
        open={dialogOpen}
        onClose={() => setDialogOpen(false)}
        title={editing ? t('customers.edit') : t('customers.add')}
      >
        <div className="ros-grid" style={{ gridTemplateColumns: '1fr 1fr', gap: 10 }}>
          <Field label={t('customers.fullName')}>
            <Input
              value={form.full_name}
              onChange={(e) => setForm({ ...form, full_name: e.target.value })}
              autoFocus
            />
          </Field>
          <Field label={t('customers.phone')}>
            <Input
              value={form.phone}
              onChange={(e) => setForm({ ...form, phone: e.target.value })}
              inputMode="tel"
            />
          </Field>
          <Field label={t('customers.email')}>
            <Input
              value={form.email}
              onChange={(e) => setForm({ ...form, email: e.target.value })}
              inputMode="email"
            />
          </Field>
          <Field label={t('customers.notes')}>
            <Textarea value={form.notes} onChange={(e) => setForm({ ...form, notes: e.target.value })} />
          </Field>
        </div>
        <div className="ros-row" style={{ justifyContent: 'flex-end', marginTop: 16 }}>
          <Button onClick={() => setDialogOpen(false)}>✕</Button>
          <Button variant="primary" disabled={busy || !form.full_name.trim()} onClick={() => void save()}>
            {t('app.save')}
          </Button>
        </div>
      </Dialog>

      <ConfirmDialog
        open={!!toDelete}
        title={t('customers.delete')}
        message={t('customers.confirmDelete')}
        confirmLabel={t('customers.delete')}
        danger
        onConfirm={() => void remove()}
        onCancel={() => setToDelete(null)}
      />
    </div>
  );
}

/**
 * Customers (Phase 7, customers.view / customers.manage): basic profiles only.
 * Loyalty points are explicitly out of scope (spec 24), so this screen stores
 * a name, a phone, an email and free-text notes — nothing financial.
 *
 * This screen owns the state and the writes; `customers/` only renders.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Plus } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import type { Customer, Paged } from '@ros/types';
import { Button, ConfirmDialog, ErrorState, Spinner, useToast } from '@ros/ui';
import { CustomerDialog } from './customers/CustomerDialog';
import { CustomersTable } from './customers/CustomersTable';
import { EMPTY_FORM, formFor, type CustomerForm } from './customers/format';

export function CustomersScreen() {
  const { t } = useTranslation();
  const toast = useToast();
  const [items, setItems] = useState<Customer[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<Customer | null>(null);
  const [form, setForm] = useState<CustomerForm>(EMPTY_FORM);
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

  const fail = (e: unknown) =>
    toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');

  const openCreate = () => {
    setEditing(null);
    setForm(EMPTY_FORM);
    setDialogOpen(true);
  };

  const openEdit = (customer: Customer) => {
    setEditing(customer);
    setForm(formFor(customer));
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
      fail(e);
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
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  if (loading) return <Spinner />;
  if (error) return <ErrorState message={error} onRetry={() => void load()} />;

  return (
    <div className="ros-anim-in">
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14, flexWrap: 'wrap' }}>
        <h1 className="ros-page-title" style={{ margin: 0 }}>
          {t('customers.title')}
        </h1>
        <Button variant="primary" onClick={openCreate}>
          <Plus size={15} style={{ marginInlineEnd: 6 }} />
          {t('customers.add')}
        </Button>
      </div>
      <div className="ros-kpi__label" style={{ marginBottom: 12 }}>
        {t('customers.note')}
      </div>

      <CustomersTable customers={items} onEdit={openEdit} onDelete={setToDelete} />

      <CustomerDialog
        open={dialogOpen}
        editing={editing}
        form={form}
        busy={busy}
        onChange={(patch) => setForm({ ...form, ...patch })}
        onSubmit={() => void save()}
        onClose={() => setDialogOpen(false)}
      />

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

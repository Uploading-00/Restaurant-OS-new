/**
 * Employees (Phase 7, employees.view / employees.manage): the staff master
 * file. Each record may be linked to an existing login account; the login
 * identity itself is managed under Users. Payroll/wages are out of scope
 * (spec 24) and are deliberately absent.
 *
 * This screen owns the state and the writes; `employees/` only renders.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Plus } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import type { Employee, Paged } from '@ros/types';
import { Button, ConfirmDialog, ErrorState, Spinner, useToast } from '@ros/ui';
import { EmployeeDialog } from './employees/EmployeeDialog';
import { EmployeesTable } from './employees/EmployeesTable';
import { EMPTY_FORM, formFor, type EmployeeForm, type UserOption } from './employees/format';

export function EmployeesScreen({ canManageUsers }: { canManageUsers: boolean }) {
  const { t } = useTranslation();
  const toast = useToast();
  const [items, setItems] = useState<Employee[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<Employee | null>(null);
  const [form, setForm] = useState<EmployeeForm>(EMPTY_FORM);
  const [busy, setBusy] = useState(false);
  const [toDelete, setToDelete] = useState<Employee | null>(null);
  const [userOptions, setUserOptions] = useState<UserOption[]>([]);

  const load = useCallback(async () => {
    setError(null);
    try {
      const data = await api.get<Paged<Employee>>('/employees?page_size=100');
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

  // Login accounts for the link select — only fetched when the actor can
  // actually read users; the field hides otherwise.
  useEffect(() => {
    if (!dialogOpen || !canManageUsers) return;
    let cancelled = false;
    api
      .get<{ items: UserOption[] }>('/users?page_size=100')
      .then((data) => {
        if (!cancelled) setUserOptions(data.items);
      })
      .catch(() => {
        /* the select simply stays empty */
      });
    return () => {
      cancelled = true;
    };
  }, [dialogOpen, canManageUsers]);

  const fail = (e: unknown) => toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');

  const openCreate = () => {
    setEditing(null);
    setForm(EMPTY_FORM);
    setDialogOpen(true);
  };

  const openEdit = (employee: Employee) => {
    setEditing(employee);
    setForm(formFor(employee));
    setDialogOpen(true);
  };

  const save = async () => {
    setBusy(true);
    const payload = {
      full_name: form.full_name.trim(),
      position: form.position.trim() || null,
      phone: form.phone.trim() || null,
      email: form.email.trim() || null,
      hire_date: form.hire_date || null,
      user_id: form.user_id || null,
    };
    try {
      if (editing) {
        await api.patch(`/employees/${editing.id}`, payload);
      } else {
        await api.post('/employees', payload);
      }
      toast(t('employees.saved'), 'success');
      setDialogOpen(false);
      await load();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  const toggleActive = async (employee: Employee) => {
    try {
      await api.patch(`/employees/${employee.id}`, { is_active: !employee.is_active });
      await load();
    } catch (e) {
      fail(e);
    }
  };

  const remove = async () => {
    if (!toDelete) return;
    setBusy(true);
    try {
      await api.delete(`/employees/${toDelete.id}`);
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
          {t('employees.title')}
        </h1>
        <Button variant="primary" onClick={openCreate}>
          <Plus size={15} style={{ marginInlineEnd: 6 }} />
          {t('employees.add')}
        </Button>
      </div>
      <div className="ros-kpi__label" style={{ marginBottom: 12 }}>
        {t('employees.note')}
      </div>

      <EmployeesTable
        employees={items}
        onEdit={openEdit}
        onToggle={(employee) => void toggleActive(employee)}
        onDelete={setToDelete}
      />

      <EmployeeDialog
        open={dialogOpen}
        editing={editing}
        canManageUsers={canManageUsers}
        userOptions={userOptions}
        form={form}
        busy={busy}
        onChange={(patch) => setForm({ ...form, ...patch })}
        onSubmit={() => void save()}
        onClose={() => setDialogOpen(false)}
      />

      <ConfirmDialog
        open={!!toDelete}
        title={t('employees.delete')}
        message={t('employees.confirmDelete')}
        confirmLabel={t('employees.delete')}
        danger
        onConfirm={() => void remove()}
        onCancel={() => setToDelete(null)}
      />
    </div>
  );
}

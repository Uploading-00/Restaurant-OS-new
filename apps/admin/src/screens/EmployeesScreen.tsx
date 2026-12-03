/**
 * Employees (Phase 7, employees.view / employees.manage): the staff master
 * file. Each record may be linked to an existing login account; the login
 * identity itself is managed under Users. Payroll/wages are out of scope
 * (spec 24) and are deliberately absent.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Pencil, Plus, Power, Trash2 } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import type { Employee, Paged } from '@ros/types';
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
  Select,
  Spinner,
  useToast,
} from '@ros/ui';

interface FormState {
  full_name: string;
  position: string;
  phone: string;
  email: string;
  hire_date: string;
  user_id: string;
}

const EMPTY: FormState = { full_name: '', position: '', phone: '', email: '', hire_date: '', user_id: '' };

/** A login account the employee can be linked to (users.view required). */
interface UserOption {
  id: string;
  username: string;
}

export function EmployeesScreen({ canManageUsers }: { canManageUsers: boolean }) {
  const { t } = useTranslation();
  const toast = useToast();
  const [items, setItems] = useState<Employee[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<Employee | null>(null);
  const [form, setForm] = useState<FormState>(EMPTY);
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

  const openCreate = () => {
    setEditing(null);
    setForm(EMPTY);
    setDialogOpen(true);
  };

  const openEdit = (employee: Employee) => {
    setEditing(employee);
    setForm({
      full_name: employee.full_name,
      position: employee.position ?? '',
      phone: employee.phone ?? '',
      email: employee.email ?? '',
      hire_date: employee.hire_date ?? '',
      user_id: employee.user_id ?? '',
    });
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
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  const toggleActive = async (employee: Employee) => {
    try {
      await api.patch(`/employees/${employee.id}`, { is_active: !employee.is_active });
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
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
        <h1 className="ros-page-title" style={{ margin: 0 }}>{t('employees.title')}</h1>
        <Button variant="primary" onClick={openCreate}>
          <Plus size={15} style={{ marginInlineEnd: 6 }} />
          {t('employees.add')}
        </Button>
      </div>
      <div className="ros-kpi__label" style={{ marginBottom: 12 }}>{t('employees.note')}</div>

      <Card>
        {items.length === 0 ? (
          <EmptyState message={t('employees.empty')} />
        ) : (
          <DataTable<Employee>
            rows={items}
            rowKey={(employee) => employee.id}
            columns={[
              {
                key: 'number',
                header: t('employees.number'),
                render: (employee) => <span className="ros-num">{employee.employee_number}</span>,
              },
              {
                key: 'name',
                header: t('employees.fullName'),
                render: (employee) => <b>{employee.full_name}</b>,
              },
              {
                key: 'position',
                header: t('employees.position'),
                render: (employee) => employee.position ?? '—',
              },
              {
                key: 'phone',
                header: t('employees.phone'),
                render: (employee) => <span className="ros-num">{employee.phone ?? '—'}</span>,
              },
              {
                key: 'account',
                header: t('employees.account'),
                render: (employee) => employee.username ?? t('employees.noAccount'),
              },
              {
                key: 'status',
                header: t('employees.status'),
                render: (employee) => (
                  <Badge tone={employee.is_active ? 'success' : 'danger'}>
                    {employee.is_active ? t('employees.active') : t('employees.inactive')}
                  </Badge>
                ),
              },
              {
                key: 'actions',
                header: '',
                render: (employee) => (
                  <div className="ros-row" style={{ gap: 6, justifyContent: 'flex-end' }}>
                    <Button size="sm" onClick={() => openEdit(employee)} title={t('employees.edit')}>
                      <Pencil size={13} />
                    </Button>
                    <Button
                      size="sm"
                      onClick={() => void toggleActive(employee)}
                      title={employee.is_active ? t('employees.deactivate') : t('employees.activate')}
                    >
                      <Power size={13} />
                    </Button>
                    <Button size="sm" variant="danger" onClick={() => setToDelete(employee)} title={t('employees.delete')}>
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
        title={editing ? t('employees.edit') : t('employees.add')}
      >
        <div className="ros-grid" style={{ gridTemplateColumns: '1fr 1fr', gap: 10 }}>
          <Field label={t('employees.fullName')}>
            <Input
              value={form.full_name}
              onChange={(e) => setForm({ ...form, full_name: e.target.value })}
              autoFocus
            />
          </Field>
          <Field label={t('employees.position')}>
            <Input
              value={form.position}
              onChange={(e) => setForm({ ...form, position: e.target.value })}
            />
          </Field>
          <Field label={t('employees.phone')}>
            <Input
              value={form.phone}
              onChange={(e) => setForm({ ...form, phone: e.target.value })}
              inputMode="tel"
            />
          </Field>
          <Field label={t('employees.email')}>
            <Input
              value={form.email}
              onChange={(e) => setForm({ ...form, email: e.target.value })}
              inputMode="email"
            />
          </Field>
          <Field label={t('employees.hireDate')}>
            <Input
              type="date"
              value={form.hire_date}
              onChange={(e) => setForm({ ...form, hire_date: e.target.value })}
            />
          </Field>
          {canManageUsers && (
            <Field label={t('employees.account')}>
              <Select
                value={form.user_id}
                onChange={(e) => setForm({ ...form, user_id: e.target.value })}
              >
                <option value="">{t('employees.noAccount')}</option>
                {userOptions.map((u) => (
                  <option key={u.id} value={u.id}>
                    {u.username}
                  </option>
                ))}
              </Select>
            </Field>
          )}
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

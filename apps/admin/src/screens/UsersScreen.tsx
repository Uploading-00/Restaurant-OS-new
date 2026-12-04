/**
 * Users management (users.view / users.manage server-side permissions).
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { User } from '@ros/types';
import { Badge, Button, Card, ConfirmDialog, DataTable, Dialog, Field, Input, useToast } from '@ros/ui';

interface RoleRef {
  id: string;
  name: string;
}

export function UsersScreen({ onChanged, canManage }: { onChanged: () => void; canManage: boolean }) {
  const { t } = useTranslation();
  const toast = useToast();
  const [users, setUsers] = useState<User[]>([]);
  const [roles, setRoles] = useState<RoleRef[]>([]);
  const [open, setOpen] = useState(false);
  const [editing, setEditing] = useState<User | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<User | null>(null);
  const [busy, setBusy] = useState(false);

  // Per-user permission overrides: 'inherit' entries are absent from the PUT
  // payload; grant/deny map to user_permissions.granted true/false.
  type OverrideMode = 'inherit' | 'grant' | 'deny';
  const [overridesFor, setOverridesFor] = useState<User | null>(null);
  const [overrideDraft, setOverrideDraft] = useState<Record<string, OverrideMode>>({});
  const [permList, setPermList] = useState<{ code: string; module: string }[]>([]);
  const [overridesBusy, setOverridesBusy] = useState(false);

  const openOverrides = async (u: User) => {
    try {
      const [perms, current] = await Promise.all([
        api.get<{ items: { code: string; module: string }[] }>('/permissions'),
        api.get<{ items: { code: string; granted: boolean }[] }>(
          `/users/${u.id}/permission-overrides`,
        ),
      ]);
      setPermList(perms.items);
      const draft: Record<string, OverrideMode> = {};
      for (const p of perms.items) draft[p.code] = 'inherit';
      for (const o of current.items) draft[o.code] = o.granted ? 'grant' : 'deny';
      setOverrideDraft(draft);
      setOverridesFor(u);
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    }
  };

  const saveOverrides = async () => {
    const target = overridesFor;
    if (!target) return;
    setOverridesBusy(true);
    try {
      const overrides = Object.entries(overrideDraft)
        .filter(([, mode]) => mode !== 'inherit')
        .map(([code, mode]) => ({ code, granted: mode === 'grant' }));
      await api.put(`/users/${target.id}/permission-overrides`, { overrides });
      toast(t('overrides.saved'), 'success');
      setOverridesFor(null);
      onChanged();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setOverridesBusy(false);
    }
  };

  const [form, setForm] = useState({ username: '', full_name: '', password: '', pin: '', role_ids: [] as string[] });

  const load = useCallback(async () => {
    try {
      const [u, r] = await Promise.all([
        api.get<{ items: User[] }>('/users?page_size=100'),
        api.get<{ items: { id: string; name: string; is_system: boolean }[] }>('/roles'),
      ]);
      setUsers(u.items);
      setRoles(r.items.map((x) => ({ id: x.id, name: x.name })));
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const guard = (e: unknown): string => (e instanceof ApiClientError ? e.message : t('errors.network'));

  const submit = async () => {
    setBusy(true);
    try {
      if (editing) {
        await api.patch(`/users/${editing.id}`, {
          full_name: form.full_name || undefined,
          role_ids: undefined,
          pin: form.pin || undefined,
          password: form.password || undefined,
        });
        await api.put(`/users/${editing.id}/roles`, { role_ids: form.role_ids });
        toast(t('app.save') + ' ✓', 'success');
      } else {
        await api.post('/users', {
          username: form.username,
          full_name: form.full_name || undefined,
          password: form.password,
          pin: form.pin || undefined,
          role_ids: form.role_ids,
        });
        toast(t('users.created'), 'success');
      }
      setOpen(false);
      setEditing(null);
      setForm({ username: '', full_name: '', password: '', pin: '', role_ids: [] });
      await load();
      onChanged();
    } catch (e) {
      toast(guard(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const toggleActive = async (user: User) => {
    try {
      await api.patch(`/users/${user.id}`, { is_active: !user_is_active(user) });
      await load();
    } catch (e) {
      toast(guard(e), 'error');
    }
  };

  const user_is_active = (u: User) => u.is_active !== false;

  const revokeSessions = async (user: User) => {
    try {
      await api.post(`/users/${user.id}/revoke-sessions`);
      toast(t('users.sessionsRevoked'), 'success');
    } catch (e) {
      toast(guard(e), 'error');
    }
  };

  const remove = async () => {
    if (!confirmDelete) return;
    try {
      await api.delete(`/users/${confirmDelete.id}`);
      setConfirmDelete(null);
      await load();
    } catch (e) {
      toast(guard(e), 'error');
    }
  };

  return (
    <div>
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14 }}>
        <h2 style={{ margin: 0 }}>{t('nav.users')}</h2>
        <Button
          variant="primary"
          onClick={() => {
            setEditing(null);
            setForm({ username: '', full_name: '', password: '', pin: '', role_ids: [] });
            setOpen(true);
          }}
        >
          + {t('app.create')}
        </Button>
      </div>

      <Card>
        <DataTable
          rows={users}
          rowKey={(u) => u.id}
          columns={[
            { key: 'username', header: t('users.username'), render: (u) => <strong>{u.username}</strong> },
            { key: 'name', header: t('users.fullName'), render: (u) => u.full_name ?? '—' },
            {
              key: 'roles',
              header: t('users.roles'),
              render: (u) => u.roles.map((r) => r.name).join(', ') || '—',
            },
            {
              key: 'active',
              header: t('users.active'),
              render: (u) => (user_is_active(u) ? <Badge tone="success">✓</Badge> : <Badge tone="danger">✕</Badge>),
            },
            {
              key: 'actions',
              header: '',
              render: (u) => (
                <div className="ros-row">
                  <Button
                    className="ros-btn--sm"
                    onClick={() => {
                      setEditing(u);
                      setForm({
                        username: u.username,
                        full_name: u.full_name ?? '',
                        password: '',
                        pin: '',
                        role_ids: u.roles.map((r) => r.id),
                      });
                      setOpen(true);
                    }}
                  >
                    {t('app.edit')}
                  </Button>
                  {canManage && (
                    <Button className="ros-btn--sm" onClick={() => void openOverrides(u)}>
                      🔐
                    </Button>
                  )}
                  <Button
                    className="ros-btn--sm"
                    aria-label={`${t('users.sessionsRevoked')} ${u.username}`}
                    title={t('users.sessionsRevoked')}
                    onClick={() => void revokeSessions(u)}
                  >
                    ⏻
                  </Button>
                  <Button
                    className="ros-btn--sm"
                    aria-label={`${user_is_active(u) ? t('employees.deactivate') : t('employees.activate')} ${u.username}`}
                    title={user_is_active(u) ? t('employees.deactivate') : t('employees.activate')}
                    onClick={() => void toggleActive(u)}
                  >
                    {user_is_active(u) ? '⛔' : '✅'}
                  </Button>
                  <Button
                    className="ros-btn--sm ros-btn--danger"
                    aria-label={`${t('app.delete')} ${u.username}`}
                    title={t('app.delete')}
                    onClick={() => setConfirmDelete(u)}
                  >
                    🗑
                  </Button>
                </div>
              ),
            },
          ]}
        />
      </Card>

      <Dialog open={open} onClose={() => setOpen(false)} title={editing ? t('app.edit') : t('app.create')}>
        <Field label={t('users.username')}>
          <Input
            value={form.username}
            disabled={Boolean(editing)}
            onChange={(e) => setForm({ ...form, username: e.target.value })}
            placeholder="cashier2"
          />
        </Field>
        <Field label={t('users.fullName')}>
          <Input value={form.full_name} onChange={(e) => setForm({ ...form, full_name: e.target.value })} />
        </Field>
        <Field label={t('users.password')}>
          <Input type="password" value={form.password} onChange={(e) => setForm({ ...form, password: e.target.value })} />
        </Field>
        <Field label={`${t('users.pin')} (4-6)`}>
          <Input
            inputMode="numeric"
            maxLength={6}
            value={form.pin}
            onChange={(e) => setForm({ ...form, pin: e.target.value.replace(/\D/g, '') })}
          />
        </Field>
        <Field label={t('users.roles')}>
          <div className="ros-grid" style={{ gridTemplateColumns: '1fr 1fr' }}>
            {roles.map((r) => (
              <label key={r.id} className="ros-row" style={{ fontSize: 13 }}>
                <input
                  type="checkbox"
                  checked={form.role_ids.includes(r.id)}
                  onChange={(e) =>
                    setForm({
                      ...form,
                      role_ids: e.target.checked ? [...form.role_ids, r.id] : form.role_ids.filter((id) => id !== r.id),
                    })
                  }
                />
                {r.name}
              </label>
            ))}
          </div>
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={busy || (!editing && !form.username) || (!editing && form.password.length < 10)} onClick={() => void submit()}>
          {t('app.save')}
        </Button>
      </Dialog>

      {/* Per-user permission overrides: tri-state per permission; grants are
          bounded server-side by assert_can_grant. */}
      <Dialog
        open={overridesFor !== null}
        onClose={() => setOverridesFor(null)}
        title={t('overrides.title', { name: overridesFor?.username ?? '' })}
        wide
      >
        <p style={{ color: 'var(--ros-text-muted)', fontSize: 13 }}>{t('overrides.note')}</p>
        <div style={{ maxHeight: '55vh', overflowY: 'auto' }}>
          {Object.entries(
            permList.reduce<Record<string, { code: string; module: string }[]>>((acc, p) => {
              (acc[p.module] ||= []).push(p);
              return acc;
            }, {}),
          ).map(([module, perms]) => (
            <div key={module} style={{ marginBottom: 14 }}>
              <strong style={{ fontSize: 12.5 }}>{module}</strong>
              {perms.map((p) => (
                <div
                  key={p.code}
                  className="ros-row ros-row--spread"
                  style={{ padding: '4px 0', borderBottom: '1px solid var(--ros-border)', fontSize: 12.5 }}
                >
                  <span>{p.code}</span>
                  <span className="ros-row" style={{ gap: 10 }}>
                    {(['inherit', 'grant', 'deny'] as OverrideMode[]).map((mode) => (
                      <label key={mode} className="ros-row" style={{ gap: 4, fontSize: 12 }}>
                        <input
                          type="radio"
                          name={`ovr-${p.code}`}
                          checked={overrideDraft[p.code] === mode}
                          onChange={() => setOverrideDraft({ ...overrideDraft, [p.code]: mode })}
                        />
                        {t(`overrides.${mode}`)}
                      </label>
                    ))}
                  </span>
                </div>
              ))}
            </div>
          ))}
        </div>
        <div className="ros-row" style={{ justifyContent: 'flex-end', marginTop: 16 }}>
          <Button onClick={() => setOverridesFor(null)}>{t('app.cancel')}</Button>
          <Button variant="primary" disabled={overridesBusy} onClick={() => void saveOverrides()}>
            {t('app.save')}
          </Button>
        </div>
      </Dialog>

      <ConfirmDialog
        open={Boolean(confirmDelete)}
        title={t('app.delete')}
        message={confirmDelete?.username}
        confirmLabel={t('app.delete')}
        danger
        onConfirm={() => void remove()}
        onCancel={() => setConfirmDelete(null)}
      />
    </div>
  );
}

/**
 * Users management (users.view / users.manage server-side permissions).
 *
 * This screen owns the state and the writes; `users/` renders it.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { User } from '@ros/types';
import { Button, ConfirmDialog, useToast } from '@ros/ui';
import { EMPTY_FORM, formFor, isActive, type UserForm } from './users/format';
import { OverridesDialog, UserFormDialog, type OverrideMode } from './users/UserDialogs';
import { UsersTable } from './users/UsersTable';

interface RoleRef {
  id: string;
  name: string;
}

interface PermRef {
  code: string;
  module: string;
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
  const [overridesFor, setOverridesFor] = useState<User | null>(null);
  const [overrideDraft, setOverrideDraft] = useState<Record<string, OverrideMode>>({});
  const [permList, setPermList] = useState<PermRef[]>([]);
  const [overridesBusy, setOverridesBusy] = useState(false);

  const [form, setForm] = useState<UserForm>(EMPTY_FORM);
  const patchForm = (patch: Partial<UserForm>) => setForm((f) => ({ ...f, ...patch }));

  const guard = (e: unknown): string => (e instanceof ApiClientError ? e.message : t('errors.network'));

  const openOverrides = async (u: User) => {
    try {
      const [perms, current] = await Promise.all([
        api.get<{ items: PermRef[] }>('/permissions'),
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
      toast(guard(e), 'error');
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
      toast(guard(e), 'error');
    } finally {
      setOverridesBusy(false);
    }
  };

  const load = useCallback(async () => {
    try {
      const [u, r] = await Promise.all([
        api.get<{ items: User[] }>('/users?page_size=100'),
        api.get<{ items: { id: string; name: string; is_system: boolean }[] }>('/roles'),
      ]);
      setUsers(u.items);
      setRoles(r.items.map((x) => ({ id: x.id, name: x.name })));
    } catch (e) {
      toast(guard(e), 'error');
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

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
      setForm(EMPTY_FORM);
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
      await api.patch(`/users/${user.id}`, { is_active: !isActive(user) });
      await load();
    } catch (e) {
      toast(guard(e), 'error');
    }
  };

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

  const startCreate = () => {
    setEditing(null);
    setForm(EMPTY_FORM);
    setOpen(true);
  };

  const startEdit = (u: User) => {
    setEditing(u);
    setForm(formFor(u));
    setOpen(true);
  };

  return (
    <div>
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14 }}>
        <h2 style={{ margin: 0 }}>{t('nav.users')}</h2>
        <Button variant="primary" onClick={startCreate}>
          + {t('app.create')}
        </Button>
      </div>

      <UsersTable
        users={users}
        canManage={canManage}
        onEdit={startEdit}
        onOverrides={(u) => void openOverrides(u)}
        onRevoke={(u) => void revokeSessions(u)}
        onToggle={(u) => void toggleActive(u)}
        onDelete={setConfirmDelete}
      />

      <UserFormDialog
        open={open}
        editing={editing}
        roles={roles}
        form={form}
        busy={busy}
        onChange={patchForm}
        onSubmit={() => void submit()}
        onClose={() => setOpen(false)}
      />

      <OverridesDialog
        target={overridesFor}
        permList={permList}
        draft={overrideDraft}
        busy={overridesBusy}
        onDraft={(code, mode) => setOverrideDraft((d) => ({ ...d, [code]: mode }))}
        onSave={() => void saveOverrides()}
        onClose={() => setOverridesFor(null)}
      />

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

/**
 * The two dialogs of the users screen: the account form (create / edit) and the
 * per-user permission overrides (tri-state per permission; grants are bounded
 * server-side by assert_can_grant).
 */
import { useTranslation } from 'react-i18next';
import type { User } from '@ros/types';
import { Button, Dialog, Field, Input } from '@ros/ui';
import type { UserForm } from './format';

export type OverrideMode = 'inherit' | 'grant' | 'deny';

interface RoleRef {
  id: string;
  name: string;
}

export function UserFormDialog({
  open,
  editing,
  roles,
  form,
  busy,
  onChange,
  onSubmit,
  onClose,
}: {
  open: boolean;
  editing: User | null;
  roles: RoleRef[];
  form: UserForm;
  busy: boolean;
  onChange: (patch: Partial<UserForm>) => void;
  onSubmit: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onClose={onClose} title={editing ? t('app.edit') : t('app.create')}>
      <Field label={t('users.username')}>
        <Input
          value={form.username}
          disabled={Boolean(editing)}
          onChange={(e) => onChange({ username: e.target.value })}
          placeholder="cashier2"
        />
      </Field>
      <Field label={t('users.fullName')}>
        <Input value={form.full_name} onChange={(e) => onChange({ full_name: e.target.value })} />
      </Field>
      <Field label={t('users.password')}>
        <Input
          type="password"
          value={form.password}
          onChange={(e) => onChange({ password: e.target.value })}
        />
      </Field>
      <Field label={`${t('users.pin')} (4-6)`}>
        <Input
          inputMode="numeric"
          maxLength={6}
          value={form.pin}
          onChange={(e) => onChange({ pin: e.target.value.replace(/\D/g, '') })}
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
                  onChange({
                    role_ids: e.target.checked
                      ? [...form.role_ids, r.id]
                      : form.role_ids.filter((id) => id !== r.id),
                  })
                }
              />
              {r.name}
            </label>
          ))}
        </div>
      </Field>
      <Button
        variant="primary"
        style={{ width: '100%' }}
        disabled={busy || (!editing && !form.username) || (!editing && form.password.length < 10)}
        onClick={onSubmit}
      >
        {t('app.save')}
      </Button>
    </Dialog>
  );
}

export function OverridesDialog({
  target,
  permList,
  draft,
  busy,
  onDraft,
  onSave,
  onClose,
}: {
  target: User | null;
  permList: { code: string; module: string }[];
  draft: Record<string, OverrideMode>;
  busy: boolean;
  onDraft: (code: string, mode: OverrideMode) => void;
  onSave: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const byModule = permList.reduce<Record<string, { code: string; module: string }[]>>(
    (acc, p) => {
      (acc[p.module] ||= []).push(p);
      return acc;
    },
    {},
  );

  return (
    <Dialog
      open={target !== null}
      onClose={onClose}
      title={t('overrides.title', { name: target?.username ?? '' })}
      wide
    >
      <p style={{ color: 'var(--ros-text-muted)', fontSize: 13 }}>{t('overrides.note')}</p>
      <div style={{ maxHeight: '55vh', overflowY: 'auto' }}>
        {Object.entries(byModule).map(([module, perms]) => (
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
                        checked={draft[p.code] === mode}
                        onChange={() => onDraft(p.code, mode)}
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
        <Button onClick={onClose}>{t('app.cancel')}</Button>
        <Button variant="primary" disabled={busy} onClick={onSave}>
          {t('app.save')}
        </Button>
      </div>
    </Dialog>
  );
}

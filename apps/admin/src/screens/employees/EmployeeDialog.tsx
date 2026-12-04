/** The employee form dialog (create / edit), including the optional account link. */
import { useTranslation } from 'react-i18next';
import type { Employee } from '@ros/types';
import { Button, Dialog, Field, Input, Select } from '@ros/ui';
import type { EmployeeForm, UserOption } from './format';

export function EmployeeDialog({
  open,
  editing,
  canManageUsers,
  userOptions,
  form,
  busy,
  onChange,
  onSubmit,
  onClose,
}: {
  open: boolean;
  editing: Employee | null;
  canManageUsers: boolean;
  userOptions: UserOption[];
  form: EmployeeForm;
  busy: boolean;
  onChange: (patch: Partial<EmployeeForm>) => void;
  onSubmit: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={editing ? t('employees.edit') : t('employees.add')}
    >
      <div className="ros-grid" style={{ gridTemplateColumns: '1fr 1fr', gap: 10 }}>
        <Field label={t('employees.fullName')}>
          <Input
            value={form.full_name}
            onChange={(e) => onChange({ full_name: e.target.value })}
            autoFocus
          />
        </Field>
        <Field label={t('employees.position')}>
          <Input value={form.position} onChange={(e) => onChange({ position: e.target.value })} />
        </Field>
        <Field label={t('employees.phone')}>
          <Input
            value={form.phone}
            onChange={(e) => onChange({ phone: e.target.value })}
            inputMode="tel"
          />
        </Field>
        <Field label={t('employees.email')}>
          <Input
            value={form.email}
            onChange={(e) => onChange({ email: e.target.value })}
            inputMode="email"
          />
        </Field>
        <Field label={t('employees.hireDate')}>
          <Input
            type="date"
            value={form.hire_date}
            onChange={(e) => onChange({ hire_date: e.target.value })}
          />
        </Field>
        {canManageUsers && (
          <Field label={t('employees.account')}>
            <Select value={form.user_id} onChange={(e) => onChange({ user_id: e.target.value })}>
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
        <Button onClick={onClose}>✕</Button>
        <Button variant="primary" disabled={busy || !form.full_name.trim()} onClick={onSubmit}>
          {t('app.save')}
        </Button>
      </div>
    </Dialog>
  );
}

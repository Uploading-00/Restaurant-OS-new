/** The customer form dialog (create / edit). */
import { useTranslation } from 'react-i18next';
import type { Customer } from '@ros/types';
import { Button, Dialog, Field, Input, Textarea } from '@ros/ui';
import type { CustomerForm } from './format';

export function CustomerDialog({
  open,
  editing,
  form,
  busy,
  onChange,
  onSubmit,
  onClose,
}: {
  open: boolean;
  editing: Customer | null;
  form: CustomerForm;
  busy: boolean;
  onChange: (patch: Partial<CustomerForm>) => void;
  onSubmit: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={editing ? t('customers.edit') : t('customers.add')}
    >
      <div className="ros-grid" style={{ gridTemplateColumns: '1fr 1fr', gap: 10 }}>
        <Field label={t('customers.fullName')}>
          <Input
            value={form.full_name}
            onChange={(e) => onChange({ full_name: e.target.value })}
            autoFocus
          />
        </Field>
        <Field label={t('customers.phone')}>
          <Input
            value={form.phone}
            onChange={(e) => onChange({ phone: e.target.value })}
            inputMode="tel"
          />
        </Field>
        <Field label={t('customers.email')}>
          <Input
            value={form.email}
            onChange={(e) => onChange({ email: e.target.value })}
            inputMode="email"
          />
        </Field>
        <Field label={t('customers.notes')}>
          <Textarea value={form.notes} onChange={(e) => onChange({ notes: e.target.value })} />
        </Field>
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

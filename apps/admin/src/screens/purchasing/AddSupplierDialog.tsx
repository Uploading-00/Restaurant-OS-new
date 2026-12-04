/** New supplier: name (required), phone and email. */
import { useTranslation } from 'react-i18next';
import { Button, Dialog, Field, Input } from '@ros/ui';

export function AddSupplierDialog({
  open,
  onClose,
  name,
  onNameChange,
  phone,
  onPhoneChange,
  email,
  onEmailChange,
  busy,
  onCreate,
}: {
  open: boolean;
  onClose: () => void;
  name: string;
  onNameChange: (value: string) => void;
  phone: string;
  onPhoneChange: (value: string) => void;
  email: string;
  onEmailChange: (value: string) => void;
  busy: boolean;
  onCreate: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onClose={onClose} title={t('purchasing.addSupplier')}>
      <Field label={t('purchasing.supplierName')}>
        <Input value={name} onChange={(e) => onNameChange(e.target.value)} />
      </Field>
      <Field label={t('purchasing.phone')}>
        <Input value={phone} onChange={(e) => onPhoneChange(e.target.value)} />
      </Field>
      <Field label={t('purchasing.email')}>
        <Input value={email} onChange={(e) => onEmailChange(e.target.value)} />
      </Field>
      <Button
        variant="primary"
        style={{ width: '100%' }}
        disabled={busy || !name.trim()}
        onClick={onCreate}
      >
        {t('app.create')}
      </Button>
    </Dialog>
  );
}

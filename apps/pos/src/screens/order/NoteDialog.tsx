/** Per-line kitchen note. */
import { useTranslation } from 'react-i18next';
import { Button, Dialog, Field, Textarea } from '@ros/ui';

export function NoteDialog({
  open,
  onClose,
  value,
  onValue,
  busy,
  onSave,
}: {
  open: boolean;
  onClose: () => void;
  value: string;
  onValue: (value: string) => void;
  busy: boolean;
  onSave: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onClose={onClose} title={t('order.kitchenNotes')}>
      <Field label={t('order.notes')}>
        <Textarea value={value} onChange={(e) => onValue(e.target.value)} rows={3} />
      </Field>
      <Button variant="primary" style={{ width: '100%' }} disabled={busy} onClick={onSave}>
        {t('app.save')}
      </Button>
    </Dialog>
  );
}

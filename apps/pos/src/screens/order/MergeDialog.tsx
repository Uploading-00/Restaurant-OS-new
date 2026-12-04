/** Merge another order into this one (source identified by its id). */
import { useTranslation } from 'react-i18next';
import { Button, Dialog, Field, Input } from '@ros/ui';

export function MergeDialog({
  open,
  onClose,
  source,
  onSource,
  onConfirm,
}: {
  open: boolean;
  onClose: () => void;
  source: string;
  onSource: (value: string) => void;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onClose={onClose} title={t('order.merge')}>
      <Field label={t('order.mergeSource')}>
        <Input value={source} onChange={(e) => onSource(e.target.value)} placeholder="order id" />
      </Field>
      <Button variant="primary" style={{ width: '100%' }} disabled={!source} onClick={onConfirm}>
        {t('order.merge')}
      </Button>
    </Dialog>
  );
}

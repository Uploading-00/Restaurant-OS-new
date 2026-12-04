/** Cancel the order: a reason is required by the server, so it gates the button. */
import { useTranslation } from 'react-i18next';
import { Button, Dialog, Field, Textarea } from '@ros/ui';

export function CancelDialog({
  open,
  onClose,
  reason,
  onReason,
  onConfirm,
}: {
  open: boolean;
  onClose: () => void;
  reason: string;
  onReason: (value: string) => void;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onClose={onClose} title={t('order.cancelOrder')}>
      <Field label={t('order.cancelReason')}>
        <Textarea value={reason} onChange={(e) => onReason(e.target.value)} />
      </Field>
      <Button
        variant="danger"
        style={{ width: '100%' }}
        disabled={!reason.trim()}
        onClick={onConfirm}
      >
        {t('order.cancelOrder')}
      </Button>
    </Dialog>
  );
}

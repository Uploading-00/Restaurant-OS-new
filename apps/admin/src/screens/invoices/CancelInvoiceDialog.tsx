/**
 * Refund/cancel flow — the written reason lives inside the dialog and the
 * confirm button stays disabled until it exists. Irreversible.
 */
import { useTranslation } from 'react-i18next';
import type { InvoiceSummary } from '@ros/types';
import { Button, Dialog, Textarea } from '@ros/ui';

export function CancelInvoiceDialog({
  target,
  reason,
  busy,
  onReason,
  onConfirm,
  onClose,
}: {
  target: InvoiceSummary | null;
  reason: string;
  busy: boolean;
  onReason: (value: string) => void;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog
      open={target !== null}
      onClose={onClose}
      title={`${t('invoices.cancel')} — ${target?.invoice_number ?? ''}`}
    >
      <p style={{ color: 'var(--ros-text-muted)' }}>{t('invoices.cancelNote')}</p>
      <Textarea
        value={reason}
        onChange={(e) => onReason(e.target.value)}
        placeholder={t('invoices.cancelReasonPrompt')}
        aria-label={t('invoices.cancelReasonPrompt')}
      />
      <div className="ros-row" style={{ justifyContent: 'flex-end', marginTop: 16, gap: 8 }}>
        <Button onClick={onClose}>{t('app.cancel')}</Button>
        <Button variant="danger" disabled={busy || !reason.trim()} onClick={onConfirm}>
          {t('invoices.cancel')}
        </Button>
      </div>
    </Dialog>
  );
}

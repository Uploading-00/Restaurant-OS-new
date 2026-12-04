/**
 * PO detail: the lines, what was already received, and the per-line quantity
 * inputs that only a `sent` order offers. Receiving posts stock server-side.
 */
import { useTranslation } from 'react-i18next';
import { Badge, Button, Dialog, Input } from '@ros/ui';
import { poNumber, statusTone } from './format';
import type { PoDetail } from './types';

export function ReceivePurchaseOrderDialog({
  detail,
  onClose,
  receiveQty,
  onReceiveQtyChange,
  busy,
  onConfirm,
}: {
  detail: PoDetail | null;
  onClose: () => void;
  receiveQty: Record<string, string>;
  onReceiveQtyChange: (qty: Record<string, string>) => void;
  busy: boolean;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog
      open={Boolean(detail)}
      onClose={onClose}
      title={detail ? poNumber(detail.order) : ''}
      wide
    >
      {detail && (
        <>
          <div className="ros-row" style={{ gap: 10, marginBottom: 12 }}>
            <Badge tone={statusTone(detail.order.status)}>{t(`purchasing.${detail.order.status}`)}</Badge>
            <span>{detail.order.supplier_name}</span>
            <span className="ros-num ros-muted">{parseFloat(detail.order.total).toFixed(2)} SAR</span>
          </div>
          <div style={{ maxHeight: 320, overflowY: 'auto' }}>
            {detail.lines.map((l) => (
              <div
                key={l.id}
                className="ros-row ros-row--spread"
                style={{ padding: '8px 0', borderBottom: '1px solid var(--ros-border)', flexWrap: 'wrap' }}
              >
                <div>
                  <strong>{l.item_name}</strong>
                  <div className="ros-muted ros-num" style={{ fontSize: 12 }}>
                    {t('purchasing.ordered')}: {parseFloat(l.quantity).toLocaleString()} {l.unit} ·{' '}
                    {t('purchasing.receivedQty')}: {parseFloat(l.received_quantity).toLocaleString()} ·{' '}
                    {l.unit_cost}
                  </div>
                </div>
                {detail.order.status === 'sent' &&
                  parseFloat(l.received_quantity) < parseFloat(l.quantity) && (
                    <Input
                      type="number"
                      step="0.001"
                      placeholder={t('purchasing.receiveQty')}
                      value={receiveQty[l.id] ?? ''}
                      onChange={(e) => onReceiveQtyChange({ ...receiveQty, [l.id]: e.target.value })}
                      style={{ width: 130 }}
                    />
                  )}
              </div>
            ))}
          </div>
          {detail.order.status === 'sent' && (
            <Button
              variant="success"
              style={{ width: '100%', marginTop: 12 }}
              disabled={busy}
              onClick={onConfirm}
            >
              {t('purchasing.receive')}
            </Button>
          )}
        </>
      )}
    </Dialog>
  );
}

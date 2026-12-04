/**
 * Purchase orders with the send/receive/cancel actions their status allows.
 * Presentational — the screen owns the fetches and the writes.
 */
import { useTranslation } from 'react-i18next';
import type { PurchaseOrder } from '@ros/types';
import { Badge, Button, Card } from '@ros/ui';
import { poNumber, statusTone } from './format';

export function PurchaseOrderList({
  orders,
  onOpen,
  onSend,
  onCancel,
}: {
  orders: PurchaseOrder[];
  onOpen: (po: PurchaseOrder) => void;
  onSend: (po: PurchaseOrder) => void;
  onCancel: (po: PurchaseOrder) => void;
}) {
  const { t } = useTranslation();

  return (
    <Card>
      {orders.map((po) => (
        <div
          key={po.id}
          className="ros-row ros-row--spread"
          style={{ padding: '12px 0', borderBottom: '1px solid var(--ros-border)' }}
        >
          <div style={{ cursor: 'pointer' }} onClick={() => onOpen(po)}>
            <strong className="ros-num">{poNumber(po)}</strong>
            <span style={{ marginInlineStart: 10 }}>{po.supplier_name}</span>
            <div className="ros-muted ros-num" style={{ fontSize: 12, marginTop: 2 }}>
              {parseFloat(po.total).toFixed(2)} SAR · {new Date(po.created_at).toLocaleDateString()}
            </div>
          </div>
          <div className="ros-row" style={{ gap: 6 }}>
            <Badge tone={statusTone(po.status)}>{t(`purchasing.${po.status}`)}</Badge>
            {po.status === 'draft' && (
              <Button className="ros-btn--sm" variant="primary" onClick={() => onSend(po)}>
                {t('purchasing.sendPo')}
              </Button>
            )}
            {po.status === 'sent' && (
              <Button className="ros-btn--sm" variant="success" onClick={() => onOpen(po)}>
                {t('purchasing.receive')}
              </Button>
            )}
            {(po.status === 'draft' || po.status === 'sent') && (
              <Button className="ros-btn--sm ros-btn--danger" onClick={() => onCancel(po)}>
                {t('purchasing.cancelPo')}
              </Button>
            )}
          </div>
        </div>
      ))}
    </Card>
  );
}

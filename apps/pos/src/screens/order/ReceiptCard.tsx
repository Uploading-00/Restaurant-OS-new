/** The receipt of the last invoice, with the browser and server print paths. */
import { useTranslation } from 'react-i18next';
import type { Invoice } from '@ros/types';
import { Button, Card } from '@ros/ui';

export function ReceiptCard({
  invoice,
  onPrint,
  onPrintServer,
}: {
  invoice: Invoice;
  onPrint: () => void;
  onPrintServer: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Card title={`${t('checkout.receipt')} ${invoice.invoice_number}`} style={{ marginTop: 12 }}>
      <div className="ros-print-area" style={{ fontSize: 12 }}>
        {invoice.items.map((it, idx) => (
          <div key={idx} className="ros-row ros-row--spread">
            <span>{it.quantity} × {it.name}</span>
            <span>{it.line_total}</span>
          </div>
        ))}
        <hr />
        <div className="ros-row ros-row--spread"><strong>{t('order.total')}</strong><strong>{invoice.total}</strong></div>
      </div>
      <div className="ros-row" style={{ gap: 8, marginTop: 10 }}>
        <Button className="ros-btn--sm" onClick={onPrint}>
          🖨 {t('checkout.print')}
        </Button>
        {/* Phase 4: server-side ESC/POS receipt job (spool or LAN printer). */}
        <Button className="ros-btn--sm" variant="primary" onClick={onPrintServer}>
          ⏚ {t('printing.printReceipt')}
        </Button>
      </div>
    </Card>
  );
}

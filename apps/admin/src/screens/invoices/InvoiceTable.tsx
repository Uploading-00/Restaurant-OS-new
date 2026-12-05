/** The invoice register: one row per document, with its cancellation action. */
import { useTranslation } from 'react-i18next';
import type { InvoiceSummary } from '@ros/types';
import { Button, Card } from '@ros/ui';
import { InvoiceStatusBadge, money } from './format';

export function InvoiceTable({
  invoices,
  canRefund,
  onOpen,
  onCancel,
}: {
  invoices: InvoiceSummary[];
  canRefund: boolean;
  onOpen: (invoice: InvoiceSummary) => void;
  onCancel: (invoice: InvoiceSummary) => void;
}) {
  const { t, i18n } = useTranslation();
  const cell = { padding: '8px 10px' };

  return (
    <Card>
      <div style={{ overflowX: 'auto' }}>
        <table className="ros-table" style={{ width: '100%', borderCollapse: 'collapse' }}>
          <thead>
            <tr>
              <th style={{ textAlign: 'start', padding: '6px 10px' }}>{t('invoices.number')}</th>
              <th style={{ textAlign: 'start', padding: '6px 10px' }}>{t('invoices.order')}</th>
              <th style={{ textAlign: 'start', padding: '6px 10px' }}>{t('invoices.issued')}</th>
              <th style={{ textAlign: 'end', padding: '6px 10px' }}>{t('invoices.total')}</th>
              <th style={{ textAlign: 'start', padding: '6px 10px' }}>{t('invoices.status')}</th>
              <th style={{ padding: '6px 10px' }} aria-label={t('app.edit')} />
            </tr>
          </thead>
          <tbody>
            {invoices.map((inv) => (
              <tr
                key={inv.id}
                style={{ borderTop: '1px solid var(--ros-border)', cursor: 'pointer' }}
                onClick={() => onOpen(inv)}
              >
                <td style={cell} className="ros-num">
                  {inv.invoice_number}
                </td>
                <td style={cell} className="ros-num">
                  {inv.order_id ? `#${inv.order_id.slice(0, 8)}` : '—'}
                </td>
                <td style={cell}>{new Date(inv.issue_date).toLocaleString(i18n.language)}</td>
                <td style={{ ...cell, textAlign: 'end' }} className="ros-num">
                  {money(inv.total, inv.currency, i18n.language)}
                </td>
                <td style={cell}>
                  <InvoiceStatusBadge status={inv.status} />
                </td>
                <td style={{ ...cell, textAlign: 'center' }}>
                  {canRefund && inv.status === 'issued' && (
                    <Button
                      size="sm"
                      variant="danger"
                      onClick={(e) => {
                        e.stopPropagation();
                        onCancel(inv);
                      }}
                    >
                      {t('invoices.cancel')}
                    </Button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </Card>
  );
}

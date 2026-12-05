/** The document detail overlay: lines, money breakdown, and its cancellation. */
import { useTranslation } from 'react-i18next';
import type { Invoice } from '@ros/types';
import { Button, Card } from '@ros/ui';
import { InvoiceStatusBadge, money } from './format';

export function InvoiceDetail({ detail, onClose }: { detail: Invoice; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const cell = { padding: '6px 8px' };
  // Every amount on this document is in its own currency.
  const fmt = (value: string) => money(value, detail.currency, i18n.language);

  return (
    <div
      className="ros-overlay"
      style={{ position: 'fixed', inset: 0, zIndex: 40 }}
      onMouseDown={(e) => e.target === e.currentTarget && onClose()}
      role="presentation"
    >
      <Card
        className="ros-card"
        title={`${t('invoices.detail')} — ${detail.invoice_number}`}
        style={{ width: 560, maxWidth: '92vw', margin: '48px auto' }}
        actions={<Button onClick={onClose}>{t('invoices.close')}</Button>}
      >
        <div className="ros-row ros-row--spread" style={{ marginBottom: 10 }}>
          <span>
            {t('invoices.issued')}: {new Date(detail.issue_date).toLocaleString(i18n.language)}
          </span>
          <InvoiceStatusBadge status={detail.status} />
        </div>
        {detail.status === 'cancelled' && (
          <p style={{ color: 'var(--ros-danger)', fontSize: 12.5 }}>
            {t('invoices.cancelledBy')}: {detail.cancelled_by ?? '—'}
            {detail.cancel_reason
              ? ` · ${t('invoices.cancelReason')}: ${detail.cancel_reason}`
              : ''}
          </p>
        )}
        <table style={{ width: '100%', borderCollapse: 'collapse', marginBottom: 12 }}>
          <thead>
            <tr>
              <th style={{ textAlign: 'start', padding: '4px 8px' }}>{t('invoices.item')}</th>
              <th style={{ textAlign: 'end', padding: '4px 8px' }}>{t('invoices.qty')}</th>
              <th style={{ textAlign: 'end', padding: '4px 8px' }}>{t('invoices.unitPrice')}</th>
              <th style={{ textAlign: 'end', padding: '4px 8px' }}>{t('invoices.lineTotal')}</th>
            </tr>
          </thead>
          <tbody>
            {detail.items.map((it, idx) => (
              <tr key={idx} style={{ borderTop: '1px solid var(--ros-border)' }}>
                <td style={cell}>{it.name}</td>
                <td style={{ ...cell, textAlign: 'end' }} className="ros-num">
                  {it.quantity}
                </td>
                <td style={{ ...cell, textAlign: 'end' }} className="ros-num">
                  {fmt(it.unit_price)}
                </td>
                <td style={{ ...cell, textAlign: 'end' }} className="ros-num">
                  {fmt(it.line_total)}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        <div className="ros-num" style={{ fontSize: 13, lineHeight: 1.9 }}>
          <div className="ros-row ros-row--spread">
            <span>{t('invoices.subtotal')}</span>
            <span>{fmt(detail.subtotal)}</span>
          </div>
          <div className="ros-row ros-row--spread">
            <span>{t('invoices.discounts')}</span>
            <span>{fmt(detail.discount_total)}</span>
          </div>
          <div className="ros-row ros-row--spread">
            <span>{t('invoices.tax')}</span>
            <span>{fmt(detail.tax_total)}</span>
          </div>
          <div className="ros-row ros-row--spread" style={{ fontWeight: 700, fontSize: 15 }}>
            <span>{t('invoices.total')}</span>
            <span>{fmt(detail.total)}</span>
          </div>
        </div>
      </Card>
    </div>
  );
}

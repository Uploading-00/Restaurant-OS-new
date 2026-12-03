/**
 * Invoice register (payments.view; cancellation gated by orders.refund).
 * The ledger and X/Z totals stay the source of truth — this screen only
 * inspects documents and runs the documented refund/cancel flow.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { Invoice, InvoiceSummary } from '@ros/types';
import { formatMoney } from '@ros/i18n';
import { Badge, Button, Card, Dialog, ErrorState, Spinner, Textarea, useToast } from '@ros/ui';

export function InvoicesScreen({ canRefund }: { canRefund: boolean }) {
  const { t, i18n } = useTranslation();
  const toast = useToast();
  const [invoices, setInvoices] = useState<InvoiceSummary[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [detail, setDetail] = useState<Invoice | null>(null);
  const [detailError, setDetailError] = useState<string | null>(null);
  const [cancelTarget, setCancelTarget] = useState<InvoiceSummary | null>(null);
  const [cancelReason, setCancelReason] = useState('');
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const data = await api.get<{ items: InvoiceSummary[] }>('/invoices?page_size=50');
      setInvoices(data.items);
      setLoadError(null);
    } catch (e) {
      setLoadError(e instanceof ApiClientError ? e.message : t('errors.network'));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [t]);

  useEffect(() => {
    void load();
  }, [load]);

  const money = (v: string, currency: string) => formatMoney(v, currency, i18n.language);

  const openDetail = async (inv: InvoiceSummary) => {
    setDetailError(null);
    try {
      setDetail(await api.get<Invoice>(`/invoices/${inv.id}`));
    } catch (e) {
      setDetailError(e instanceof ApiClientError ? e.message : t('errors.network'));
    }
  };

  const cancelInvoice = async () => {
    const target = cancelTarget;
    if (!target || !cancelReason.trim()) return;
    setBusy(true);
    try {
      await api.post(`/invoices/${target.id}/cancel`, { reason: cancelReason.trim() });
      toast(t('invoices.cancelled'), 'success');
      setCancelTarget(null);
      setCancelReason('');
      setDetail(null);
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  const statusBadge = (status: InvoiceSummary['status']) =>
    status === 'issued' ? (
      <Badge tone="success">{t('invoices.issuedStatus')}</Badge>
    ) : (
      <Badge tone="danger">{t('invoices.cancelledStatus')}</Badge>
    );

  return (
    <div>
      <h2 style={{ marginTop: 0 }}>{t('invoices.title')}</h2>

      {loadError && invoices === null ? (
        <ErrorState message={loadError} onRetry={() => void load()} retryLabel={t('app.retry')} />
      ) : invoices === null ? (
        <Spinner />
      ) : invoices.length === 0 ? (
        <Card>
          <p className="ros-muted" style={{ margin: 0 }}>{t('invoices.empty')}</p>
        </Card>
      ) : (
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
                    onClick={() => void openDetail(inv)}
                  >
                    <td style={{ padding: '8px 10px' }} className="ros-num">{inv.invoice_number}</td>
                    <td style={{ padding: '8px 10px' }} className="ros-num">
                      {inv.order_id ? `#${inv.order_id.slice(0, 8)}` : '—'}
                    </td>
                    <td style={{ padding: '8px 10px' }}>
                      {new Date(inv.issue_date).toLocaleString(i18n.language)}
                    </td>
                    <td style={{ padding: '8px 10px', textAlign: 'end' }} className="ros-num">
                      {money(inv.total, inv.currency)}
                    </td>
                    <td style={{ padding: '8px 10px' }}>{statusBadge(inv.status)}</td>
                    <td style={{ padding: '8px 10px', textAlign: 'center' }}>
                      {canRefund && inv.status === 'issued' && (
                        <Button
                          size="sm"
                          variant="danger"
                          onClick={(e) => {
                            e.stopPropagation();
                            setCancelTarget(inv);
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
      )}

      {/* Document detail */}
      {detailError && (
        <p style={{ color: 'var(--ros-danger)', fontSize: 13 }} role="alert">{detailError}</p>
      )}
      {detail && (
        <div
          className="ros-overlay"
          style={{ position: 'fixed', inset: 0, zIndex: 40 }}
          onMouseDown={(e) => e.target === e.currentTarget && setDetail(null)}
          role="presentation"
        >
          <Card
            className="ros-card"
            title={`${t('invoices.detail')} — ${detail.invoice_number}`}
            style={{ width: 560, maxWidth: '92vw', margin: '48px auto' }}
            actions={<Button onClick={() => setDetail(null)}>{t('invoices.close')}</Button>}
          >
            <div className="ros-row ros-row--spread" style={{ marginBottom: 10 }}>
              <span>{t('invoices.issued')}: {new Date(detail.issue_date).toLocaleString(i18n.language)}</span>
              {statusBadge(detail.status)}
            </div>
            {detail.status === 'cancelled' && (
              <p style={{ color: 'var(--ros-danger)', fontSize: 12.5 }}>
                {t('invoices.cancelledBy')}: {detail.cancelled_by ?? '—'}
                {detail.cancel_reason ? ` · ${t('invoices.cancelReason')}: ${detail.cancel_reason}` : ''}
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
                    <td style={{ padding: '6px 8px' }}>{it.name}</td>
                    <td style={{ padding: '6px 8px', textAlign: 'end' }} className="ros-num">{it.quantity}</td>
                    <td style={{ padding: '6px 8px', textAlign: 'end' }} className="ros-num">
                      {money(it.unit_price, detail.currency)}
                    </td>
                    <td style={{ padding: '6px 8px', textAlign: 'end' }} className="ros-num">
                      {money(it.line_total, detail.currency)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            <div className="ros-num" style={{ fontSize: 13, lineHeight: 1.9 }}>
              <div className="ros-row ros-row--spread">
                <span>{t('invoices.subtotal')}</span>
                <span>{money(detail.subtotal, detail.currency)}</span>
              </div>
              <div className="ros-row ros-row--spread">
                <span>{t('invoices.discounts')}</span>
                <span>{money(detail.discount_total, detail.currency)}</span>
              </div>
              <div className="ros-row ros-row--spread">
                <span>{t('invoices.tax')}</span>
                <span>{money(detail.tax_total, detail.currency)}</span>
              </div>
              <div className="ros-row ros-row--spread" style={{ fontWeight: 700, fontSize: 15 }}>
                <span>{t('invoices.total')}</span>
                <span>{money(detail.total, detail.currency)}</span>
              </div>
            </div>
          </Card>
        </div>
      )}

      {/* Refund/cancel flow — the written reason lives inside the dialog and
          the confirm button stays disabled until it exists. Irreversible. */}
      <Dialog
        open={cancelTarget !== null}
        onClose={() => {
          setCancelTarget(null);
          setCancelReason('');
        }}
        title={`${t('invoices.cancel')} — ${cancelTarget?.invoice_number ?? ''}`}
      >
        <p style={{ color: 'var(--ros-text-muted)' }}>{t('invoices.cancelNote')}</p>
        <Textarea
          value={cancelReason}
          onChange={(e) => setCancelReason(e.target.value)}
          placeholder={t('invoices.cancelReasonPrompt')}
          aria-label={t('invoices.cancelReasonPrompt')}
        />
        <div className="ros-row" style={{ justifyContent: 'flex-end', marginTop: 16, gap: 8 }}>
          <Button
            onClick={() => {
              setCancelTarget(null);
              setCancelReason('');
            }}
          >
            {t('app.cancel')}
          </Button>
          <Button variant="danger" disabled={busy || !cancelReason.trim()} onClick={() => void cancelInvoice()}>
            {t('invoices.cancel')}
          </Button>
        </div>
      </Dialog>
    </div>
  );
}

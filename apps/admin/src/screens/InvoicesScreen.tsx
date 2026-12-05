/**
 * Invoice register (payments.view; cancellation gated by orders.refund).
 * The ledger and X/Z totals stay the source of truth — this screen only
 * inspects documents and runs the documented refund/cancel flow.
 *
 * This screen owns the state and the writes; `invoices/` only renders.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { Invoice, InvoiceSummary } from '@ros/types';
import { Card, ErrorState, Spinner, useToast } from '@ros/ui';
import { CancelInvoiceDialog } from './invoices/CancelInvoiceDialog';
import { InvoiceDetail } from './invoices/InvoiceDetail';
import { InvoiceTable } from './invoices/InvoiceTable';

export function InvoicesScreen({ canRefund }: { canRefund: boolean }) {
  const { t } = useTranslation();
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
  }, [t]);

  useEffect(() => {
    void load();
  }, [load]);

  const openDetail = async (inv: InvoiceSummary) => {
    setDetailError(null);
    try {
      setDetail(await api.get<Invoice>(`/invoices/${inv.id}`));
    } catch (e) {
      setDetailError(e instanceof ApiClientError ? e.message : t('errors.network'));
    }
  };

  const closeCancel = () => {
    setCancelTarget(null);
    setCancelReason('');
  };

  const cancelInvoice = async () => {
    const target = cancelTarget;
    if (!target || !cancelReason.trim()) return;
    setBusy(true);
    try {
      await api.post(`/invoices/${target.id}/cancel`, { reason: cancelReason.trim() });
      toast(t('invoices.cancelled'), 'success');
      closeCancel();
      setDetail(null);
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div>
      <h2 style={{ marginTop: 0 }}>{t('invoices.title')}</h2>

      {loadError && invoices === null ? (
        <ErrorState message={loadError} onRetry={() => void load()} retryLabel={t('app.retry')} />
      ) : invoices === null ? (
        <Spinner />
      ) : invoices.length === 0 ? (
        <Card>
          <p className="ros-muted" style={{ margin: 0 }}>
            {t('invoices.empty')}
          </p>
        </Card>
      ) : (
        <InvoiceTable
          invoices={invoices}
          canRefund={canRefund}
          onOpen={(inv) => void openDetail(inv)}
          onCancel={setCancelTarget}
        />
      )}

      {detailError && (
        <p style={{ color: 'var(--ros-danger)', fontSize: 13 }} role="alert">
          {detailError}
        </p>
      )}
      {detail && <InvoiceDetail detail={detail} onClose={() => setDetail(null)} />}

      <CancelInvoiceDialog
        target={cancelTarget}
        reason={cancelReason}
        busy={busy}
        onReason={setCancelReason}
        onConfirm={() => void cancelInvoice()}
        onClose={closeCancel}
      />
    </div>
  );
}

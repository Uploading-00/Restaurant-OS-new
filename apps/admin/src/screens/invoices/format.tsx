/** Shared formatting and the status badge for the invoices screen and its parts. */
import { useTranslation } from 'react-i18next';
import { formatMoney } from '@ros/i18n';
import type { InvoiceSummary } from '@ros/types';
import { Badge } from '@ros/ui';

export const money = (value: string, currency: string, language: string) =>
  formatMoney(value, currency, language);

export function InvoiceStatusBadge({ status }: { status: InvoiceSummary['status'] }) {
  const { t } = useTranslation();

  return status === 'issued' ? (
    <Badge tone="success">{t('invoices.issuedStatus')}</Badge>
  ) : (
    <Badge tone="danger">{t('invoices.cancelledStatus')}</Badge>
  );
}

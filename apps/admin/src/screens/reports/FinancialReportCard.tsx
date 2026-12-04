/** Financial summary: the period totals plus the payment-method breakdown. */
import { useTranslation } from 'react-i18next';
import type { FinancialReport } from '@ros/types';
import { Card } from '@ros/ui';
import { METRICS_GRID, Metric, SummaryRow } from './Metric';
import type { Money } from './format';

export function FinancialReportCard({ data, money }: { data: FinancialReport; money: Money }) {
  const { t } = useTranslation();
  return (
    <Card title={t('reportsCenter.financial')}>
      <div className="ros-grid" style={METRICS_GRID}>
        <Metric label={t('reportsCenter.gross')} value={money(data.gross_sales)} />
        <Metric label={t('reportsCenter.net')} value={money(data.net_sales)} />
        <Metric label={t('reportsCenter.cashExpected')} value={money(data.cash_expected)} />
        <Metric label={t('reportsCenter.invoices')} value={String(data.invoices_count)} />
      </div>
      <table className="ros-table">
        <tbody>
          <SummaryRow label={t('reportsCenter.gross')} value={money(data.gross_sales)} />
          <SummaryRow label={t('reportsCenter.discounts')} value={money(data.discount_total)} />
          <SummaryRow label={t('reportsCenter.tax')} value={money(data.tax_total)} />
          <SummaryRow label={t('reportsCenter.net')} value={money(data.net_sales)} />
          <SummaryRow label={t('reportsCenter.refunds')} value={money(data.refunds_total)} />
          <SummaryRow label={t('reportsCenter.cashExpected')} value={money(data.cash_expected)} />
          <SummaryRow label={t('reportsCenter.orders')} value={String(data.orders_count)} />
          <SummaryRow label={t('reportsCenter.invoices')} value={String(data.invoices_count)} />
          {Object.entries(data.payments_by_method).map(([method, value]) => (
            <SummaryRow key={method} label={method} value={money(value)} />
          ))}
        </tbody>
      </table>
    </Card>
  );
}

/**
 * Renders the payload the server returned. The discriminant is the payload's
 * own `report` field, not the selected tab: what shows is what was loaded.
 */
import type { ReportPayload } from '@ros/types';
import { FinancialReportCard } from './FinancialReportCard';
import { HoursReportCard } from './HoursReportCard';
import { InventoryReportCard } from './InventoryReportCard';
import { ProductsReportCard } from './ProductsReportCard';
import { PurchasesReportCard } from './PurchasesReportCard';
import { SalesReportCard } from './SalesReportCard';
import type { Money } from './format';

export function ReportView({ data, money }: { data: ReportPayload; money: Money }) {
  switch (data.report) {
    case 'sales':
      return <SalesReportCard data={data} money={money} />;
    case 'products':
      return <ProductsReportCard data={data} money={money} />;
    case 'hours':
      return <HoursReportCard data={data} money={money} />;
    case 'inventory':
      return <InventoryReportCard data={data} money={money} />;
    case 'purchases':
      return <PurchasesReportCard data={data} money={money} />;
    case 'financial':
      return <FinancialReportCard data={data} money={money} />;
  }
}

/**
 * Shared API contract types (mirror docs/API.md and the Rust server).
 * Monetary values travel as strings to preserve NUMERIC precision.
 */

// ---------------------------------------------------------------------------
// Envelope (spec 6.3)
//
// Generated from the Rust structs that actually serialize these responses
// (`server/src/response.rs` and `server/src/error.rs`); regenerate with
// `npm run gen:types`. Do not hand-edit anything under `generated/`.
// ---------------------------------------------------------------------------

import type { ApiSuccess } from './generated/ApiSuccess';
import type { ApiFailure } from './generated/ApiFailure';
import type { SalesReport } from './generated/SalesReport';
import type { ProductsReport } from './generated/ProductsReport';
import type { HoursReport } from './generated/HoursReport';
import type { InventoryReport } from './generated/InventoryReport';
import type { PurchasesReport } from './generated/PurchasesReport';
import type { FinancialReport } from './generated/FinancialReport';

export type { ApiMeta } from './generated/ApiMeta';
export type { RoleRef } from './generated/RoleRef';
export type { User } from './generated/User';
export type { LoginResponse } from './generated/LoginResponse';
export type { SessionInfo } from './generated/SessionInfo';
export type { Category } from './generated/Category';
export type { Product } from './generated/Product';
export type { Modifier } from './generated/Modifier';
export type { ProductDetail } from './generated/ProductDetail';
export type { TableStatus } from './generated/TableStatus';
export type { TableRow } from './generated/TableRow';
export type { TableSection } from './generated/TableSection';
export type { ShiftStatus } from './generated/ShiftStatus';
export type { ShiftTotals } from './generated/ShiftTotals';
export type { Shift } from './generated/Shift';
export type { ShiftSummary } from './generated/ShiftSummary';
export type { InvoiceStatus } from './generated/InvoiceStatus';
export type { InvoiceItem } from './generated/InvoiceItem';
export type { InvoiceSummary } from './generated/InvoiceSummary';
export type { Invoice } from './generated/Invoice';
export type { InvoiceCancellation } from './generated/InvoiceCancellation';
export type { OrderStatus } from './generated/OrderStatus';
export type { OrderType } from './generated/OrderType';
export type { OrderSource } from './generated/OrderSource';
export type { OrderItemStatus } from './generated/OrderItemStatus';
export type { DiscountType } from './generated/DiscountType';
export type { OrderModifier } from './generated/OrderModifier';
export type { OrderItem } from './generated/OrderItem';
export type { OrderDiscount } from './generated/OrderDiscount';
export type { OrderPaymentRef } from './generated/OrderPaymentRef';
export type { OrderNote } from './generated/OrderNote';
export type { Order } from './generated/Order';
export type { OrderListItem } from './generated/OrderListItem';
export type { OrderHistoryEntry } from './generated/OrderHistoryEntry';
export type { OrderHistory } from './generated/OrderHistory';
export type { InventoryUnit } from './generated/InventoryUnit';
export type { MovementDirection } from './generated/MovementDirection';
export type { MovementRefType } from './generated/MovementRefType';
export type { InventoryItem } from './generated/InventoryItem';
export type { StockMovement } from './generated/StockMovement';
export type { ProductIngredient } from './generated/ProductIngredient';
export type { Warehouse } from './generated/Warehouse';
export type { WarehouseStockLevel } from './generated/WarehouseStockLevel';
export type { ItemStock } from './generated/ItemStock';
export type { PurchaseOrderStatus } from './generated/PurchaseOrderStatus';
export type { Supplier } from './generated/Supplier';
export type { PurchaseOrder } from './generated/PurchaseOrder';
export type { PurchaseOrderLine } from './generated/PurchaseOrderLine';
export type { PurchaseOrderDetail } from './generated/PurchaseOrderDetail';
export type { ReportsKpis } from './generated/ReportsKpis';
export type { ReportsMonthlyPoint } from './generated/ReportsMonthlyPoint';
export type { ReportsCompletion } from './generated/ReportsCompletion';
export type { ReportsTopItem } from './generated/ReportsTopItem';
export type { ReportsCategory } from './generated/ReportsCategory';
export type { ReportsOverview } from './generated/ReportsOverview';
export type { ReportGrouping } from './generated/ReportGrouping';
export type { ReportPeriodTotals } from './generated/ReportPeriodTotals';
export type { SalesChannelRow } from './generated/SalesChannelRow';
export type { SalesReportRow } from './generated/SalesReportRow';
export type { SalesReport } from './generated/SalesReport';
export type { ProductReportRow } from './generated/ProductReportRow';
export type { ProductsReportTotals } from './generated/ProductsReportTotals';
export type { ProductsReport } from './generated/ProductsReport';
export type { HoursReportRow } from './generated/HoursReportRow';
export type { HoursReport } from './generated/HoursReport';
export type { InventoryReportRow } from './generated/InventoryReportRow';
export type { InventoryReport } from './generated/InventoryReport';
export type { PurchaseReportRow } from './generated/PurchaseReportRow';
export type { PurchasesReportTotals } from './generated/PurchasesReportTotals';
export type { PurchasesReport } from './generated/PurchasesReport';
export type { FinancialReport } from './generated/FinancialReport';
export type { KdsTicketStatus } from './generated/KdsTicketStatus';
export type { KdsItemStatus } from './generated/KdsItemStatus';
export type { KdsStation } from './generated/KdsStation';
export type { KdsTicketItem } from './generated/KdsTicketItem';
export type { KdsTicket } from './generated/KdsTicket';
export type { PrintJobKind } from './generated/PrintJobKind';
export type { PrintJobStatus } from './generated/PrintJobStatus';
export type { PrintJob } from './generated/PrintJob';
export type { PrintJobLease } from './generated/PrintJobLease';
export type { PrintJobClaim } from './generated/PrintJobClaim';
export type { Employee } from './generated/Employee';
export type { Customer } from './generated/Customer';
export type { LedgerAccountType } from './generated/LedgerAccountType';
export type { LedgerEntrySourceType } from './generated/LedgerEntrySourceType';
export type { LedgerAccount } from './generated/LedgerAccount';
export type { JournalLine } from './generated/JournalLine';
export type { JournalEntry } from './generated/JournalEntry';
export type { TrialBalanceRow } from './generated/TrialBalanceRow';
export type { TrialBalance } from './generated/TrialBalance';
export type { LedgerPeriod } from './generated/LedgerPeriod';
export type { BackupKind } from './generated/BackupKind';
export type { BackupStatus } from './generated/BackupStatus';
export type { BackupCopyStatus } from './generated/BackupCopyStatus';
export type { RestoreDrillStatus } from './generated/RestoreDrillStatus';
export type { BackupCopy } from './generated/BackupCopy';
export type { BackupRecord } from './generated/BackupRecord';
export type { BackupCreated } from './generated/BackupCreated';
export type { BackupSchedule } from './generated/BackupSchedule';
export type { BackupDestination } from './generated/BackupDestination';
export type { RestoreDrillDetails } from './generated/RestoreDrillDetails';
export type { RestoreDrill } from './generated/RestoreDrill';
export type { RestoreDrillVerification } from './generated/RestoreDrillVerification';
export type { PitrArchiver } from './generated/PitrArchiver';
export type { PitrDrills } from './generated/PitrDrills';
export type { PitrStatus } from './generated/PitrStatus';
export type { ApiSuccess } from './generated/ApiSuccess';
export type { ApiFailure } from './generated/ApiFailure';
export type { ApiErrorBody } from './generated/ApiErrorBody';
export type { Paged } from './generated/Paged';
export type { Device } from './generated/Device';
export type { DeviceAppType } from './generated/DeviceAppType';
export type { AuditLogEntry } from './generated/AuditLogEntry';
export type { PaymentMethod } from './generated/PaymentMethod';
export type { PaymentResult } from './generated/PaymentResult';
export type { Health } from './generated/Health';
export type { RecoveryResponse } from './generated/RecoveryResponse';
export type { Settings } from './generated/Settings';
export type { Metrics } from './generated/Metrics';
export type { MetricsDevices } from './generated/MetricsDevices';
export type { MetricsBackups } from './generated/MetricsBackups';
export type { MetricsPrintJobs } from './generated/MetricsPrintJobs';
export type { MetricsLedger } from './generated/MetricsLedger';
export type { HostSnapshot } from './generated/HostSnapshot';
export type { HostLoadAverage } from './generated/HostLoadAverage';
export type { HostDisk } from './generated/HostDisk';
export type { FinWindowReport } from './generated/FinWindowReport';
export type { ZReport } from './generated/ZReport';
export type { DeviceMenuCategory } from './generated/DeviceMenuCategory';
export type { DeviceMenuItem } from './generated/DeviceMenuItem';
export type { DeviceMenuModifier } from './generated/DeviceMenuModifier';
export type { DeviceMenuLink } from './generated/DeviceMenuLink';
export type { DeviceMenu } from './generated/DeviceMenu';
export type { DeviceOrderStatus } from './generated/DeviceOrderStatus';

export type ApiEnvelope<T> = ApiSuccess<T> | ApiFailure;

// ---------------------------------------------------------------------------
// WebSocket events (spec 7.2)
// ---------------------------------------------------------------------------

export interface WsEvent<T = unknown> {
  event_id: string;
  event: string;
  version: 1;
  timestamp: string;
  request_id: string;
  data: T;
}

export type EventName =
  | 'orders.created'
  | 'orders.updated'
  | 'orders.cancelled'
  | 'orders.completed'
  | 'tables.status.changed'
  | 'payments.created'
  | 'payments.updated'
  | 'devices.connected'
  | 'devices.disconnected'
  // Phase 4 — kitchen & printing
  | 'kds.ticket.created'
  | 'kds.ticket.updated'
  | 'printing.updated'
  // Phase 5 — inventory & purchasing
  | 'inventory.updated'
  | 'inventory.low_stock'
  | 'purchasing.updated'
  // Phase 6 — financial close
  | 'reports.z_generated'
  // Phase 7 — cash drawer
  | 'shifts.opened'
  | 'shifts.closed'
  | 'subscriptions';

// ---------------------------------------------------------------------------
// Auth & users
// ---------------------------------------------------------------------------

// `Device` and `AuditLogEntry` are generated from the Rust structs that
// serialize them; see the re-exports above.

// ---------------------------------------------------------------------------
// Catalog
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Orders
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Payments & invoices
// ---------------------------------------------------------------------------

// `PaymentMethod` and `PaymentResult` are generated from the Rust structs
// that serialize them; see the re-exports above.

/** Row returned by GET /invoices (list): no items, no cancellation detail. */
// ---------------------------------------------------------------------------
// System
// ---------------------------------------------------------------------------

// `Health` is generated from the Rust struct that serializes it; see the
// re-exports above.

// ---------------------------------------------------------------------------
// Reports (analytics dashboard feed — GET /reports/overview)
// ---------------------------------------------------------------------------

// `ReportsOverview` and its nested shapes are generated; see the re-exports
// at the top of this file.

// ---------------------------------------------------------------------------
// Phase 4 — Kitchen Display System
// ---------------------------------------------------------------------------

// The kitchen board and print spool shapes are generated from the Rust
// structs that serialize them; see the re-exports above.

// ---------------------------------------------------------------------------
// Phase 5 — Inventory & purchasing
// ---------------------------------------------------------------------------

// Every inventory/purchasing shape is generated from the Rust structs that
// serialize them; see the re-exports above.

// ---------------------------------------------------------------------------
// Phase 6 — Financial close (X/Z) & backups
// ---------------------------------------------------------------------------

// `FinWindowReport` (X report and Z receipt) and `ZReport` (the close log)
// are generated from the Rust structs that serialize them; see the
// re-exports above.

// ---------------------------------------------------------------------------
// Phase 8 — Reports center & export
// ---------------------------------------------------------------------------

// Every report shape (the overview, the six period payloads, their rows and
// totals) is generated from the Rust structs that serialize them; see the
// re-exports above. Only the route union and the payload union stay manual:
// ts-rs has no union types.

export type ReportKey =
  | 'sales'
  | 'products'
  | 'hours'
  | 'inventory'
  | 'purchases'
  | 'financial';

export type ReportPayload =
  | SalesReport
  | ProductsReport
  | HoursReport
  | InventoryReport
  | PurchasesReport
  | FinancialReport;

// ---------------------------------------------------------------------------
// Phase 7 — Employees, customers & shifts
// ---------------------------------------------------------------------------

// `Employee` and `Customer` are generated from the Rust structs that
// serialize them; see the re-exports above.

// The backup archive/schedule/destination/drill/PITR shapes and the general
// ledger (accounts, journal, trial balance, locked periods) are generated from
// the Rust structs that serialize them; see the re-exports above.

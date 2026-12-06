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

export type { ApiMeta } from './generated/ApiMeta';
export type { ApiSuccess } from './generated/ApiSuccess';
export type { ApiFailure } from './generated/ApiFailure';
export type { ApiErrorBody } from './generated/ApiErrorBody';
export type { Paged } from './generated/Paged';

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

export interface RoleRef {
  id: string;
  name: string;
}

export interface User {
  id: string;
  username: string;
  full_name: string | null;
  email: string | null;
  locale: 'ar' | 'en' | 'fr';
  must_change_password: boolean;
  roles: RoleRef[];
  /** Present on users-list rows; the session profile omits it. */
  is_active?: boolean;
}

export interface LoginResponse {
  access_token: string;
  refresh_token: string;
  expires_in: number;
  session_id: string;
  user: User;
  device_id: string | null;
  device_token?: string;
  /** Kind of device the session is bound to (server-side access boundary). */
  device_app_type?: 'pos' | 'kds' | 'waiter' | 'admin' | 'reports' | 'customer_display';
}

export interface SessionInfo {
  user: User;
  permissions: string[];
  session_id: string;
}

export interface Device {
  id: string;
  name: string;
  app_type: 'pos' | 'kds' | 'waiter' | 'admin' | 'reports' | 'customer_display';
  status: 'pending' | 'authorized' | 'revoked';
  authorized_at: string | null;
  last_seen_at: string | null;
}

export interface AuditLogEntry {
  id: string;
  occurred_at: string;
  user_id: string | null;
  username: string | null;
  action: string;
  entity_type: string | null;
  entity_id: string | null;
  details: Record<string, unknown> | null;
}

// ---------------------------------------------------------------------------
// Catalog
// ---------------------------------------------------------------------------

export interface Category {
  id: string;
  name: string;
  color: string | null;
  sort_order: number;
  is_active: boolean;
}

export interface Product {
  id: string;
  category_id: string | null;
  sku: string;
  name: string;
  description: string | null;
  price: string;
  tax_rate: string | null;
  is_active: boolean;
  image_path: string | null;
  sort_order: number;
}

export interface Modifier {
  id: string;
  name: string;
  price: string;
  is_active: boolean;
}

/** GET /products/{id} → { product, modifiers }: the modifier pick list. */
export interface ProductDetail {
  product: Product;
  modifiers: Modifier[];
}

// ---------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------

export type TableStatus = 'available' | 'occupied' | 'reserved' | 'out_of_service';

export interface TableRow {
  id: string;
  section_id: string | null;
  name: string;
  seats: number;
  status: TableStatus;
  current_order_id: string | null;
}

export interface TableSection {
  id: string;
  name: string;
  sort_order: number;
  is_active: boolean;
}

// ---------------------------------------------------------------------------
// Orders
// ---------------------------------------------------------------------------

export type OrderStatus = 'draft' | 'held' | 'submitted' | 'completed' | 'cancelled';
export type OrderType = 'dine_in' | 'takeaway';

/** Sales channel (Product Scope v1.1). Derived server-side from the
 *  authenticated device identity — never trusted from client payloads. */
export type OrderSource = 'pos' | 'qr' | 'kiosk' | 'waiter' | 'delivery';

export interface OrderItem {
  id: string;
  product_id: string;
  product_name: string;
  unit_price: string;
  quantity: number;
  line_discount: string;
  line_total: string;
  notes: string | null;
  status: 'pending' | 'sent' | 'void';
  /** Chosen modifiers (name + price), included since the POS shows them in the cart. */
  modifiers?: { name: string; price: string }[];
}

export interface OrderDiscount {
  id: string;
  type: 'percentage' | 'fixed_amount';
  value: string;
  amount: string;
  name: string | null;
}

export interface OrderPaymentRef {
  id: string;
  method: string;
  amount: string;
  status: string;
}

export interface Order {
  id: string;
  order_number: number;
  order_type: OrderType;
  order_source: OrderSource;
  status: OrderStatus;
  table_id: string | null;
  guest_count: number;
  opened_by: string | null;
  subtotal: string;
  discount_total: string;
  tax_total: string;
  total: string;
  paid_total: string;
  due_total: string;
  currency: string;
  version: number;
  submitted_at: string | null;
  completed_at: string | null;
  created_at: string;
  items: OrderItem[];
  discounts: OrderDiscount[];
  payments: OrderPaymentRef[];
  notes: { note: string; created_at: string }[];
}

export interface OrderListItem {
  id: string;
  order_number: number;
  order_type: OrderType;
  order_source: OrderSource;
  status: OrderStatus;
  table_id: string | null;
  total: string;
  paid_total: string;
  due_total: string;
  /** Currency of this order (the restaurant's base currency at creation). */
  currency: string;
  created_at: string;
}

// ---------------------------------------------------------------------------
// Payments & invoices
// ---------------------------------------------------------------------------

export interface PaymentMethod {
  id: string;
  code: string;
  name: string;
  is_active: boolean;
}

export interface PaymentResult {
  payment_id: string;
  amount: string;
  paid_total: string;
  due_total: string;
  order_status: OrderStatus;
  invoice_id: string | null;
  invoice_number: string | null;
  replayed: boolean;
}

/** Row returned by GET /invoices (list): no items, no cancellation detail. */
export interface InvoiceSummary {
  id: string;
  invoice_number: string;
  order_id: string;
  issue_date: string;
  subtotal: string;
  discount_total: string;
  tax_total: string;
  total: string;
  currency: string;
  status: 'issued' | 'cancelled';
}

/** Full document returned by GET /invoices/{id}. */
export interface Invoice extends InvoiceSummary {
  cancelled_by: string | null;
  cancel_reason: string | null;
  items: { name: string; unit_price: string; quantity: number; line_total: string }[];
}

// ---------------------------------------------------------------------------
// System
// ---------------------------------------------------------------------------

export interface Health {
  status: 'ok' | 'degraded';
  database: boolean;
  uptime_secs: number;
  version: string;
  public_url: string;
}

// ---------------------------------------------------------------------------
// Reports (analytics dashboard feed — GET /reports/overview)
// ---------------------------------------------------------------------------

export interface ReportsOverview {
  currency: string;
  kpis: {
    revenue_month: string;
    revenue_prev_month: string;
    revenue_trend_pct: number | null;
    orders_month: number;
    orders_prev_month: number;
    orders_trend_pct: number | null;
    products: number;
    team: number;
  };
  monthly: { month: string; revenue: string; orders: number }[];
  completion: { completed: number; total: number; percent: number | null };
  top_items: { name: string; quantity: number; revenue: string }[];
  by_category: { name: string; revenue: string }[];
}

// ---------------------------------------------------------------------------
// Phase 4 — Kitchen Display System
// ---------------------------------------------------------------------------

export interface KdsStation {
  id: string;
  name: string;
  display_order: number;
  is_active: boolean;
}

export interface KdsTicketItem {
  id: string;
  ticket_id: string;
  product_name: string;
  quantity: number;
  notes: string | null;
  status: 'pending' | 'cooking' | 'done' | 'void';
}

export interface KdsTicket {
  id: string;
  ticket_number: number;
  order_id: string;
  order_number: number;
  order_type: 'dine_in' | 'takeaway';
  table_name: string | null;
  station_id: string;
  station_name: string;
  status: 'pending' | 'cooking' | 'ready' | 'void';
  sent_at: string;
  ready_at: string | null;
  items: KdsTicketItem[];
}

export interface PrintJob {
  id: string;
  // The server rejects anything else (printing/mod.rs); keep the union honest.
  kind: 'receipt' | 'kitchen_ticket' | 'z_report';
  order_id: string | null;
  invoice_id: string | null;
  // Matches migration 0014's print_jobs_status_check exactly: claim/send are
  // transient lease states a spool row can legitimately carry.
  status:
    | 'pending'
    | 'retrying'
    | 'claimed'
    | 'sending'
    | 'sent'
    | 'printed'
    | 'failed'
    | 'cancelled';
  attempts: number;
  error: string | null;
  printer: string | null;
  created_at: string;
  sent_at: string | null;
}

// ---------------------------------------------------------------------------
// Phase 5 — Inventory & purchasing
// ---------------------------------------------------------------------------

export interface InventoryItem {
  id: string;
  sku: string;
  name: string;
  unit: 'g' | 'kg' | 'ml' | 'l' | 'pcs';
  current_qty: string;
  reorder_level: string;
  cost_per_unit: string;
  is_active: boolean;
  updated_at: string;
}

export interface StockMovement {
  id: string;
  warehouse_id: string;
  inventory_item_id: string;
  direction: 'in' | 'out' | 'adjust';
  quantity: string;
  unit_cost: string | null;
  ref_type: 'purchase' | 'order' | 'manual' | 'waste' | 'recount' | 'transfer';
  ref_id: string | null;
  note: string | null;
  created_at: string;
}

export interface ProductIngredient {
  inventory_item_id: string;
  item_name: string;
  unit: string;
  quantity: string;
}

export interface Supplier {
  id: string;
  name: string;
  phone: string | null;
  email: string | null;
  notes: string | null;
  is_active: boolean;
}

export interface PurchaseOrder {
  id: string;
  po_number: number;
  supplier_id: string;
  supplier_name: string;
  status: 'draft' | 'sent' | 'received' | 'cancelled';
  expected_at: string | null;
  received_at: string | null;
  total: string;
  notes: string | null;
  created_at: string;
}

export interface PurchaseOrderLine {
  id: string;
  inventory_item_id: string;
  item_name: string;
  unit: string;
  quantity: string;
  unit_cost: string;
  received_quantity: string;
}

// ---------------------------------------------------------------------------
// Phase 6 — Financial close (X/Z) & backups
// ---------------------------------------------------------------------------

export interface FinWindowReport {
  z_number: number | null;
  currency: string;
  window_started_at: string;
  gross_sales: string;
  discount_total: string;
  tax_total: string;
  net_sales: string;
  refunds_total: string;
  cash_expected: string;
  orders_count: number;
  invoices_count: number;
  invoice_from: number | null;
  invoice_to: number | null;
  payments_by_method: Record<string, string>;
}

export interface ZReport extends FinWindowReport {
  id: string;
  business_date: string;
  window_closed_at: string;
  generated_by_name: string;
}

// ---------------------------------------------------------------------------
// Phase 8 — Reports center & export
// ---------------------------------------------------------------------------

export type ReportKey =
  | 'sales'
  | 'products'
  | 'hours'
  | 'inventory'
  | 'purchases'
  | 'financial';

export interface PeriodReportTotals {
  gross_sales: string;
  discount_total: string;
  tax_total: string;
  net_sales: string;
  refunds_total: string;
  cash_expected: string;
  orders_count: number;
  invoices_count: number;
  payments_by_method: Record<string, string>;
}

export interface SalesReport {
  report: 'sales';
  currency: string;
  from: string;
  to: string;
  group_by: 'day' | 'month';
  totals: PeriodReportTotals;
  rows: {
    period: string;
    gross_sales: string;
    discount_total: string;
    tax_total: string;
    net_sales: string;
    orders_count: number;
  }[];
}

export interface ProductsReport {
  report: 'products';
  currency: string;
  from: string;
  to: string;
  totals: { products: number; quantity: number; revenue: string };
  rows: { name: string; quantity: number; revenue: string; orders_count: number }[];
}

export interface HoursReport {
  report: 'hours';
  currency: string;
  from: string;
  to: string;
  rows: { hour: number; label: string; gross_sales: string; orders_count: number }[];
}

export interface InventoryReport {
  report: 'inventory';
  currency: string;
  items_count: number;
  low_count: number;
  stock_value: string;
  rows: {
    sku: string;
    name: string;
    unit: string;
    current_qty: string;
    reorder_level: string;
    cost_per_unit: string;
    stock_value: string;
    low: boolean;
  }[];
}

export interface PurchasesReport {
  report: 'purchases';
  currency: string;
  from: string;
  to: string;
  totals: { suppliers: number; orders_count: number; total: string };
  rows: { supplier: string; orders_count: number; total: string }[];
}

export interface FinancialReport extends PeriodReportTotals {
  report: 'financial';
  currency: string;
  from: string;
  to: string;
}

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

export interface Employee {
  id: string;
  employee_number: number;
  full_name: string;
  phone: string | null;
  email: string | null;
  position: string | null;
  hire_date: string | null;
  user_id: string | null;
  username: string | null;
  notes: string | null;
  is_active: boolean;
  created_at: string;
}

export interface Customer {
  id: string;
  full_name: string;
  phone: string | null;
  email: string | null;
  notes: string | null;
  is_active: boolean;
  created_at: string;
  updated_at: string;
}

export interface ShiftTotals {
  gross_sales: string;
  discount_total: string;
  tax_total: string;
  net_sales: string;
  refunds_total: string;
  cash_expected: string;
  orders_count: number;
  invoices_count: number;
  payments_by_method: Record<string, string>;
}

export interface Shift {
  id: string;
  shift_number: number;
  status: 'open' | 'closed';
  opened_by?: string;
  opened_by_name: string;
  closed_by?: string | null;
  closed_by_name: string | null;
  opened_at: string;
  closed_at: string | null;
  opening_float: string;
  expected_cash: string | null;
  counted_cash: string | null;
  variance: string | null;
  notes: string | null;
  closing_notes: string | null;
  /** Present on current/detail payloads — live server-computed totals. */
  totals?: ShiftTotals | null;
  /** Present on history rows — completed payments collected under the shift. */
  collected_total?: string;
}

export interface BackupCopy {
  destination_id: string;
  label: string;
  status: 'copied' | 'failed';
  error: string | null;
}

export interface BackupRecord {
  id: string;
  filename: string;
  size_bytes: number;
  sha256: string;
  kind: 'manual' | 'scheduled';
  status: 'completed' | 'failed';
  error: string | null;
  duration_ms: number;
  created_by_name: string | null;
  created_at: string;
  copies?: BackupCopy[] | null;
}

/** Phase 9 — schedule, retention and extra destinations. */
export interface BackupSchedule {
  schedule_enabled: boolean;
  interval_hours: number;
  retention_count: number;
  retention_days: number;
  last_run_at: string | null;
  last_run_status: 'completed' | 'failed' | null;
  next_run_at: string | null;
}

export interface BackupDestination {
  id: string;
  label: string;
  path: string;
  enabled: boolean;
  last_copy_at: string | null;
  last_error: string | null;
}

export interface RestoreDrill {
  id: string;
  backup_id: string | null;
  status: 'passed' | 'failed';
  target_database: string;
  schema_version: number | null;
  tables_checked: number;
  rows_checked: number;
  duration_ms: number;
  details: { problems?: string[] };
  error: string | null;
  notes: string | null;
  performed_by_name: string | null;
  created_at: string;
}

/// A physical stock location (migration 0012). Exactly one is `is_default`.
export interface Warehouse {
  id: string;
  code: string;
  name: string;
  is_default: boolean;
  is_active: boolean;
  item_count: number;
}

/// One item's balance in one warehouse; `ItemStock.total` is the global sum.
export interface WarehouseStockLevel {
  warehouse_id: string;
  code: string;
  name: string;
  is_default: boolean;
  quantity: string;
}

export interface ItemStock {
  total: string;
  warehouses: WarehouseStockLevel[];
}

export interface PitrStatus {
  pitr_ready: boolean;
  wal_archiving: boolean;
  archive_mode: string;
  wal_level: string;
  restore_drills: { passed: number; total: number; last_passed_at: string | null };
  note: string;
}

// ---------------------------------------------------------------------------
// Phase 9 — General ledger (double-entry journal)
// ---------------------------------------------------------------------------

export type LedgerAccountType = 'asset' | 'liability' | 'equity' | 'revenue' | 'expense';

export interface LedgerAccount {
  id: string;
  code: string;
  name_ar: string;
  name_en: string;
  type: LedgerAccountType;
  is_system: boolean;
  is_active: boolean;
  total_debit: string;
  total_credit: string;
  balance: string;
}

export interface TrialBalanceRow {
  code: string;
  name_ar: string;
  name_en: string;
  type: LedgerAccountType;
  debit: string;
  credit: string;
  balance: string;
}

export interface TrialBalance {
  from: string;
  to: string;
  currency: string;
  items: TrialBalanceRow[];
  debit_total: string;
  credit_total: string;
  balanced: boolean;
}

export interface JournalLine {
  account_code: string;
  account_name: string;
  debit: string;
  credit: string;
}

export interface JournalEntry {
  id: string;
  entry_number: number;
  entry_date: string;
  memo: string;
  source_type: 'payment' | 'invoice' | 'purchase_receipt' | 'manual' | 'reversal';
  source_id: string | null;
  posted_by: string | null;
  posted_by_name: string | null;
  lines: JournalLine[];
}

export interface LedgerPeriod {
  period: string;
  locked_at: string;
  locked_by_name: string | null;
  notes: string | null;
}

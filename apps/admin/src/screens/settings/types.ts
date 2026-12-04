/** Shared shapes for the settings screen and its cards. */

export interface Settings {
  restaurant_name: string;
  base_currency_code: string;
  timezone: string;
  tax_rate: string;
  tax_inclusive: boolean;
  locale: string;
}

/** Live server numbers from /system/metrics (display only, never computed). */
export interface Metrics {
  database_size_bytes?: number;
  database_connections?: number;
  active_sessions?: number;
  ws_connections?: number;
  uptime_secs?: number;
  database_latency_ms?: number;
  version?: string;
  users?: number;
  open_orders?: number;
  schema_version?: number;
  host?: {
    cpu_cores: number | null;
    cpu_percent: number | null;
    load_average: { one: number; five: number; fifteen: number } | null;
    memory_total_bytes: number | null;
    memory_available_bytes: number | null;
    memory_used_percent: number | null;
    disk: { mount: string; total_bytes: number; free_bytes: number; used_percent: number } | null;
    platform?: string;
  };
  devices?: { authorized: number; pending: number; stale: number };
  print_jobs?: { pending: number; failed: number };
  ledger?: { entries: number; locked_periods: number };
  backups?: {
    completed: number;
    last_at: string | null;
    total_bytes: number;
    schedule_enabled: boolean;
    interval_hours: number;
    next_run_at: string | null;
  };
}

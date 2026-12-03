/**
 * Shared UI component library — "Showake" identity, Apple-HIG infused.
 * One set of components for every application: light/dark themes,
 * RTL-aware (logical properties only), fluid spring micro-interactions.
 *
 * Legacy component APIs (Button, Card, Dialog, DataTable, ...) are
 * unchanged so all screens keep compiling; the dashboard layer
 * (DashboardShell, KpiCard, BarChart, GaugeArc, ThemeToggle) is additive.
 */
import React, { forwardRef, useEffect, useId, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { AnimatePresence, motion } from 'framer-motion';
import './styles.css';


// ---------------------------------------------------------------------------
// Button
// ---------------------------------------------------------------------------

export interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: 'default' | 'primary' | 'danger' | 'success' | 'ghost';
  size?: 'sm' | 'md' | 'lg';
}

export function Button({ variant = 'default', size = 'md', className = '', ...rest }: ButtonProps) {
  const cls = ['ros-btn', variant !== 'default' && `ros-btn--${variant}`, size !== 'md' && `ros-btn--${size}`, className]
    .filter(Boolean)
    .join(' ');
  // Default to a non-submit button: a cancel/icon button inside a form must
  // never submit it. An explicit `type` in `rest` still overrides this.
  return <button type="button" className={cls} {...rest} />;
}

// ---------------------------------------------------------------------------
// Inputs
// ---------------------------------------------------------------------------

export function Field({ label, children }: { label: string; children: React.ReactNode }) {
  const generatedId = useId();
  // Bind the label to the first form control so clicking it focuses the input
  // (and screen readers announce the label). A caller-supplied id wins.
  const child = React.isValidElement(children)
    ? React.cloneElement(children as React.ReactElement<{ id?: string }>, {
        id: (children.props as { id?: string }).id ?? generatedId,
      })
    : children;
  return (
    <div className="ros-field">
      <label className="ros-label" htmlFor={generatedId}>
        {label}
      </label>
      {child}
    </div>
  );
}

export type InputProps = React.InputHTMLAttributes<HTMLInputElement>;

export const Input = forwardRef<HTMLInputElement, InputProps>(({ className = '', ...rest }, ref) => (
  <input ref={ref} className={`ros-input ${className}`} {...rest} />
));
Input.displayName = 'Input';

export const Select = forwardRef<HTMLSelectElement, React.SelectHTMLAttributes<HTMLSelectElement>>(
  ({ className = '', children, ...rest }, ref) => (
    <select ref={ref} className={`ros-select ${className}`} {...rest}>
      {children}
    </select>
  ),
);
Select.displayName = 'Select';

export const Textarea = forwardRef<HTMLTextAreaElement, React.TextareaHTMLAttributes<HTMLTextAreaElement>>(
  ({ className = '', ...rest }, ref) => (
    <textarea ref={ref} className={`ros-textarea ${className}`} rows={3} {...rest} />
  ),
);
Textarea.displayName = 'Textarea';

// ---------------------------------------------------------------------------
// Card
// ---------------------------------------------------------------------------

export function Card({ title, actions, children, className = '', style, ...rest }: {
  title?: string;
  actions?: React.ReactNode;
  children: React.ReactNode;
  className?: string;
  style?: React.CSSProperties;
} & Omit<React.HTMLAttributes<HTMLElement>, 'title' | 'children'>) {
  return (
    <section className={`ros-card ${className}`} style={style} {...rest}>
      {(title || actions) && (
        <div className="ros-row ros-row--spread" style={{ marginBottom: 12 }}>
          {title && <h3 className="ros-panel-title" style={{ margin: 0 }}>{title}</h3>}
          {actions}
        </div>
      )}
      {children}
    </section>
  );
}

// ---------------------------------------------------------------------------
// Badge
// ---------------------------------------------------------------------------

export type BadgeTone = 'default' | 'success' | 'warning' | 'danger' | 'primary';

export function Badge({ tone = 'default', children }: { tone?: BadgeTone; children: React.ReactNode }) {
  return <span className={`ros-badge ${tone !== 'default' ? `ros-badge--${tone}` : ''}`}>{children}</span>;
}

// ---------------------------------------------------------------------------
// Spinner / empty / error states (spec 15.3)
// ---------------------------------------------------------------------------

export function Spinner() {
  return <div className="ros-spinner" role="status" aria-label="loading" />;
}

export function EmptyState({ message }: { message: string }) {
  return <div className="ros-empty">{message}</div>;
}

export function ErrorState({ message, onRetry, retryLabel = 'Retry' }: { message: string; onRetry?: () => void; retryLabel?: string }) {
  return (
    <div className="ros-error-state" role="alert">
      <div>{message}</div>
      {onRetry && (
        <Button onClick={onRetry} aria-label={retryLabel}>
          ↺ {retryLabel}
        </Button>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Dialog (spec: dialogs & drawers)
// ---------------------------------------------------------------------------

export function Dialog({ open, onClose, title, children, wide }: {
  open: boolean;
  onClose: () => void;
  title?: string;
  children: React.ReactNode;
  wide?: boolean;
}) {
  const dialogRef = useRef<HTMLDivElement>(null);
  const titleId = useId();
  // Screens pass inline lambdas for onClose; keeping it in a ref lets the
  // effect depend on `open` alone. Re-running on every render (identity
  // changes each time) would refocus the first control after every keystroke
  // and reset the scroll lock.
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    if (!open) return;
    const previouslyFocused = document.activeElement as HTMLElement | null;
    const root = dialogRef.current;
    const focusables = () =>
      root
        ? Array.from(
            root.querySelectorAll<HTMLElement>(
              'a[href], button:not([disabled]), textarea, input, select, [tabindex]:not([tabindex="-1"])',
            ),
          ).filter((el) => el.offsetParent !== null)
        : [];
    (focusables()[0] ?? root)?.focus();

    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = 'hidden';

    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        onCloseRef.current();
        return;
      }
      if (e.key !== 'Tab') return;
      const items = focusables();
      if (items.length === 0) return;
      const first = items[0];
      const last = items[items.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('keydown', onKey);
      document.body.style.overflow = previousOverflow;
      previouslyFocused?.focus?.();
    };
  }, [open]);

  // Rendered in a portal: a transformed/animated ancestor (e.g. .ros-anim-in)
  // becomes the containing block for position:fixed, which clipped dialogs.
  return createPortal(
    <AnimatePresence>
      {open && (
        <motion.div
          className="ros-overlay"
          onMouseDown={(e) => e.target === e.currentTarget && onClose()}
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.18 }}
        >
          <motion.div
            ref={dialogRef}
            tabIndex={-1}
            className={`ros-dialog ${wide ? 'ros-dialog--wide' : ''}`}
            role="dialog"
            aria-modal="true"
            aria-labelledby={title ? titleId : undefined}
            initial={{ opacity: 0, scale: 0.94, y: 14 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.96, y: 8 }}
            transition={{ type: 'spring', stiffness: 380, damping: 30 }}
          >
            {title && (
              <h3 id={titleId} className="ros-panel-title" style={{ marginBottom: 14 }}>
                {title}
              </h3>
            )}
            {children}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>,
    document.body,
  );
}

// ---------------------------------------------------------------------------
// Confirm dialog
// ---------------------------------------------------------------------------

export function ConfirmDialog({ open, title, message, confirmLabel, cancelLabel = 'Cancel', danger, onConfirm, onCancel }: {
  open: boolean;
  title: string;
  message?: string;
  confirmLabel: string;
  cancelLabel?: string;
  danger?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  return (
    <Dialog open={open} onClose={onCancel} title={title}>
      {message && <p style={{ color: 'var(--ros-text-muted)' }}>{message}</p>}
      <div className="ros-row" style={{ justifyContent: 'flex-end', marginTop: 16 }}>
        <Button onClick={onCancel}>{cancelLabel}</Button>
        <Button variant={danger ? 'danger' : 'primary'} onClick={onConfirm}>
          {confirmLabel}
        </Button>
      </div>
    </Dialog>
  );
}

// ---------------------------------------------------------------------------
// Forced password change (must_change_password)
// ---------------------------------------------------------------------------

export function ForcedPasswordChange({ labels, onSubmit, busy, error, title }: {
  title: string;
  labels: {
    note: string;
    current: string;
    next: string;
    confirm: string;
    mismatch: string;
    submit: string;
  };
  onSubmit: (currentPassword: string, newPassword: string) => void;
  busy?: boolean;
  error?: string | null;
}) {
  const [current, setCurrent] = useState('');
  const [next, setNext] = useState('');
  const [confirmPw, setConfirmPw] = useState('');
  const [localError, setLocalError] = useState<string | null>(null);

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    if (next !== confirmPw) {
      setLocalError(labels.mismatch);
      return;
    }
    setLocalError(null);
    onSubmit(current, next);
  };

  return (
    <div style={{ height: '100%', display: 'grid', placeItems: 'center', padding: 16 }}>
      <form
        className="ros-card"
        style={{ width: 400 }}
        onSubmit={submit}
        aria-live="polite"
      >
        <h2 style={{ marginTop: 0 }}>{title}</h2>
        <p style={{ color: 'var(--ros-text-muted)', fontSize: 13 }}>{labels.note}</p>
        <div className="ros-field">
          <label className="ros-label" htmlFor="fpc-current">{labels.current}</label>
          <input
            id="fpc-current"
            className="ros-input"
            type="password"
            autoComplete="current-password"
            value={current}
            onChange={(e) => setCurrent(e.target.value)}
            required
          />
        </div>
        <div className="ros-field">
          <label className="ros-label" htmlFor="fpc-next">{labels.next}</label>
          <input
            id="fpc-next"
            className="ros-input"
            type="password"
            autoComplete="new-password"
            value={next}
            onChange={(e) => setNext(e.target.value)}
            required
          />
        </div>
        <div className="ros-field">
          <label className="ros-label" htmlFor="fpc-confirm">{labels.confirm}</label>
          <input
            id="fpc-confirm"
            className="ros-input"
            type="password"
            autoComplete="new-password"
            value={confirmPw}
            onChange={(e) => setConfirmPw(e.target.value)}
            required
          />
        </div>
        {(localError || error) && (
          <div style={{ color: 'var(--ros-danger)', fontSize: 13, marginBottom: 10 }} role="alert">
            {localError ?? error}
          </div>
        )}
        <button
          type="submit"
          className="ros-btn ros-btn--primary"
          style={{ width: '100%' }}
          disabled={busy || !current || !next}
        >
          {busy ? '…' : labels.submit}
        </button>
      </form>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Data table
// ---------------------------------------------------------------------------

export function DataTable<T>({ columns, rows, rowKey, emptyMessage = '—', caption }: {
  columns: { key: string; header: React.ReactNode; render: (row: T) => React.ReactNode }[];
  rows: T[];
  rowKey: (row: T) => string;
  emptyMessage?: string;
  caption?: string;
}) {
  if (rows.length === 0) return <EmptyState message={emptyMessage} />;
  return (
    <table className="ros-table">
      {caption && <caption className="ros-sr-only">{caption}</caption>}
      <thead>
        <tr>
          {columns.map((c) => (
            <th key={c.key} scope="col">
              {c.header}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {rows.map((row) => (
          <tr key={rowKey(row)}>
            {columns.map((c) => (
              <td key={c.key}>{c.render(row)}</td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  );
}




// ---------------------------------------------------------------------------
// Legacy app shell (kept for compatibility; POS uses its own floating nav)
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Connection banner (ws status + REST reload on reconnect)
// ---------------------------------------------------------------------------

export function ConnectionBanner({ connected, label }: { connected: boolean; label: string }) {
  if (connected) return null;
  return <div className="ros-conn-banner">{label}</div>;
}

export * from './theme';
export * from './toast';
export * from './shell';
export * from './charts';

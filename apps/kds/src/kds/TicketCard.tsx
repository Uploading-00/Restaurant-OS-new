/**
 * One kitchen ticket: header (number, table, station, elapsed), the items as
 * large tap targets, and the actions its status allows. Presentational — the
 * app owns every write.
 */
import { useTranslation } from 'react-i18next';
import { AlarmClock, RotateCcw } from 'lucide-react';
import type { KdsTicket } from '@ros/types';
import { clockTime, elapsedMinutes, LATE_AFTER_MINUTES } from './format';

export function TicketCard({
  ticket,
  now,
  onBump,
  onRecall,
  onBumpItem,
  onVoid,
}: {
  ticket: KdsTicket;
  now: number;
  onBump: (status: 'cooking' | 'ready') => void;
  onRecall: () => void;
  onBumpItem: (itemId: string, status: 'cooking' | 'done') => void;
  onVoid: () => void;
}) {
  const { t } = useTranslation();
  const items = ticket.items.filter((i) => i.status !== 'void');
  const doneCount = items.filter((i) => i.status === 'done').length;
  const mins = elapsedMinutes(ticket.sent_at, now);
  const late = mins >= LATE_AFTER_MINUTES && ticket.status !== 'ready';
  const ready = ticket.status === 'ready';

  return (
    <div
      className="ros-card"
      style={{
        padding: 16,
        borderRadius: 'var(--ros-radius-lg)',
        borderColor: ready
          ? 'var(--ros-success)'
          : late
            ? 'var(--ros-danger)'
            : 'var(--ros-border)',
        boxShadow: ready
          ? '0 0 0 2px var(--ros-success-soft), var(--ros-shadow-card)'
          : late
            ? '0 0 0 2px var(--ros-danger-soft), var(--ros-shadow-card)'
            : undefined,
      }}
    >
      {/* Ticket header */}
      <div className="ros-row ros-row--spread" style={{ marginBottom: 10 }}>
        <div className="ros-row" style={{ gap: 10 }}>
          <strong className="ros-num" style={{ fontSize: 20 }}>
            #{ticket.ticket_number}
          </strong>
          <span className="ros-badge ros-badge--muted">
            {ticket.order_type === 'takeaway'
              ? t('kds.takeaway')
              : `${t('kds.table')}: ${ticket.table_name ?? '—'}`}
          </span>
          <span className="ros-badge ros-badge--muted">{ticket.station_name}</span>
        </div>
        <span
          className="ros-num ros-row"
          style={{
            gap: 4,
            color: late ? 'var(--ros-danger)' : 'var(--ros-text-muted)',
            fontWeight: late ? 700 : 400,
          }}
        >
          <AlarmClock size={15} />
          {mins}′
        </span>
      </div>

      <div className="ros-muted ros-num" style={{ fontSize: 12, marginBottom: 8 }}>
        {t('kds.order')} #{ticket.order_number} · {t('kds.sentAt')}{' '}
        {clockTime(new Date(ticket.sent_at))}
      </div>

      {/* Items */}
      <div style={{ display: 'flex', flexDirection: 'column', gap: 6, marginBottom: 12 }}>
        {items.map((item) => (
          <button
            key={item.id}
            className="ros-card"
            onClick={() => onBumpItem(item.id, item.status === 'pending' ? 'cooking' : 'done')}
            style={{
              cursor: 'pointer',
              textAlign: 'start',
              padding: '10px 12px',
              borderRadius: 12,
              borderColor:
                item.status === 'done'
                  ? 'var(--ros-success)'
                  : item.status === 'cooking'
                    ? 'var(--ros-primary)'
                    : 'var(--ros-border)',
              background:
                item.status === 'done'
                  ? 'var(--ros-success-soft)'
                  : item.status === 'cooking'
                    ? 'var(--ros-accent-soft)'
                    : undefined,
              textDecoration: item.status === 'done' ? 'line-through' : undefined,
              opacity: item.status === 'done' ? 0.75 : 1,
            }}
          >
            <div className="ros-row ros-row--spread">
              <span style={{ fontWeight: 600 }}>
                <span className="ros-num" style={{ marginInlineEnd: 8 }}>
                  {item.quantity}×
                </span>
                {item.product_name}
              </span>
              <span className="ros-kpi__label">
                {item.status === 'pending'
                  ? t('kds.pending')
                  : item.status === 'cooking'
                    ? t('kds.cooking')
                    : t('kds.done')}
              </span>
            </div>
            {item.notes && (
              <div className="ros-muted" style={{ fontSize: 12.5, marginTop: 4 }}>
                ✎ {item.notes}
              </div>
            )}
          </button>
        ))}
      </div>

      {/* Ticket actions */}
      <div className="ros-row" style={{ gap: 8, flexWrap: 'wrap' }}>
        {ticket.status === 'pending' && (
          <button
            className="ros-btn ros-btn--primary"
            style={{ flex: 1 }}
            onClick={() => onBump('cooking')}
          >
            {t('kds.start')}
          </button>
        )}
        {ticket.status === 'cooking' && (
          <button
            className="ros-btn ros-btn--success"
            style={{ flex: 1 }}
            onClick={() => onBump('ready')}
          >
            {t('kds.readyAction')}
          </button>
        )}
        {ready && (
          <>
            <span
              className="ros-num"
              style={{ flex: 1, color: 'var(--ros-success)', fontWeight: 700, fontSize: 16 }}
            >
              ✓ {t('kds.ready')}
            </span>
            <button className="ros-btn" onClick={onRecall}>
              <RotateCcw size={14} style={{ marginInlineEnd: 6 }} />
              {t('kds.recall')}
            </button>
          </>
        )}
        <button className="ros-btn ros-btn--danger ros-btn--sm" onClick={onVoid}>
          {t('kds.voidTicket')}
        </button>
      </div>

      {doneCount > 0 && (
        <div className="ros-muted ros-num" style={{ fontSize: 12, marginTop: 8 }}>
          {doneCount}/{items.length} {t('kds.done')}
        </div>
      )}
    </div>
  );
}

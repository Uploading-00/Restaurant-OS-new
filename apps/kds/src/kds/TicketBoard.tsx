/**
 * The board: voided tickets hidden, station filter applied, then ordered by
 * status (pending → cooking → ready) and oldest first inside each status.
 */
import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { UtensilsCrossed } from 'lucide-react';
import type { KdsTicket } from '@ros/types';
import { TicketCard } from './TicketCard';

const TICKET_STATUS_ORDER: KdsTicket['status'][] = ['pending', 'cooking', 'ready'];

export function TicketBoard({
  tickets,
  stationFilter,
  now,
  hideEmpty,
  onBump,
  onRecall,
  onBumpItem,
  onVoid,
}: {
  tickets: KdsTicket[];
  stationFilter: string | null;
  now: number;
  /** An empty board next to a load error already has its own message. */
  hideEmpty: boolean;
  onBump: (ticket: KdsTicket, status: 'cooking' | 'ready') => void;
  onRecall: (ticket: KdsTicket) => void;
  onBumpItem: (ticket: KdsTicket, itemId: string, status: 'cooking' | 'done') => void;
  onVoid: (ticket: KdsTicket) => void;
}) {
  const { t } = useTranslation();

  const visible = useMemo(
    () =>
      tickets
        .filter((tk) => tk.status !== 'void')
        .filter((tk) => !stationFilter || tk.station_id === stationFilter)
        .sort(
          (a, b) =>
            TICKET_STATUS_ORDER.indexOf(a.status) - TICKET_STATUS_ORDER.indexOf(b.status) ||
            new Date(a.sent_at).getTime() - new Date(b.sent_at).getTime(),
        ),
    [tickets, stationFilter],
  );

  if (visible.length === 0 && !hideEmpty) {
    return (
      <div
        className="ros-card"
        style={{ padding: 48, textAlign: 'center', color: 'var(--ros-text-muted)' }}
      >
        <UtensilsCrossed size={32} style={{ marginInlineEnd: 8, verticalAlign: 'middle' }} />
        {t('kds.empty')}
      </div>
    );
  }

  /* Ticket columns: oldest + least-progressed first, large touch targets */
  return (
    <div
      style={{
        display: 'grid',
        gridTemplateColumns: 'repeat(auto-fill, minmax(340px, 1fr))',
        gap: 14,
      }}
    >
      {visible.map((tk) => (
        <TicketCard
          key={tk.id}
          ticket={tk}
          now={now}
          onBump={(status) => onBump(tk, status)}
          onRecall={() => onRecall(tk)}
          onBumpItem={(itemId, status) => onBumpItem(tk, itemId, status)}
          onVoid={() => onVoid(tk)}
        />
      ))}
    </div>
  );
}

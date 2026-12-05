/**
 * The three cards of the shifts screen: the open shift with its live totals,
 * the inline open form shown when nothing is open, and the variance history.
 */
import { useTranslation } from 'react-i18next';
import { Clock, UnlockKeyhole } from 'lucide-react';
import type { Shift } from '@ros/types';
import { Badge, Button, Card, DataTable, EmptyState, Field, Input } from '@ros/ui';
import { amount } from './format';

function Row({ label, value, strong }: { label: string; value: string; strong?: boolean }) {
  return (
    <div className="ros-row ros-row--spread" style={{ padding: '9px 0' }}>
      <span style={{ color: 'var(--ros-text-muted)' }}>{label}</span>
      <span
        className="ros-num"
        style={{ fontWeight: strong ? 800 : 600, fontSize: strong ? 18 : 14.5 }}
      >
        {value}
      </span>
    </div>
  );
}

/** The open shift: who opened it, its float and the server's live totals. */
export function CurrentShiftCard({ shift }: { shift: Shift }) {
  const { t } = useTranslation();

  return (
    <Card
      title={t('shifts.current')}
      actions={
        <Badge tone="success">
          {t('shifts.number')}
          {shift.shift_number}
        </Badge>
      }
    >
      <Row label={t('shifts.openedAt')} value={new Date(shift.opened_at).toLocaleString()} />
      <Row label={t('shifts.openedBy')} value={shift.opened_by_name} />
      <Row label={t('shifts.openingFloat')} value={amount(shift.opening_float)} />
      {shift.totals && (
        <>
          <div className="ros-kpi__label" style={{ marginTop: 10, marginBottom: 2 }}>
            {t('shifts.totals')}
          </div>
          <Row label={t('shifts.sales')} value={amount(shift.totals.net_sales)} />
          <Row label={t('shifts.refunds')} value={amount(shift.totals.refunds_total)} />
          <Row label={t('shifts.orders')} value={String(shift.totals.orders_count)} />
          <Row label={t('shifts.expectedCash')} value={amount(shift.totals.cash_expected)} strong />
        </>
      )}
    </Card>
  );
}

/** Nothing is open: the float field and the action that starts a shift. */
export function OpenShiftCard({
  openingFloat,
  busy,
  onChange,
  onOpen,
}: {
  openingFloat: string;
  busy: boolean;
  onChange: (value: string) => void;
  onOpen: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Card title={t('shifts.none')}>
      <Field label={t('shifts.openingFloat')}>
        <Input
          type="number"
          min="0"
          step="0.01"
          value={openingFloat}
          onChange={(e) => onChange(e.target.value)}
        />
      </Field>
      <div className="ros-row" style={{ justifyContent: 'flex-end', marginTop: 16 }}>
        <Button variant="primary" disabled={busy} onClick={onOpen}>
          <UnlockKeyhole size={15} style={{ marginInlineEnd: 6 }} />
          {t('shifts.open')}
        </Button>
      </div>
    </Card>
  );
}

/** Closed shifts with their counted cash and variance. */
export function ShiftHistoryCard({ shifts }: { shifts: Shift[] }) {
  const { t } = useTranslation();

  return (
    <Card title={t('shifts.history')} style={{ marginTop: 16 }}>
      {shifts.length === 0 ? (
        <EmptyState message={t('shifts.empty')} />
      ) : (
        <DataTable<Shift>
          rows={shifts}
          rowKey={(shift) => shift.id}
          columns={[
            {
              key: 'number',
              header: t('shifts.number'),
              render: (shift) => (
                <span className="ros-num" style={{ fontWeight: 700 }}>
                  <Clock size={13} style={{ marginInlineEnd: 6, verticalAlign: 'middle' }} />
                  {shift.shift_number}
                </span>
              ),
            },
            {
              key: 'opened',
              header: t('shifts.openedAt'),
              render: (shift) => (
                <span className="ros-num">{new Date(shift.opened_at).toLocaleString()}</span>
              ),
            },
            {
              key: 'closed',
              header: t('shifts.closedAt'),
              render: (shift) =>
                shift.closed_at ? (
                  <span className="ros-num">{new Date(shift.closed_at).toLocaleString()}</span>
                ) : (
                  <Badge tone="success">{t('shifts.openStatus')}</Badge>
                ),
            },
            {
              key: 'collected',
              header: t('shifts.collected'),
              render: (shift) => (
                <span className="ros-num">
                  {amount(shift.collected_total ?? shift.totals?.net_sales)}
                </span>
              ),
            },
            {
              key: 'expected',
              header: t('shifts.expectedCash'),
              render: (shift) => <span className="ros-num">{amount(shift.expected_cash)}</span>,
            },
            {
              key: 'counted',
              header: t('shifts.countedCash'),
              render: (shift) => <span className="ros-num">{amount(shift.counted_cash)}</span>,
            },
            {
              key: 'variance',
              header: t('shifts.variance'),
              render: (shift) => {
                const n = shift.variance === null ? 0 : Number.parseFloat(shift.variance);
                return (
                  <span
                    className="ros-num"
                    style={{ color: n === 0 ? 'var(--ros-success)' : 'var(--ros-danger)' }}
                  >
                    {amount(shift.variance)}
                  </span>
                );
              },
            },
          ]}
        />
      )}
    </Card>
  );
}

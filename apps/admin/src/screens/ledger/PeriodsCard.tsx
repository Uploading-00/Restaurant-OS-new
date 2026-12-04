/** Accounting periods: the lock form and every locked period with who locked it. */
import { useTranslation } from 'react-i18next';
import { Lock, LockOpen } from 'lucide-react';
import type { LedgerPeriod } from '@ros/types';
import { Button, Card, Input } from '@ros/ui';

export function PeriodsCard({
  periods,
  period,
  busy,
  canClose,
  onPeriod,
  onLock,
  onUnlock,
}: {
  periods: LedgerPeriod[];
  period: string;
  busy: boolean;
  canClose: boolean;
  onPeriod: (value: string) => void;
  onLock: () => void;
  onUnlock: (period: string) => void;
}) {
  const { t } = useTranslation();

  return (
    <Card title={t('ledger.periods')}>
      {canClose && (
        <div className="ros-row" style={{ gap: 8, marginBottom: 12, flexWrap: 'wrap' }}>
          <Input
            value={period}
            onChange={(e) => onPeriod(e.target.value)}
            placeholder="YYYY-MM"
            style={{ maxWidth: 130 }}
          />
          <Button onClick={onLock} disabled={busy}>
            <Lock size={14} style={{ marginInlineEnd: 6 }} />
            {t('ledger.lock')}
          </Button>
        </div>
      )}
      {periods.length === 0 ? (
        <div className="ros-muted">{t('ledger.empty')}</div>
      ) : (
        periods.map((p) => (
          <div
            key={p.period}
            className="ros-row ros-row--spread"
            style={{ padding: '8px 0', borderBottom: '1px solid var(--ros-border)' }}
          >
            <div>
              <strong className="ros-num">{p.period}</strong>
              <div className="ros-muted" style={{ fontSize: 12 }}>
                {t('ledger.lockedBy')}: {p.locked_by_name ?? '—'}
              </div>
            </div>
            {canClose && (
              <Button size="sm" onClick={() => onUnlock(p.period)} disabled={busy}>
                <LockOpen size={13} style={{ marginInlineEnd: 6 }} />
                {t('ledger.unlock')}
              </Button>
            )}
          </div>
        ))
      )}
    </Card>
  );
}

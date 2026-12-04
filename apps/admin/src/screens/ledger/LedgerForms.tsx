/**
 * The two write cards of the ledger: the manual entry form (one amount → one
 * debit + one credit) and the accounting periods (lock / unlock).
 */
import { useTranslation } from 'react-i18next';
import { Lock, LockOpen, Plus } from 'lucide-react';
import type { LedgerAccount, LedgerPeriod } from '@ros/types';
import { Button, Card, Input, Select } from '@ros/ui';
import { accountName } from './format';

/** What the manual-entry form holds; the screen owns the state. */
export interface EntryForm {
  memo: string;
  debitCode: string;
  creditCode: string;
  amount: string;
}

export const EMPTY_ENTRY: EntryForm = {
  memo: '',
  debitCode: '1000',
  creditCode: '3000',
  amount: '',
};

export function ManualEntryCard({
  canPost,
  busy,
  accounts,
  entry,
  onChange,
  onPost,
}: {
  canPost: boolean;
  busy: boolean;
  accounts: LedgerAccount[];
  entry: EntryForm;
  onChange: (patch: Partial<EntryForm>) => void;
  onPost: () => void;
}) {
  const { t, i18n } = useTranslation();
  const options = accounts.map((a) => (
    <option key={a.code} value={a.code}>
      {a.code} — {accountName(a, i18n.language)}
    </option>
  ));

  return (
    <Card title={t('ledger.manualEntry')}>
      {!canPost ? (
        <div className="ros-muted">{t('ledger.readOnly')}</div>
      ) : (
        <div style={{ display: 'grid', gap: 10 }}>
          <label className="ros-field">
            <span className="ros-label">{t('ledger.memo')}</span>
            <Input value={entry.memo} onChange={(e) => onChange({ memo: e.target.value })} />
          </label>
          <label className="ros-field">
            <span className="ros-label">{t('ledger.debitAccount')}</span>
            <Select value={entry.debitCode} onChange={(e) => onChange({ debitCode: e.target.value })}>
              {options}
            </Select>
          </label>
          <label className="ros-field">
            <span className="ros-label">{t('ledger.creditAccount')}</span>
            <Select value={entry.creditCode} onChange={(e) => onChange({ creditCode: e.target.value })}>
              {options}
            </Select>
          </label>
          <label className="ros-field">
            <span className="ros-label">{t('ledger.amount')}</span>
            <Input
              inputMode="decimal"
              value={entry.amount}
              onChange={(e) => onChange({ amount: e.target.value })}
              placeholder="0.00"
            />
          </label>
          <Button
            onClick={onPost}
            disabled={busy || !entry.memo.trim() || !entry.amount.trim()}
          >
            <Plus size={14} style={{ marginInlineEnd: 6 }} />
            {t('ledger.post')}
          </Button>
        </div>
      )}
    </Card>
  );
}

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

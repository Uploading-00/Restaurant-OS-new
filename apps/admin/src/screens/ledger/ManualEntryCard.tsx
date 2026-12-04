/** Manual entry form: memo, the two accounts and one amount (balanced). */
import { useTranslation } from 'react-i18next';
import { Plus } from 'lucide-react';
import type { LedgerAccount } from '@ros/types';
import { Button, Card, Input, Select } from '@ros/ui';
import { accountName } from './format';

export function ManualEntryCard({
  canPost,
  busy,
  accounts,
  memo,
  debitCode,
  creditCode,
  amount,
  onMemo,
  onDebit,
  onCredit,
  onAmount,
  onPost,
}: {
  canPost: boolean;
  busy: boolean;
  accounts: LedgerAccount[];
  memo: string;
  debitCode: string;
  creditCode: string;
  amount: string;
  onMemo: (value: string) => void;
  onDebit: (value: string) => void;
  onCredit: (value: string) => void;
  onAmount: (value: string) => void;
  onPost: () => void;
}) {
  const { t, i18n } = useTranslation();

  return (
    <Card title={t('ledger.manualEntry')}>
      {!canPost ? (
        <div className="ros-muted">{t('ledger.readOnly')}</div>
      ) : (
        <div style={{ display: 'grid', gap: 10 }}>
          <label className="ros-field">
            <span className="ros-label">{t('ledger.memo')}</span>
            <Input value={memo} onChange={(e) => onMemo(e.target.value)} />
          </label>
          <label className="ros-field">
            <span className="ros-label">{t('ledger.debitAccount')}</span>
            <Select value={debitCode} onChange={(e) => onDebit(e.target.value)}>
              {accounts.map((a) => (
                <option key={a.code} value={a.code}>
                  {a.code} — {accountName(a, i18n.language)}
                </option>
              ))}
            </Select>
          </label>
          <label className="ros-field">
            <span className="ros-label">{t('ledger.creditAccount')}</span>
            <Select value={creditCode} onChange={(e) => onCredit(e.target.value)}>
              {accounts.map((a) => (
                <option key={a.code} value={a.code}>
                  {a.code} — {accountName(a, i18n.language)}
                </option>
              ))}
            </Select>
          </label>
          <label className="ros-field">
            <span className="ros-label">{t('ledger.amount')}</span>
            <Input
              inputMode="decimal"
              value={amount}
              onChange={(e) => onAmount(e.target.value)}
              placeholder="0.00"
            />
          </label>
          <Button onClick={onPost} disabled={busy || !memo.trim() || !amount.trim()}>
            <Plus size={14} style={{ marginInlineEnd: 6 }} />
            {t('ledger.post')}
          </Button>
        </div>
      )}
    </Card>
  );
}

/**
 * General ledger (Phase 9, ledger.view): trial balance, journal entries,
 * manual postings (ledger.post) and accounting-period locks (ledger.close).
 * Every figure is server-computed; this screen only formats it.
 *
 * This screen owns the state and the writes; `ledger/` renders it.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { RefreshCw } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import type { JournalEntry, LedgerAccount, LedgerPeriod, TrialBalance } from '@ros/types';
import { Badge, Button, Card, ErrorState, Input, Spinner, useToast } from '@ros/ui';
import { CURRENT_MONTH, localIso } from './ledger/format';
import { JournalCard } from './ledger/JournalCard';
import { ManualEntryCard } from './ledger/ManualEntryCard';
import { PeriodsCard } from './ledger/PeriodsCard';
import { TrialBalanceCard } from './ledger/TrialBalanceCard';

export function LedgerScreen({
  canPost,
  canClose,
}: {
  canPost: boolean;
  canClose: boolean;
}) {
  const { t } = useTranslation();
  const toast = useToast();
  const today = new Date();
  const [from, setFrom] = useState(
    localIso(new Date(today.getFullYear(), today.getMonth(), 1)),
  );
  const [to, setTo] = useState(localIso(today));
  const [tb, setTb] = useState<TrialBalance | null>(null);
  const [entries, setEntries] = useState<JournalEntry[]>([]);
  const [accounts, setAccounts] = useState<LedgerAccount[]>([]);
  const [periods, setPeriods] = useState<LedgerPeriod[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // Manual entry form
  const [memo, setMemo] = useState('');
  const [debitCode, setDebitCode] = useState('1000');
  const [creditCode, setCreditCode] = useState('3000');
  const [amount, setAmount] = useState('');

  // Period lock form
  const [period, setPeriod] = useState(CURRENT_MONTH);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const [balance, journal, accs, locks] = await Promise.all([
        api.get<TrialBalance>(`/ledger/trial-balance?from=${from}&to=${to}`),
        api.get<{ items: JournalEntry[] }>(`/ledger/entries?from=${from}&to=${to}&page_size=50`),
        api.get<{ items: LedgerAccount[] }>('/ledger/accounts'),
        api.get<{ items: LedgerPeriod[] }>('/ledger/periods'),
      ]);
      setTb(balance);
      setEntries(journal.items);
      setAccounts(accs.items);
      setPeriods(locks.items);
    } catch (e) {
      setError(e instanceof ApiClientError ? e.message : t('errors.network'));
    } finally {
      setLoading(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [from, to]);

  useEffect(() => {
    void load();
  }, [load]);

  const postEntry = async () => {
    if (!memo.trim() || !amount.trim()) return;
    setBusy(true);
    try {
      await api.post('/ledger/entries', {
        memo: memo.trim(),
        lines: [
          { account_code: debitCode, debit: amount },
          { account_code: creditCode, credit: amount },
        ],
      });
      toast(t('ledger.posted'), 'success');
      setMemo('');
      setAmount('');
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  const lockPeriod = async () => {
    setBusy(true);
    try {
      await api.post(`/ledger/periods/${period}/lock`, {});
      toast(t('ledger.locked'), 'success');
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  const unlockPeriod = async (value: string) => {
    setBusy(true);
    try {
      await api.delete(`/ledger/periods/${value}`);
      toast(t('ledger.unlocked'), 'success');
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="ros-anim-in">
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14, flexWrap: 'wrap' }}>
        <h1 className="ros-page-title" style={{ margin: 0 }}>{t('ledger.title')}</h1>
        {tb && (
          <Badge tone={tb.balanced ? 'success' : 'danger'}>
            {tb.balanced ? t('ledger.balanced') : t('ledger.notBalanced')}
          </Badge>
        )}
      </div>
      <div className="ros-kpi__label" style={{ marginBottom: 12 }}>{t('ledger.note')}</div>

      <Card>
        <div className="ros-row" style={{ gap: 10, flexWrap: 'wrap', alignItems: 'flex-end' }}>
          <label className="ros-field" style={{ maxWidth: 170 }}>
            <span className="ros-label">{t('ledger.from')}</span>
            <Input type="date" value={from} onChange={(e) => setFrom(e.target.value)} />
          </label>
          <label className="ros-field" style={{ maxWidth: 170 }}>
            <span className="ros-label">{t('ledger.to')}</span>
            <Input type="date" value={to} onChange={(e) => setTo(e.target.value)} />
          </label>
          <Button onClick={() => void load()} disabled={loading}>
            <RefreshCw size={14} style={{ marginInlineEnd: 6 }} />
            {t('ledger.refresh')}
          </Button>
        </div>
      </Card>

      {loading && <Spinner />}
      {!loading && error && <ErrorState message={error} onRetry={() => void load()} />}
      {!loading && !error && tb && (
        <>
          <TrialBalanceCard balance={tb} />
          <JournalCard entries={entries} currency={tb.currency} />

          <div className="ros-grid" style={{ gridTemplateColumns: 'repeat(auto-fit, minmax(320px, 1fr))', gap: 16, marginTop: 16 }}>
            <ManualEntryCard
              canPost={canPost}
              busy={busy}
              accounts={accounts}
              memo={memo}
              debitCode={debitCode}
              creditCode={creditCode}
              amount={amount}
              onMemo={setMemo}
              onDebit={setDebitCode}
              onCredit={setCreditCode}
              onAmount={setAmount}
              onPost={() => void postEntry()}
            />
            <PeriodsCard
              periods={periods}
              period={period}
              busy={busy}
              canClose={canClose}
              onPeriod={setPeriod}
              onLock={() => void lockPeriod()}
              onUnlock={(value) => void unlockPeriod(value)}
            />
          </div>
        </>
      )}
    </div>
  );
}

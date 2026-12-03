/**
 * General ledger (Phase 9, ledger.view): trial balance, journal entries,
 * manual postings (ledger.post) and accounting-period locks (ledger.close).
 * Every figure is server-computed; this screen only formats it.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Lock, LockOpen, RefreshCw, Plus } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import { formatMoney } from '@ros/i18n';
import type { JournalEntry, LedgerAccount, LedgerPeriod, TrialBalance } from '@ros/types';
import {
  Badge,
  Button,
  Card,
  EmptyState,
  ErrorState,
  Input,
  Select,
  Spinner,
  useToast,
} from '@ros/ui';

/** Local calendar date as YYYY-MM-DD (never shifted by the UTC offset). */
function localIso(date: Date): string {
  const shifted = new Date(date.getTime() - date.getTimezoneOffset() * 60_000);
  return shifted.toISOString().slice(0, 10);
}

const CURRENT_MONTH = (() => {
  const now = new Date();
  return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}`;
})();

const SOURCE_KEY: Record<JournalEntry['source_type'], string> = {
  payment: 'payment',
  invoice: 'invoice',
  purchase_receipt: 'purchaseReceipt',
  manual: 'manual',
  reversal: 'reversal',
};

export function LedgerScreen({
  canPost,
  canClose,
}: {
  canPost: boolean;
  canClose: boolean;
}) {
  const { t, i18n } = useTranslation();
  const toast = useToast();
  const lang = i18n.language;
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

  const money = (value: string) => formatMoney(value, tb?.currency ?? 'SAR', lang);
  const accountName = (a: { name_ar: string; name_en: string }) =>
    lang === 'ar' ? a.name_ar : a.name_en;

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
          <Card title={t('ledger.trialBalance')}>
            <div style={{ overflowX: 'auto' }}>
              <table className="ros-table">
                <thead>
                  <tr>
                    <th>{t('ledger.code')}</th>
                    <th>{t('ledger.account')}</th>
                    <th>{t('ledger.type')}</th>
                    <th>{t('ledger.debit')}</th>
                    <th>{t('ledger.credit')}</th>
                    <th>{t('ledger.balance')}</th>
                  </tr>
                </thead>
                <tbody>
                  {tb.items.map((row) => (
                    <tr key={row.code}>
                      <td className="ros-num">{row.code}</td>
                      <td>{accountName(row)}</td>
                      <td className="ros-muted">{t(`ledger.${row.type}`)}</td>
                      <td className="ros-num">{money(row.debit)}</td>
                      <td className="ros-num">{money(row.credit)}</td>
                      <td className="ros-num" style={{ fontWeight: 700 }}>{money(row.balance)}</td>
                    </tr>
                  ))}
                  <tr>
                    <td colSpan={3} style={{ fontWeight: 800 }}>{t('ledger.total')}</td>
                    <td className="ros-num" style={{ fontWeight: 800 }}>{money(tb.debit_total)}</td>
                    <td className="ros-num" style={{ fontWeight: 800 }}>{money(tb.credit_total)}</td>
                    <td />
                  </tr>
                </tbody>
              </table>
            </div>
          </Card>

          <Card title={t('ledger.entries')}>
            {entries.length === 0 ? (
              <EmptyState message={t('ledger.empty')} />
            ) : (
              <div style={{ overflowX: 'auto' }}>
                <table className="ros-table">
                  <thead>
                    <tr>
                      <th>{t('ledger.entryNumber')}</th>
                      <th>{t('ledger.date')}</th>
                      <th>{t('ledger.memo')}</th>
                      <th>{t('ledger.lines')}</th>
                      <th>{t('ledger.source')}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {entries.map((entry) => (
                      <tr key={entry.id}>
                        <td className="ros-num">#{entry.entry_number}</td>
                        <td className="ros-num">{entry.entry_date}</td>
                        <td>{entry.memo}</td>
                        <td style={{ fontSize: 12 }}>
                          {entry.lines.map((line, i) => (
                            <div key={`${entry.id}-${i}`} className="ros-num ros-muted">
                              {line.account_code} · {line.account_name} ·{' '}
                              {line.debit !== '0.00'
                                ? `${t('ledger.debit')} ${money(line.debit)}`
                                : `${t('ledger.credit')} ${money(line.credit)}`}
                            </div>
                          ))}
                        </td>
                        <td>
                          <Badge tone={entry.source_type === 'reversal' ? 'warning' : 'success'}>
                            {t(`ledger.${SOURCE_KEY[entry.source_type]}`)}
                          </Badge>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>

          <div className="ros-grid" style={{ gridTemplateColumns: 'repeat(auto-fit, minmax(320px, 1fr))', gap: 16, marginTop: 16 }}>
            <Card title={t('ledger.manualEntry')}>
              {!canPost ? (
                <div className="ros-muted">{t('ledger.readOnly')}</div>
              ) : (
                <div style={{ display: 'grid', gap: 10 }}>
                  <label className="ros-field">
                    <span className="ros-label">{t('ledger.memo')}</span>
                    <Input value={memo} onChange={(e) => setMemo(e.target.value)} />
                  </label>
                  <label className="ros-field">
                    <span className="ros-label">{t('ledger.debitAccount')}</span>
                    <Select value={debitCode} onChange={(e) => setDebitCode(e.target.value)}>
                      {accounts.map((a) => (
                        <option key={a.code} value={a.code}>
                          {a.code} — {accountName(a)}
                        </option>
                      ))}
                    </Select>
                  </label>
                  <label className="ros-field">
                    <span className="ros-label">{t('ledger.creditAccount')}</span>
                    <Select value={creditCode} onChange={(e) => setCreditCode(e.target.value)}>
                      {accounts.map((a) => (
                        <option key={a.code} value={a.code}>
                          {a.code} — {accountName(a)}
                        </option>
                      ))}
                    </Select>
                  </label>
                  <label className="ros-field">
                    <span className="ros-label">{t('ledger.amount')}</span>
                    <Input
                      inputMode="decimal"
                      value={amount}
                      onChange={(e) => setAmount(e.target.value)}
                      placeholder="0.00"
                    />
                  </label>
                  <Button
                    onClick={() => void postEntry()}
                    disabled={busy || !memo.trim() || !amount.trim()}
                  >
                    <Plus size={14} style={{ marginInlineEnd: 6 }} />
                    {t('ledger.post')}
                  </Button>
                </div>
              )}
            </Card>

            <Card title={t('ledger.periods')}>
              {canClose && (
                <div className="ros-row" style={{ gap: 8, marginBottom: 12, flexWrap: 'wrap' }}>
                  <Input
                    value={period}
                    onChange={(e) => setPeriod(e.target.value)}
                    placeholder="YYYY-MM"
                    style={{ maxWidth: 130 }}
                  />
                  <Button onClick={() => void lockPeriod()} disabled={busy}>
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
                      <Button size="sm" onClick={() => void unlockPeriod(p.period)} disabled={busy}>
                        <LockOpen size={13} style={{ marginInlineEnd: 6 }} />
                        {t('ledger.unlock')}
                      </Button>
                    )}
                  </div>
                ))
              )}
            </Card>
          </div>
        </>
      )}
    </div>
  );
}

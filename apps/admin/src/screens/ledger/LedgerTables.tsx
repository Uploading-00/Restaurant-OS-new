/**
 * The two read-only tables of the ledger: the trial balance and the journal.
 * Both are server-computed figures formatted for the active language.
 */
import { useTranslation } from 'react-i18next';
import { formatMoney } from '@ros/i18n';
import type { JournalEntry, TrialBalance } from '@ros/types';
import { Badge, Card, EmptyState } from '@ros/ui';
import { SOURCE_KEY, accountName } from './format';

export function TrialBalanceCard({ balance }: { balance: TrialBalance }) {
  const { t, i18n } = useTranslation();
  const lang = i18n.language;
  const money = (value: string) => formatMoney(value, balance.currency, lang);

  return (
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
            {balance.items.map((row) => (
              <tr key={row.code}>
                <td className="ros-num">{row.code}</td>
                <td>{accountName(row, lang)}</td>
                <td className="ros-muted">{t(`ledger.${row.type}`)}</td>
                <td className="ros-num">{money(row.debit)}</td>
                <td className="ros-num">{money(row.credit)}</td>
                <td className="ros-num" style={{ fontWeight: 700 }}>{money(row.balance)}</td>
              </tr>
            ))}
            <tr>
              <td colSpan={3} style={{ fontWeight: 800 }}>{t('ledger.total')}</td>
              <td className="ros-num" style={{ fontWeight: 800 }}>{money(balance.debit_total)}</td>
              <td className="ros-num" style={{ fontWeight: 800 }}>{money(balance.credit_total)}</td>
              <td />
            </tr>
          </tbody>
        </table>
      </div>
    </Card>
  );
}

export function JournalCard({
  entries,
  currency,
}: {
  entries: JournalEntry[];
  currency: string;
}) {
  const { t, i18n } = useTranslation();
  const money = (value: string) => formatMoney(value, currency, i18n.language);

  return (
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
  );
}

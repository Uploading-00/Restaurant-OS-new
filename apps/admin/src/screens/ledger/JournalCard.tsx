/** Journal: one row per entry, its lines and the source it came from. */
import { useTranslation } from 'react-i18next';
import { formatMoney } from '@ros/i18n';
import type { JournalEntry } from '@ros/types';
import { Badge, Card, EmptyState } from '@ros/ui';
import { SOURCE_KEY } from './format';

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

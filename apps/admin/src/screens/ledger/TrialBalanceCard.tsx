/** Trial balance: the server-computed rows plus the debit/credit totals. */
import { useTranslation } from 'react-i18next';
import { formatMoney } from '@ros/i18n';
import type { TrialBalance } from '@ros/types';
import { Card } from '@ros/ui';
import { accountName } from './format';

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

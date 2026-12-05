/** The two filters of the orders list: status and sales channel. */
import { useTranslation } from 'react-i18next';
import { Select } from '@ros/ui';
import { SOURCES, STATUSES } from './format';

export function OrderFilters({
  status,
  source,
  onChange,
}: {
  status: string;
  source: string;
  onChange: (changed: { status?: string; source?: string }) => void;
}) {
  const { t } = useTranslation();

  return (
    <>
      <Select
        value={status}
        onChange={(e) => onChange({ status: e.target.value })}
        aria-label={t('app.status')}
        style={{ width: 180 }}
      >
        <option value="">{t('app.all')}</option>
        {STATUSES.map((s) => (
          <option key={s} value={s}>
            {t(`order.${s}`)}
          </option>
        ))}
      </Select>
      <Select
        value={source}
        onChange={(e) => onChange({ source: e.target.value })}
        aria-label={t('order.channel')}
        style={{ width: 160 }}
      >
        <option value="">
          {t('app.all')} — {t('order.channel')}
        </option>
        {SOURCES.map((src) => (
          <option key={src} value={src}>
            {t(`order.src_${src}`)}
          </option>
        ))}
      </Select>
    </>
  );
}

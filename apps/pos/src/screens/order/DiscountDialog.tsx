/** Percentage or fixed-amount discount (permission-gated by the caller). */
import { useTranslation } from 'react-i18next';
import { Button, Dialog, Field, Input, Select } from '@ros/ui';

export function DiscountDialog({
  open,
  onClose,
  type,
  onType,
  value,
  onValue,
  busy,
  onApply,
}: {
  open: boolean;
  onClose: () => void;
  type: 'percentage' | 'fixed_amount';
  onType: (type: 'percentage' | 'fixed_amount') => void;
  value: string;
  onValue: (value: string) => void;
  busy: boolean;
  onApply: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onClose={onClose} title={t('order.discount')}>
      <Field label={t('order.discountType')}>
        <Select
          value={type}
          onChange={(e) => onType(e.target.value as 'percentage' | 'fixed_amount')}
        >
          <option value="percentage">{t('order.percentage')} %</option>
          <option value="fixed_amount">{t('order.fixed')}</option>
        </Select>
      </Field>
      <Field label={t('order.value')}>
        <Input inputMode="decimal" value={value} onChange={(e) => onValue(e.target.value)} />
      </Field>
      <Button variant="primary" style={{ width: '100%' }} disabled={busy || !value} onClick={onApply}>
        {t('order.applyDiscount')}
      </Button>
    </Dialog>
  );
}

/**
 * Checkout: method and amount. Overpayment is blocked in the UI as well as by
 * the server; the idempotency key lives in the screen for the whole dialog.
 */
import { useTranslation } from 'react-i18next';
import type { PaymentMethod } from '@ros/types';
import { Button, Dialog, Field, Input, Select } from '@ros/ui';

export function CheckoutDialog({
  open,
  onClose,
  methods,
  method,
  onMethod,
  amount,
  onAmount,
  dueTotal,
  dueAmount,
  money,
  busy,
  onConfirm,
}: {
  open: boolean;
  onClose: () => void;
  methods: PaymentMethod[];
  method: string;
  onMethod: (id: string) => void;
  amount: string;
  onAmount: (value: string) => void;
  dueTotal: string;
  dueAmount: number;
  money: (value: string) => string;
  busy: boolean;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onClose={onClose} title={t('checkout.title')}>
      <Field label={t('checkout.method')}>
        <Select value={method} onChange={(e) => onMethod(e.target.value)}>
          {methods.map((m) => (
            <option key={m.id} value={m.id}>{m.name}</option>
          ))}
        </Select>
      </Field>
      <Field label={`${t('checkout.amount')} (${money(dueTotal)})`}>
        <Input inputMode="decimal" value={amount} onChange={(e) => onAmount(e.target.value)} />
      </Field>
      {parseFloat(amount || '0') > dueAmount && (
        <div style={{ color: 'var(--ros-danger)', fontSize: 12, marginBottom: 8 }}>
          {t('checkout.overpay')}
        </div>
      )}
      <Button
        variant="success"
        size="lg"
        style={{ width: '100%' }}
        disabled={
          busy ||
          !method ||
          parseFloat(amount || '0') <= 0 ||
          parseFloat(amount || '0') > dueAmount
        }
        onClick={onConfirm}
      >
        {busy ? t('app.loading') : t('checkout.confirmPayment')}
      </Button>
    </Dialog>
  );
}

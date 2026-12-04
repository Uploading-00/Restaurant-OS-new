/**
 * The four order dialogs that are a single field plus a confirm: discount,
 * merge, kitchen note and cancel. They share `FormDialog`'s shell, so nothing
 * here needs a file of its own.
 */
import { useTranslation } from 'react-i18next';
import { Field, Input, Select, Textarea } from '@ros/ui';
import { FormDialog, type Shell } from './FormDialog';

export function DiscountDialog({
  open,
  onClose,
  type,
  onType,
  value,
  onValue,
  busy,
  onApply,
}: Shell & {
  type: 'percentage' | 'fixed_amount';
  onType: (type: 'percentage' | 'fixed_amount') => void;
  value: string;
  onValue: (value: string) => void;
  busy: boolean;
  onApply: () => void;
}) {
  const { t } = useTranslation();

  return (
    <FormDialog
      open={open}
      onClose={onClose}
      title={t('order.discount')}
      submitLabel={t('order.applyDiscount')}
      onSubmit={onApply}
      disabled={busy || !value}
    >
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
    </FormDialog>
  );
}

export function MergeDialog({
  open,
  onClose,
  source,
  onSource,
  onConfirm,
}: Shell & {
  source: string;
  onSource: (value: string) => void;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();

  return (
    <FormDialog
      open={open}
      onClose={onClose}
      title={t('order.merge')}
      submitLabel={t('order.merge')}
      onSubmit={onConfirm}
      disabled={!source}
    >
      <Field label={t('order.mergeSource')}>
        <Input value={source} onChange={(e) => onSource(e.target.value)} placeholder="order id" />
      </Field>
    </FormDialog>
  );
}

export function NoteDialog({
  open,
  onClose,
  value,
  onValue,
  busy,
  onSave,
}: Shell & {
  value: string;
  onValue: (value: string) => void;
  busy: boolean;
  onSave: () => void;
}) {
  const { t } = useTranslation();

  return (
    <FormDialog
      open={open}
      onClose={onClose}
      title={t('order.kitchenNotes')}
      submitLabel={t('app.save')}
      onSubmit={onSave}
      disabled={busy}
    >
      <Field label={t('order.notes')}>
        <Textarea value={value} onChange={(e) => onValue(e.target.value)} rows={3} />
      </Field>
    </FormDialog>
  );
}

export function CancelDialog({
  open,
  onClose,
  reason,
  onReason,
  onConfirm,
}: Shell & {
  reason: string;
  onReason: (value: string) => void;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();

  return (
    <FormDialog
      open={open}
      onClose={onClose}
      title={t('order.cancelOrder')}
      submitLabel={t('order.cancelOrder')}
      onSubmit={onConfirm}
      disabled={!reason.trim()}
      variant="danger"
    >
      <Field label={t('order.cancelReason')}>
        <Textarea value={reason} onChange={(e) => onReason(e.target.value)} />
      </Field>
    </FormDialog>
  );
}

/** Closing a shift: the expected cash it compares against, the count and a note. */
import { useTranslation } from 'react-i18next';
import type { Shift } from '@ros/types';
import { Button, Dialog, Field, Input } from '@ros/ui';
import { amount } from './format';

export function CloseShiftDialog({
  open,
  current,
  countedCash,
  notes,
  busy,
  onCounted,
  onNotes,
  onSubmit,
  onClose,
}: {
  open: boolean;
  current: Shift | null;
  countedCash: string;
  notes: string;
  busy: boolean;
  onCounted: (value: string) => void;
  onNotes: (value: string) => void;
  onSubmit: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onClose={onClose} title={t('shifts.close')}>
      {current?.totals && (
        <p style={{ color: 'var(--ros-text-muted)', marginTop: 0 }}>
          {t('shifts.expectedCash')}:{' '}
          <b className="ros-num">{amount(current.totals.cash_expected)}</b>
        </p>
      )}
      <Field label={t('shifts.countedCash')}>
        <Input
          type="number"
          min="0"
          step="0.01"
          value={countedCash}
          onChange={(e) => onCounted(e.target.value)}
          autoFocus
        />
      </Field>
      <Field label={t('shifts.closingNotes')}>
        <Input value={notes} onChange={(e) => onNotes(e.target.value)} />
      </Field>
      <div className="ros-row" style={{ justifyContent: 'flex-end', marginTop: 16 }}>
        <Button onClick={onClose}>✕</Button>
        <Button variant="primary" disabled={busy} onClick={onSubmit}>
          {t('shifts.close')}
        </Button>
      </div>
    </Dialog>
  );
}

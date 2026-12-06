/**
 * Guided live restore (C1) — the written reason lives inside the dialog and
 * the confirm button stays disabled until it exists. The server verifies the
 * archive checksum, dumps the current database as a safety net, stages and
 * validates the restore, then swaps it under the live name; afterwards the
 * server must be restarted.
 */
import { useTranslation } from 'react-i18next';
import type { BackupRecord } from '@ros/types';
import { Button, Dialog, Textarea } from '@ros/ui';

export function RestoreBackupDialog({
  target,
  reason,
  busy,
  onReason,
  onConfirm,
  onClose,
}: {
  target: BackupRecord | null;
  reason: string;
  busy: boolean;
  onReason: (value: string) => void;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog
      open={target !== null}
      onClose={onClose}
      title={`${t('backup.restore')} — ${target?.filename ?? ''}`}
    >
      <p style={{ color: 'var(--ros-text-muted)' }}>{t('backup.restoreNote')}</p>
      <Textarea
        value={reason}
        onChange={(e) => onReason(e.target.value)}
        placeholder={t('backup.restoreReasonPrompt')}
        aria-label={t('backup.restoreReasonPrompt')}
      />
      <div className="ros-row" style={{ justifyContent: 'flex-end', marginTop: 16, gap: 8 }}>
        <Button onClick={onClose}>{t('app.cancel')}</Button>
        <Button variant="danger" disabled={busy || !reason.trim()} onClick={onConfirm}>
          {t('backup.restore')}
        </Button>
      </div>
    </Dialog>
  );
}

/**
 * The devices console dialogs: register a device, show its one-time
 * credentials, rename it, and confirm the two destructive actions.
 */
import { useTranslation } from 'react-i18next';
import type { Device } from '@ros/types';
import { Button, ConfirmDialog, Dialog, Field, Input, Select } from '@ros/ui';
import { APP_TYPES, type AppType, type DeviceCredentials } from './format';

export function RegisterDeviceDialog({
  open,
  name,
  appType,
  busy,
  onName,
  onType,
  onSubmit,
  onClose,
}: {
  open: boolean;
  name: string;
  appType: AppType;
  busy: boolean;
  onName: (value: string) => void;
  onType: (value: AppType) => void;
  onSubmit: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onClose={onClose} title={t('devices.registered')}>
      <Field label={t('devices.name')}>
        <Input value={name} onChange={(e) => onName(e.target.value)} placeholder="POS-3" />
      </Field>
      <Field label={t('devices.type')}>
        <Select value={appType} onChange={(e) => onType(e.target.value as AppType)}>
          {APP_TYPES.map((tp) => (
            <option key={tp} value={tp}>
              {tp}
            </option>
          ))}
        </Select>
      </Field>
      <Button
        variant="primary"
        style={{ width: '100%' }}
        disabled={busy || !name.trim()}
        onClick={onSubmit}
      >
        {t('app.create')}
      </Button>
    </Dialog>
  );
}

/** Shown once: the token is never readable again after this dialog closes. */
export function CredentialsDialog({
  credentials,
  onClose,
}: {
  credentials: DeviceCredentials | null;
  onClose: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={Boolean(credentials)} onClose={onClose} title={t('devices.registered')}>
      <p style={{ color: 'var(--ros-warning)', fontSize: 13 }}>{t('devices.registered')}</p>
      <Field label="device_id">
        <Input readOnly value={credentials?.device_id ?? ''} />
      </Field>
      <Field label="device_token">
        <Input readOnly value={credentials?.device_token ?? ''} />
      </Field>
      <Button
        className="ros-btn--sm"
        onClick={() => {
          if (credentials) {
            void navigator.clipboard?.writeText(
              `${credentials.device_id}\n${credentials.device_token}`,
            );
          }
        }}
        style={{ marginBottom: 8 }}
      >
        ⧉ {t('app.copy')}
      </Button>
      <Button variant="primary" style={{ width: '100%' }} onClick={onClose}>
        {t('app.confirm')}
      </Button>
    </Dialog>
  );
}

export function RenameDeviceDialog({
  device,
  value,
  busy,
  onChange,
  onSubmit,
  onClose,
}: {
  device: Device | null;
  value: string;
  busy: boolean;
  onChange: (value: string) => void;
  onSubmit: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={Boolean(device)} onClose={onClose} title={t('app.edit')}>
      <Field label={t('devices.name')}>
        <Input value={value} onChange={(e) => onChange(e.target.value)} />
      </Field>
      <Button
        variant="primary"
        style={{ width: '100%' }}
        disabled={busy || !value.trim()}
        onClick={onSubmit}
      >
        {t('app.save')}
      </Button>
    </Dialog>
  );
}

export function RotateTokenDialog({
  device,
  onConfirm,
  onCancel,
}: {
  device: Device | null;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();

  return (
    <ConfirmDialog
      open={Boolean(device)}
      title={t('devices.rotate')}
      message={t('devices.rotateNote')}
      confirmLabel={t('devices.rotate')}
      onConfirm={onConfirm}
      onCancel={onCancel}
    />
  );
}

export function DeleteDeviceDialog({
  device,
  onConfirm,
  onCancel,
}: {
  device: Device | null;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();

  return (
    <ConfirmDialog
      open={Boolean(device)}
      title={t('app.delete')}
      message={t('devices.deleteNote', { name: device?.name ?? '' })}
      danger
      confirmLabel={t('app.delete')}
      onConfirm={onConfirm}
      onCancel={onCancel}
    />
  );
}

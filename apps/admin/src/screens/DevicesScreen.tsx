/**
 * Device authorization (devices.view / devices.manage) — spec 8: devices on
 * the LAN are not trusted by network position; pair → authorize → login.
 * Beyond authorization this console also handles the routine maintenance an
 * operator actually needs: rename, rotate the pairing token, delete.
 *
 * This screen owns the state and the writes; `devices/` only renders.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { Device } from '@ros/types';
import { Button, ConfirmDialog, useToast } from '@ros/ui';
import {
  CredentialsDialog,
  RegisterDeviceDialog,
  RenameDeviceDialog,
} from './devices/DeviceDialogs';
import { DeviceList } from './devices/DeviceList';
import type { AppType, DeviceCredentials } from './devices/format';

export function DevicesScreen() {
  const { t } = useTranslation();
  const toast = useToast();
  const [devices, setDevices] = useState<Device[]>([]);
  const [open, setOpen] = useState(false);
  const [name, setName] = useState('');
  const [appType, setAppType] = useState<AppType>('pos');
  const [issued, setIssued] = useState<DeviceCredentials | null>(null);
  const [renaming, setRenaming] = useState<Device | null>(null);
  const [renameValue, setRenameValue] = useState('');
  const [deleting, setDeleting] = useState<Device | null>(null);
  const [rotating, setRotating] = useState<Device | null>(null);
  const [busy, setBusy] = useState(false);

  const fail = (e: unknown) =>
    toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');

  const load = useCallback(async () => {
    try {
      const data = await api.get<{ items: Device[] }>('/devices');
      setDevices(data.items);
    } catch (e) {
      fail(e);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const register = async () => {
    setBusy(true);
    try {
      // Provisioning another device must not overwrite this console's identity.
      const creds = await api.registerDevice(name.trim(), appType, false);
      setIssued(creds);
      setOpen(false);
      setName('');
      await load();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  const authorize = async (d: Device) => {
    try {
      await api.post(`/devices/${d.id}/authorize`);
      await load();
      toast(t('devices.authorized'), 'success');
    } catch (e) {
      fail(e);
    }
  };

  const revoke = async (d: Device) => {
    try {
      await api.post(`/devices/${d.id}/revoke`);
      await load();
    } catch (e) {
      fail(e);
    }
  };

  const startRename = (d: Device) => {
    setRenaming(d);
    setRenameValue(d.name);
  };

  const rename = async () => {
    if (!renaming || !renameValue.trim()) return;
    setBusy(true);
    try {
      await api.patch(`/devices/${renaming.id}`, { name: renameValue.trim() });
      setRenaming(null);
      await load();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  const rotate = async () => {
    if (!rotating) return;
    setBusy(true);
    try {
      const creds = await api.post<DeviceCredentials>(`/devices/${rotating.id}/rotate-token`);
      setIssued(creds);
      setRotating(null);
      await load();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    if (!deleting) return;
    setBusy(true);
    try {
      await api.delete(`/devices/${deleting.id}`);
      setDeleting(null);
      await load();
    } catch (e) {
      // 409 = this is the current session's device: revoke instead.
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div>
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14 }}>
        <h2 style={{ margin: 0 }}>{t('nav.devices')}</h2>
        <Button variant="primary" onClick={() => setOpen(true)}>
          + {t('devices.name')}
        </Button>
      </div>

      <DeviceList
        devices={devices}
        onAuthorize={(d) => void authorize(d)}
        onRevoke={(d) => void revoke(d)}
        onRename={startRename}
        onRotate={setRotating}
        onDelete={setDeleting}
      />

      <RegisterDeviceDialog
        open={open}
        name={name}
        appType={appType}
        busy={busy}
        onName={setName}
        onType={setAppType}
        onSubmit={() => void register()}
        onClose={() => setOpen(false)}
      />

      <CredentialsDialog credentials={issued} onClose={() => setIssued(null)} />

      <RenameDeviceDialog
        device={renaming}
        value={renameValue}
        busy={busy}
        onChange={setRenameValue}
        onSubmit={() => void rename()}
        onClose={() => setRenaming(null)}
      />

      <ConfirmDialog
        open={Boolean(rotating)}
        title={t('devices.rotate')}
        message={t('devices.rotateNote')}
        confirmLabel={t('devices.rotate')}
        onConfirm={() => void rotate()}
        onCancel={() => setRotating(null)}
      />

      <ConfirmDialog
        open={Boolean(deleting)}
        title={t('app.delete')}
        message={t('devices.deleteNote', { name: deleting?.name ?? '' })}
        danger
        confirmLabel={t('app.delete')}
        onConfirm={() => void remove()}
        onCancel={() => setDeleting(null)}
      />
    </div>
  );
}

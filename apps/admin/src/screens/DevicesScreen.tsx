/**
 * Device authorization (devices.view / devices.manage) — spec 8: devices on
 * the LAN are not trusted by network position; pair → authorize → login.
 * Beyond authorization this console also handles the routine maintenance an
 * operator actually needs: rename, rotate the pairing token, delete.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { Device } from '@ros/types';
import { Badge, Button, Card, ConfirmDialog, Dialog, Field, Input, Select, useToast } from '@ros/ui';
import { formatDateTime } from '@ros/i18n';

const APP_TYPES = ['pos', 'kds', 'waiter', 'admin', 'reports', 'customer_display'] as const;

export function DevicesScreen() {
  const { t, i18n } = useTranslation();
  const toast = useToast();
  const [devices, setDevices] = useState<Device[]>([]);
  const [open, setOpen] = useState(false);
  const [name, setName] = useState('');
  const [appType, setAppType] = useState<(typeof APP_TYPES)[number]>('pos');
  const [issued, setIssued] = useState<{ device_id: string; device_token: string } | null>(null);
  const [renaming, setRenaming] = useState<Device | null>(null);
  const [renameValue, setRenameValue] = useState('');
  const [deleting, setDeleting] = useState<Device | null>(null);
  const [rotating, setRotating] = useState<Device | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const data = await api.get<{ items: Device[] }>('/devices');
      setDevices(data.items);
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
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
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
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
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    }
  };

  const revoke = async (d: Device) => {
    try {
      await api.post(`/devices/${d.id}/revoke`);
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    }
  };

  const rename = async () => {
    if (!renaming || !renameValue.trim()) return;
    setBusy(true);
    try {
      await api.patch(`/devices/${renaming.id}`, { name: renameValue.trim() });
      setRenaming(null);
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  const rotate = async () => {
    if (!rotating) return;
    setBusy(true);
    try {
      const creds = await api.post<{ device_id: string; device_token: string }>(
        `/devices/${rotating.id}/rotate-token`,
      );
      setIssued(creds);
      setRotating(null);
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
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
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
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

      <Card>
        {devices.map((d) => (
          <div key={d.id} className="ros-row ros-row--spread" style={{ padding: '10px 0', borderBottom: '1px solid var(--ros-border)', gap: 10, flexWrap: 'wrap' }}>
            <div>
              <strong>{d.name}</strong>
              <div style={{ fontSize: 12, color: 'var(--ros-text-muted)' }}>
                {d.app_type}
                {d.last_seen_at ? ` · ${formatDateTime(d.last_seen_at, i18n.language)}` : ''}
              </div>
            </div>
            <div className="ros-row">
              <Badge tone={d.status === 'authorized' ? 'success' : d.status === 'pending' ? 'warning' : 'danger'}>
                {d.status}
              </Badge>
              {d.status === 'pending' && (
                <Button className="ros-btn--sm" variant="primary" onClick={() => void authorize(d)}>
                  {t('devices.authorize')}
                </Button>
              )}
              {d.status === 'authorized' && (
                <Button className="ros-btn--sm ros-btn--danger" onClick={() => void revoke(d)}>
                  {t('devices.revoke')}
                </Button>
              )}
              <Button
                className="ros-btn--sm"
                aria-label={`${t('app.edit')} ${d.name}`}
                title={t('app.edit')}
                onClick={() => {
                  setRenaming(d);
                  setRenameValue(d.name);
                }}
              >
                ✎
              </Button>
              <Button
                className="ros-btn--sm"
                aria-label={`${t('devices.rotate')} ${d.name}`}
                title={t('devices.rotate')}
                onClick={() => setRotating(d)}
              >
                ↻
              </Button>
              <Button
                className="ros-btn--sm ros-btn--danger"
                aria-label={`${t('app.delete')} ${d.name}`}
                title={t('app.delete')}
                onClick={() => setDeleting(d)}
              >
                🗑
              </Button>
            </div>
          </div>
        ))}
        {devices.length === 0 && <div style={{ color: 'var(--ros-text-muted)' }}>—</div>}
      </Card>

      <Dialog open={open} onClose={() => setOpen(false)} title={t('devices.registered')}>
        <Field label={t('devices.name')}>
          <Input value={name} onChange={(e) => setName(e.target.value)} placeholder="POS-3" />
        </Field>
        <Field label={t('devices.type')}>
          <Select value={appType} onChange={(e) => setAppType(e.target.value as (typeof APP_TYPES)[number])}>
            {APP_TYPES.map((tp) => (
              <option key={tp} value={tp}>{tp}</option>
            ))}
          </Select>
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={busy || !name.trim()} onClick={() => void register()}>
          {t('app.create')}
        </Button>
      </Dialog>

      <Dialog open={Boolean(issued)} onClose={() => setIssued(null)} title={t('devices.registered')}>
        <p style={{ color: 'var(--ros-warning)', fontSize: 13 }}>{t('devices.registered')}</p>
        <Field label="device_id">
          <Input readOnly value={issued?.device_id ?? ''} />
        </Field>
        <Field label="device_token">
          <Input readOnly value={issued?.device_token ?? ''} />
        </Field>
        <Button
          className="ros-btn--sm"
          onClick={() => {
            if (issued) void navigator.clipboard?.writeText(`${issued.device_id}\n${issued.device_token}`);
          }}
          style={{ marginBottom: 8 }}
        >
          ⧉ {t('app.copy')}
        </Button>
        <Button variant="primary" style={{ width: '100%' }} onClick={() => setIssued(null)}>
          {t('app.confirm')}
        </Button>
      </Dialog>

      <Dialog open={Boolean(renaming)} onClose={() => setRenaming(null)} title={t('app.edit')}>
        <Field label={t('devices.name')}>
          <Input value={renameValue} onChange={(e) => setRenameValue(e.target.value)} />
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={busy || !renameValue.trim()} onClick={() => void rename()}>
          {t('app.save')}
        </Button>
      </Dialog>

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

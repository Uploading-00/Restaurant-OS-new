/**
 * Restaurant settings (system.configuration) and — Phase 9 — the operational
 * side of the system: backup schedule, retention, extra destinations, verified
 * restore drills, PITR readiness and live server metrics.
 *
 * The screen is the configuration form plus a stack of cards; each card lives
 * in `./settings/` with the state it owns.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import { setLanguage, type Language } from '@ros/i18n';
import {
  Button,
  Card,
  ErrorState,
  Field,
  Input,
  LanguageSwitcher,
  Select,
  useToast,
} from '@ros/ui';
import { BackupCard } from './settings/backup/BackupCard';
import { PrintQueueCard } from './settings/PrintQueueCard';
import { SystemStatusCard } from './settings/SystemStatusCard';
import { WarehouseCard } from './settings/WarehouseCard';
import type { Settings } from '@ros/types';

export function SettingsScreen({ onChanged }: { onChanged: () => void }) {
  const { t, i18n } = useTranslation();
  const toast = useToast();
  const [form, setForm] = useState<Settings | null>(null);
  const [busy, setBusy] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      // Real persisted settings, not a placeholder form.
      const settings = await api.get<Settings>('/system/settings');
      setForm(settings);
      setLoadError(null);
    } catch (e) {
      // A blank screen tells the operator nothing: keep the error visible.
      setLoadError(e instanceof ApiClientError ? e.message : t('errors.network'));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const save = async () => {
    if (!form) return;
    setBusy(true);
    try {
      const saved = await api.put<Settings>('/system/settings', form);
      setForm(saved);
      toast(t('app.save') + ' ✓', 'success');
      onChanged();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  if (!form) {
    return loadError ? (
      <div style={{ maxWidth: 720 }}>
        <ErrorState message={loadError} onRetry={() => void load()} retryLabel={t('app.retry')} />
      </div>
    ) : null;
  }

  return (
    <div style={{ maxWidth: 720 }}>
      <h2 style={{ marginTop: 0 }}>{t('nav.settings')}</h2>
      <Card>
        <Field label={t('settings.language')}>
          <LanguageSwitcher
            value={i18n.language}
            onChange={(lang: Language) => {
              setLanguage(i18n, lang);
              onChanged();
            }}
          />
        </Field>
        <Field label={t('settings.restaurantName')}>
          <Input
            value={form.restaurant_name}
            onChange={(e) => setForm({ ...form, restaurant_name: e.target.value })}
          />
        </Field>
        <Field label={t('settings.legalName')}>
          <Input
            value={form.legal_name ?? ''}
            onChange={(e) => setForm({ ...form, legal_name: e.target.value || null })}
          />
        </Field>
        <Field label={t('settings.address')}>
          <Input
            value={form.address ?? ''}
            onChange={(e) => setForm({ ...form, address: e.target.value || null })}
          />
        </Field>
        <Field label={t('settings.phone')}>
          <Input
            type="tel"
            value={form.phone ?? ''}
            onChange={(e) => setForm({ ...form, phone: e.target.value || null })}
          />
        </Field>
        <Field label={t('settings.email')}>
          <Input
            type="email"
            value={form.email ?? ''}
            onChange={(e) => setForm({ ...form, email: e.target.value || null })}
          />
        </Field>
        <Field label={t('settings.baseCurrency')}>
          <Select
            value={form.base_currency_code}
            onChange={(e) => setForm({ ...form, base_currency_code: e.target.value })}
          >
            {['SAR', 'AED', 'EGP', 'MAD', 'DZD', 'TND', 'KWD', 'QAR', 'EUR', 'USD'].map((c) => (
              <option key={c} value={c}>
                {c}
              </option>
            ))}
          </Select>
        </Field>
        <Field label={t('settings.timezone')}>
          <Input value={form.timezone} onChange={(e) => setForm({ ...form, timezone: e.target.value })} />
        </Field>
        <Field label={t('settings.taxRate')}>
          <Input
            inputMode="decimal"
            value={form.tax_rate}
            onChange={(e) => setForm({ ...form, tax_rate: e.target.value })}
          />
        </Field>
        <Field label={t('settings.pricesIncludeTax')}>
          <Select
            value={form.tax_inclusive ? 'yes' : 'no'}
            onChange={(e) => setForm({ ...form, tax_inclusive: e.target.value === 'yes' })}
          >
            <option value="no">{t('settings.exclusive')}</option>
            <option value="yes">{t('settings.inclusive')}</option>
          </Select>
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={busy} onClick={() => void save()}>
          {t('app.save')}
        </Button>
        <p style={{ color: 'var(--ros-text-muted)', fontSize: 12, marginTop: 12 }}>
          {t('settings.phaseNote')}
        </p>
      </Card>

      <div style={{ marginTop: 16 }}>
        <BackupCard />
      </div>
      <div style={{ marginTop: 16 }}>
        <SystemStatusCard />
      </div>
      <div style={{ marginTop: 16 }}>
        <PrintQueueCard />
      </div>
      <div style={{ marginTop: 16 }}>
        <WarehouseCard />
      </div>
    </div>
  );
}

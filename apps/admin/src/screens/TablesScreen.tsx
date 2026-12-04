/**
 * Tables & sections administration (system.configuration).
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { TableSection, TableRow } from '@ros/types';
import { Badge, Button, Card, Dialog, Field, Input, Select, useToast } from '@ros/ui';

export function TablesScreen() {
  const { t } = useTranslation();
  const toast = useToast();
  const [sections, setSections] = useState<TableSection[]>([]);
  const [tables, setTables] = useState<TableRow[]>([]);
  const [secOpen, setSecOpen] = useState(false);
  const [tableOpen, setTableOpen] = useState(false);
  const [secName, setSecName] = useState('');
  const [form, setForm] = useState({ name: '', seats: '4', section_id: '' });
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const [s, tb] = await Promise.all([
        api.get<{ items: TableSection[] }>('/table-sections'),
        api.get<{ items: TableRow[] }>('/tables'),
      ]);
      setSections(s.items);
      setTables(tb.items);
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const guard = (e: unknown) => (e instanceof ApiClientError ? e.message : t('errors.network'));

  const createSection = async () => {
    setBusy(true);
    try {
      await api.post('/table-sections', { name: secName });
      setSecOpen(false);
      setSecName('');
      await load();
      toast(t('app.save') + ' ✓', 'success');
    } catch (e) {
      toast(guard(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const createTable = async () => {
    setBusy(true);
    try {
      await api.post('/tables', {
        name: form.name,
        seats: Number(form.seats),
        section_id: form.section_id || undefined,
      });
      setTableOpen(false);
      setForm({ name: '', seats: '4', section_id: '' });
      await load();
      toast(t('app.save') + ' ✓', 'success');
    } catch (e) {
      toast(guard(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const changeStatus = async (table: TableRow, status: string) => {
    try {
      await api.post(`/tables/${table.id}/status`, { status, reason: 'admin action' });
      await load();
    } catch (e) {
      toast(guard(e), 'error');
    }
  };

  return (
    <div>
      <h2 style={{ marginTop: 0 }}>{t('nav.tables')}</h2>

      <Card
        title={t('tables.sections')}
        actions={
          <Button className="ros-btn--sm" onClick={() => setSecOpen(true)}>
            + {t('app.create')}
          </Button>
        }
      >
        <div className="ros-row" style={{ flexWrap: 'wrap' }}>
          {sections.map((s) => (
            <span key={s.id} className="ros-badge" style={{ marginInlineEnd: 6 }}>{s.name}</span>
          ))}
          {sections.length === 0 && <span style={{ color: 'var(--ros-text-muted)' }}>—</span>}
        </div>
      </Card>

      <Card
        title={t('nav.tables')}
        style={{ marginTop: 14 }}
        actions={
          <Button className="ros-btn--sm" variant="primary" onClick={() => setTableOpen(true)}>
            + {t('app.create')}
          </Button>
        }
      >
        <div className="ros-grid" style={{ gridTemplateColumns: 'repeat(auto-fill, minmax(160px, 1fr))' }}>
          {tables.map((tb) => (
            <div key={tb.id} className="ros-card" style={{ padding: 12 }}>
              <div className="ros-row ros-row--spread">
                <strong>{tb.name}</strong>
                <Badge tone={tb.status === 'available' ? 'success' : tb.status === 'occupied' ? 'primary' : 'warning'}>
                  {t(`tables.${tb.status}`)}
                </Badge>
              </div>
              <div style={{ fontSize: 12, color: 'var(--ros-text-muted)', margin: '6px 0' }}>
                {tb.seats} {t('tables.seats')} · {sections.find((s) => s.id === tb.section_id)?.name ?? '—'}
              </div>
              <Select value="" onChange={(e) => e.target.value && void changeStatus(tb, e.target.value)} style={{ fontSize: 12 }}>
                <option value="">{t('app.edit')}…</option>
                <option value="available">{t('tables.available')}</option>
                <option value="reserved">{t('tables.reserved')}</option>
                <option value="out_of_service">{t('tables.out_of_service')}</option>
              </Select>
            </div>
          ))}
        </div>
      </Card>

      <Dialog open={secOpen} onClose={() => setSecOpen(false)} title={t('app.create')}>
        <Field label={t('tables.sectionName')}>
          <Input value={secName} onChange={(e) => setSecName(e.target.value)} />
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={busy || !secName.trim()} onClick={() => void createSection()}>
          {t('app.create')}
        </Button>
      </Dialog>

      <Dialog open={tableOpen} onClose={() => setTableOpen(false)} title={t('app.create')}>
        <Field label={t('tables.tableName')}>
          <Input value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} placeholder="ط5" />
        </Field>
        <Field label={t('tables.seats')}>
          <Input type="number" min={1} value={form.seats} onChange={(e) => setForm({ ...form, seats: e.target.value })} />
        </Field>
        <Field label="Section">
          <Select value={form.section_id} onChange={(e) => setForm({ ...form, section_id: e.target.value })}>
            <option value="">—</option>
            {sections.map((s) => (
              <option key={s.id} value={s.id}>{s.name}</option>
            ))}
          </Select>
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={busy || !form.name.trim()} onClick={() => void createTable()}>
          {t('app.create')}
        </Button>
      </Dialog>
    </div>
  );
}

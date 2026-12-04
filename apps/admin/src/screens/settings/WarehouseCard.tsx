/**
 * Warehouses (migration 0012): the physical stores stock is tracked in.
 * `MAIN` is the single default; new warehouses are created here with
 * `inventory.manage` (the server enforces the permission and the unique code).
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Plus, Warehouse as WarehouseIcon } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import type { Warehouse } from '@ros/types';
import { Badge, Button, Card, Input, useToast } from '@ros/ui';

export function WarehouseCard() {
  const { t } = useTranslation();
  const toast = useToast();
  const [rows, setRows] = useState<Warehouse[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [code, setCode] = useState('');
  const [name, setName] = useState('');
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const data = await api.get<{ items: Warehouse[] }>('/warehouses');
      setRows(data.items);
      setError(null);
    } catch (e) {
      setError(e instanceof ApiClientError ? e.message : t('errors.network'));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const add = async () => {
    setBusy(true);
    try {
      await api.post<Warehouse>('/warehouses', { code: code.trim(), name: name.trim() });
      setCode('');
      setName('');
      toast(t('warehouses.added'), 'success');
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card title={t('warehouses.title')} className="ros-anim-in">
      {error ? (
        <p className="ros-muted" style={{ fontSize: 12.5 }}>
          {error}
        </p>
      ) : !rows ? null : rows.length === 0 ? (
        <p className="ros-muted" style={{ fontSize: 12.5 }}>
          {t('warehouses.empty')}
        </p>
      ) : (
        rows.map((w) => (
          <div
            key={w.id}
            className="ros-row ros-row--spread"
            style={{ padding: '7px 0', borderBottom: '1px solid var(--ros-border)', fontSize: 12.5, gap: 8 }}
          >
            <span style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              <WarehouseIcon size={14} />
              {w.code} · {w.name}
              {w.is_default && ` · ${t('warehouses.defaultWarehouse')}`}
            </span>
            <Badge>
              {w.item_count} {t('warehouses.items')}
            </Badge>
          </div>
        ))
      )}
      <div style={{ display: 'grid', gridTemplateColumns: '1fr 2fr auto', gap: 8, marginTop: 12 }}>
        <Input placeholder={t('warehouses.code')} value={code} onChange={(e) => setCode(e.target.value)} />
        <Input placeholder={t('warehouses.name')} value={name} onChange={(e) => setName(e.target.value)} />
        <Button
          variant="primary"
          disabled={busy || !code.trim() || !name.trim()}
          onClick={() => void add()}
        >
          <Plus size={14} /> {t('warehouses.add')}
        </Button>
      </div>
      <p className="ros-muted" style={{ fontSize: 12, marginTop: 8 }}>
        {t('warehouses.subtitle')}
      </p>
    </Card>
  );
}

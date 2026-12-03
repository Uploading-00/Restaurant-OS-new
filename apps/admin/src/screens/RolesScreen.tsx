/**
 * Roles & permissions matrix (roles.view / roles.manage).
 * Roles remain configurable — seeded ones cannot be renamed or deleted.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import { Badge, Button, Card, Dialog, Field, Input, useToast } from '@ros/ui';

interface Role {
  id: string;
  name: string;
  description: string | null;
  is_system: boolean;
  permissions: string[];
}

interface Permission {
  id: string;
  code: string;
  module: string;
  action: string;
}

export function RolesScreen({ onChanged }: { onChanged: () => void }) {
  const { t } = useTranslation();
  const toast = useToast();
  const [roles, setRoles] = useState<Role[]>([]);
  const [permissions, setPermissions] = useState<Permission[]>([]);
  const [selected, setSelected] = useState<Role | null>(null);
  const [draft, setDraft] = useState<Set<string>>(new Set());
  const [createOpen, setCreateOpen] = useState(false);
  const [newRole, setNewRole] = useState({ name: '', description: '' });

  // Read the selection through a ref: `selected` captured by the useCallback
  // closure was frozen at null, so saving a role's permissions never
  // refreshed the selected role or its draft.
  const selectedRef = useRef(selected);
  selectedRef.current = selected;

  const load = useCallback(async () => {
    try {
      const [r, p] = await Promise.all([
        api.get<{ items: Role[] }>('/roles'),
        api.get<{ items: Permission[] }>('/permissions'),
      ]);
      setRoles(r.items);
      setPermissions(p.items);
      const current = selectedRef.current;
      if (current) {
        const fresh = r.items.find((x) => x.id === current.id);
        if (fresh) {
          setSelected(fresh);
          setDraft(new Set(fresh.permissions));
        }
      }
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    }
  }, [t, toast]);

  useEffect(() => {
    void load();
  }, [load]);

  const byModule = permissions.reduce<Record<string, Permission[]>>((acc, p) => {
    (acc[p.module] ||= []).push(p);
    return acc;
  }, {});

  const toggle = (code: string) => {
    const next = new Set(draft);
    if (next.has(code)) next.delete(code);
    else next.add(code);
    setDraft(next);
  };

  const save = async () => {
    if (!selected) return;
    try {
      await api.patch(`/roles/${selected.id}`, { permission_codes: [...draft] });
      toast(t('roles.saved'), 'success');
      await load();
      onChanged();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    }
  };

  const create = async () => {
    try {
      await api.post('/roles', newRole);
      setCreateOpen(false);
      setNewRole({ name: '', description: '' });
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    }
  };

  return (
    <div style={{ display: 'grid', gridTemplateColumns: '260px 1fr', gap: 14 }}>
      <Card title={t('nav.roles')}>
        {roles.map((r) => (
          <button
            key={r.id}
            className={`ros-btn ros-btn--sm ${selected?.id === r.id ? 'ros-btn--primary' : ''}`}
            style={{ width: '100%', marginBottom: 6, justifyContent: 'space-between' }}
            onClick={() => {
              setSelected(r);
              setDraft(new Set(r.permissions));
            }}
          >
            <span>{r.name}</span>
            {r.is_system && <Badge>{t('roles.system')}</Badge>}
          </button>
        ))}
        <Button className="ros-btn--sm" style={{ width: '100%', marginTop: 8 }} onClick={() => setCreateOpen(true)}>
          + {t('app.create')}
        </Button>
      </Card>

      <Card
        title={selected ? `${t('roles.permissions')} — ${selected.name}` : t('roles.permissions')}
        actions={
          selected && (
            <Button variant="primary" className="ros-btn--sm" onClick={() => void save()}>
              {t('app.save')}
            </Button>
          )
        }
      >
        {!selected && <div style={{ color: 'var(--ros-text-muted)' }}>← {t('roles.name')}</div>}
        {selected &&
          Object.entries(byModule).map(([module, perms]) => (
            <div key={module} style={{ marginBottom: 14 }}>
              <div style={{ color: 'var(--ros-text-muted)', fontSize: 12, marginBottom: 6 }}>{module}</div>
              <div className="ros-grid" style={{ gridTemplateColumns: 'repeat(auto-fill, minmax(190px, 1fr))' }}>
                {perms.map((p) => (
                  <label key={p.id} className="ros-row" style={{ fontSize: 13 }}>
                    <input type="checkbox" checked={draft.has(p.code)} onChange={() => toggle(p.code)} />
                    <span>{p.code}</span>
                  </label>
                ))}
              </div>
            </div>
          ))}
      </Card>

      <Dialog open={createOpen} onClose={() => setCreateOpen(false)} title={t('app.create')}>
        <Field label={t('roles.name')}>
          <Input value={newRole.name} onChange={(e) => setNewRole({ ...newRole, name: e.target.value })} />
        </Field>
        <Field label="Description">
          <Input value={newRole.description} onChange={(e) => setNewRole({ ...newRole, description: e.target.value })} />
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={!newRole.name.trim()} onClick={() => void create()}>
          {t('app.create')}
        </Button>
      </Dialog>
    </div>
  );
}

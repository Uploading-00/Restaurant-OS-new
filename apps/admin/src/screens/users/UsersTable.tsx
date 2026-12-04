/** The users list: one row per account with its row actions. */
import { useTranslation } from 'react-i18next';
import type { User } from '@ros/types';
import { Badge, Button, Card, DataTable } from '@ros/ui';
import { isActive, roleNames } from './format';

export function UsersTable({
  users,
  canManage,
  onEdit,
  onOverrides,
  onRevoke,
  onToggle,
  onDelete,
}: {
  users: User[];
  canManage: boolean;
  onEdit: (user: User) => void;
  onOverrides: (user: User) => void;
  onRevoke: (user: User) => void;
  onToggle: (user: User) => void;
  onDelete: (user: User) => void;
}) {
  const { t } = useTranslation();

  return (
    <Card>
      <DataTable
        rows={users}
        rowKey={(u) => u.id}
        columns={[
          { key: 'username', header: t('users.username'), render: (u) => <strong>{u.username}</strong> },
          { key: 'name', header: t('users.fullName'), render: (u) => u.full_name ?? '—' },
          { key: 'roles', header: t('users.roles'), render: (u) => roleNames(u) },
          {
            key: 'active',
            header: t('users.active'),
            render: (u) =>
              isActive(u) ? <Badge tone="success">✓</Badge> : <Badge tone="danger">✕</Badge>,
          },
          {
            key: 'actions',
            header: '',
            render: (u) => (
              <div className="ros-row">
                <Button className="ros-btn--sm" onClick={() => onEdit(u)}>
                  {t('app.edit')}
                </Button>
                {canManage && (
                  <Button
                    className="ros-btn--sm"
                    aria-label={`${t('overrides.title', { name: u.username })}`}
                    title={t('overrides.title', { name: u.username })}
                    onClick={() => onOverrides(u)}
                  >
                    🔐
                  </Button>
                )}
                <Button
                  className="ros-btn--sm"
                  aria-label={`${t('users.sessionsRevoked')} ${u.username}`}
                  title={t('users.sessionsRevoked')}
                  onClick={() => onRevoke(u)}
                >
                  ⏻
                </Button>
                <Button
                  className="ros-btn--sm"
                  aria-label={`${isActive(u) ? t('employees.deactivate') : t('employees.activate')} ${u.username}`}
                  title={isActive(u) ? t('employees.deactivate') : t('employees.activate')}
                  onClick={() => onToggle(u)}
                >
                  {isActive(u) ? '⛔' : '✅'}
                </Button>
                <Button
                  className="ros-btn--sm ros-btn--danger"
                  aria-label={`${t('app.delete')} ${u.username}`}
                  title={t('app.delete')}
                  onClick={() => onDelete(u)}
                >
                  🗑
                </Button>
              </div>
            ),
          },
        ]}
      />
    </Card>
  );
}

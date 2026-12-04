/** The staff list: one row per employee with its row actions. */
import { useTranslation } from 'react-i18next';
import { Pencil, Power, Trash2 } from 'lucide-react';
import type { Employee } from '@ros/types';
import { Badge, Button, Card, DataTable, EmptyState } from '@ros/ui';

export function EmployeesTable({
  employees,
  onEdit,
  onToggle,
  onDelete,
}: {
  employees: Employee[];
  onEdit: (employee: Employee) => void;
  onToggle: (employee: Employee) => void;
  onDelete: (employee: Employee) => void;
}) {
  const { t } = useTranslation();

  if (employees.length === 0) {
    return (
      <Card>
        <EmptyState message={t('employees.empty')} />
      </Card>
    );
  }

  return (
    <Card>
      <DataTable<Employee>
        rows={employees}
        rowKey={(employee) => employee.id}
        columns={[
          {
            key: 'number',
            header: t('employees.number'),
            render: (employee) => <span className="ros-num">{employee.employee_number}</span>,
          },
          {
            key: 'name',
            header: t('employees.fullName'),
            render: (employee) => <b>{employee.full_name}</b>,
          },
          {
            key: 'position',
            header: t('employees.position'),
            render: (employee) => employee.position ?? '—',
          },
          {
            key: 'phone',
            header: t('employees.phone'),
            render: (employee) => <span className="ros-num">{employee.phone ?? '—'}</span>,
          },
          {
            key: 'account',
            header: t('employees.account'),
            render: (employee) => employee.username ?? t('employees.noAccount'),
          },
          {
            key: 'status',
            header: t('employees.status'),
            render: (employee) => (
              <Badge tone={employee.is_active ? 'success' : 'danger'}>
                {employee.is_active ? t('employees.active') : t('employees.inactive')}
              </Badge>
            ),
          },
          {
            key: 'actions',
            header: '',
            render: (employee) => {
              const toggleLabel = employee.is_active
                ? t('employees.deactivate')
                : t('employees.activate');
              return (
                <div className="ros-row" style={{ gap: 6, justifyContent: 'flex-end' }}>
                  <Button
                    size="sm"
                    aria-label={`${t('employees.edit')} ${employee.full_name}`}
                    title={t('employees.edit')}
                    onClick={() => onEdit(employee)}
                  >
                    <Pencil size={13} />
                  </Button>
                  <Button
                    size="sm"
                    aria-label={`${toggleLabel} ${employee.full_name}`}
                    title={toggleLabel}
                    onClick={() => onToggle(employee)}
                  >
                    <Power size={13} />
                  </Button>
                  <Button
                    size="sm"
                    variant="danger"
                    aria-label={`${t('employees.delete')} ${employee.full_name}`}
                    title={t('employees.delete')}
                    onClick={() => onDelete(employee)}
                  >
                    <Trash2 size={13} />
                  </Button>
                </div>
              );
            },
          },
        ]}
      />
    </Card>
  );
}

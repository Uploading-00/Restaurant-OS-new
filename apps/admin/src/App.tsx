/**
 * Administration application (spec 3.1-D): analytics overview, users,
 * roles & permissions, catalog, orders, tables, devices, audit logs and
 * settings — presented in the "Showake" dashboard shell (rounded sidebar,
 * topbar, light/dark themes, RTL-mirrored). All operations are
 * permission-gated server-side; the UI merely mirrors what the server allows.
 */
import { useCallback, useEffect, useState, type ComponentType } from 'react';
import { useTranslation } from 'react-i18next';
import {
  BadgeDollarSign,
  BarChart3,
  BookOpen,
  Boxes,
  ChefHat,
  Clock,
  Grid3X3,
  IdCard,
  LayoutDashboard,
  MonitorSmartphone,
  Package,
  PlusCircle,
  ScrollText,
  Settings as SettingsIcon,
  ShieldCheck,
  ShoppingCart,
  Table2,
  Tags,
  Truck,
  UserRoundPlus,
  Users as UsersIcon,
} from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import type { SessionInfo } from '@ros/types';
import {
  DashboardShell,
  ErrorBoundary,
  ForcedPasswordChange,
  ThemeProvider,
  ToasterProvider,
  useToast,
  type ShellSection,
} from '@ros/ui';
import { LoginScreen } from './screens/LoginScreen';
import { InvoicesScreen } from './screens/InvoicesScreen';
import { OverviewScreen } from './screens/OverviewScreen';
import { AnalyticsScreen } from './screens/AnalyticsScreen';
import { OrdersScreen } from './screens/OrdersScreen';
import { CustomersScreen } from './screens/CustomersScreen';
import { EmployeesScreen } from './screens/EmployeesScreen';
import { ShiftsScreen } from './screens/ShiftsScreen';
import { UsersScreen } from './screens/UsersScreen';
import { RolesScreen } from './screens/RolesScreen';
import { CatalogScreen } from './screens/CatalogScreen';
import { TablesScreen } from './screens/TablesScreen';
import { DevicesScreen } from './screens/DevicesScreen';
import { AuditScreen } from './screens/AuditScreen';
import { SettingsScreen } from './screens/SettingsScreen';
import { InventoryScreen } from './screens/InventoryScreen';
import { PurchasingScreen } from './screens/PurchasingScreen';
import { FinReportsScreen } from './screens/FinReportsScreen';
import { ReportsScreen } from './screens/ReportsScreen';
import { LedgerScreen } from './screens/LedgerScreen';

type Route =
  | 'overview'
  | 'analytics'
  | 'catalog'
  | 'catalog:categories'
  | 'catalog:add'
  | 'orders'
  | 'invoices'
  | 'customers'
  | 'employees'
  | 'shifts'
  | 'inventory'
  | 'purchasing'
  | 'finreports'
  | 'reports'
  | 'ledger'
  | 'users'
  | 'roles'
  | 'tables'
  | 'devices'
  | 'audit'
  | 'settings';

const icon = (I: ComponentType<{ size?: number | string }>, size = 17) => <I size={size} />;

/** The hash is the router: deep links and back/forward keep working. */
function routeFromHash(): Route {
  const raw = window.location.hash.replace(/^#\/?/, '');
  return (raw || 'overview') as Route;
}

function AdminInner() {
  const { t } = useTranslation();
  const toast = useToast();
  const [session, setSession] = useState<SessionInfo | null>(null);
  const [route, setRoute] = useState<Route>(routeFromHash);
  const [ready, setReady] = useState(false);
  const [wsConnected, setWsConnected] = useState(true);
  const [changingPw, setChangingPw] = useState(false);
  const [pwError, setPwError] = useState<string | null>(null);

  useEffect(() => {
    const onHash = () => setRoute(routeFromHash());
    window.addEventListener('hashchange', onHash);
    return () => window.removeEventListener('hashchange', onHash);
  }, []);

  useEffect(
    () =>
      api.onAuthLost(() => {
        setSession(null);
        toast(t('login.sessionExpired'), 'error');
      }),
    [t, toast],
  );

  useEffect(() => {
    (async () => {
      if (api.restore() && api.serverUrl) {
        try {
          setSession(await api.session());
        } catch {
          api.clearSession();
        }
      }
      setReady(true);
    })();
  }, []);

  // Realtime status for the shell's live dot — hardcoded "connected" lied
  // while offline. Admin screens reload their own data on navigation; the
  // socket here reports reachability (and enables future live sections).
  useEffect(() => {
    if (!session) return;
    const unsubscribe = api.connectWs(
      () => undefined,
      (connected) => setWsConnected(connected),
    );
    return () => {
      unsubscribe();
      api.disconnectWs();
    };
  }, [session]);

  const refreshSession = useCallback(async () => {
    try {
      setSession(await api.session());
    } catch {
      /* session refresh is best-effort */
    }
  }, []);

  if (!ready) {
    // Restoring a stored session: render nothing rather than flashing the
    // login screen for users who are already signed in.
    return null;
  }

  if (!session) {
    return (
      <LoginScreen
        onLoggedIn={async () => {
          const info = await api.session();
          setSession(info);
          toast(`${t('login.title')} ✓`, 'success');
        }}
        healthCheck={async (url) => {
          const health = await api.probeServer(url);
          // Persist only a proven-good address — a failed check must not
          // overwrite the stored server.
          if (health) api.setServerUrl(url);
          return health;
        }}
      />
    );
  }

  // The server refuses business work until this account sets a new password.
  if (session.user.must_change_password) {
    return (
      <ForcedPasswordChange
        title={t('pw.forcedTitle')}
        labels={{
          note: t('pw.forcedNote'),
          current: t('pw.current'),
          next: t('pw.next'),
          confirm: t('pw.confirm'),
          mismatch: t('pw.mismatch'),
          submit: t('app.save'),
        }}
        busy={changingPw}
        error={pwError}
        onSubmit={async (currentPassword, newPassword) => {
          setChangingPw(true);
          setPwError(null);
          try {
            await api.changePassword(currentPassword, newPassword);
            setSession(await api.session());
            toast(t('pw.changed'), 'success');
          } catch (e) {
            setPwError(e instanceof ApiClientError ? e.message : t('errors.network'));
          } finally {
            setChangingPw(false);
          }
        }}
      />
    );
  }

  const perms = new Set(session.permissions);
  const can = (p: string) => perms.has(p);
  const hasReports = can('reports.view');

  const sections: ShellSection[] = [
    {
      items: [
        ...(hasReports ? [{ to: 'overview', label: t('dash.overview'), icon: icon(LayoutDashboard) }] : []),
        ...(hasReports ? [{ to: 'analytics', label: t('dash.analytics'), icon: icon(BarChart3) }] : []),
        {
          to: 'catalog',
          label: t('nav.products'),
          icon: icon(Package),
          children: [
            { to: 'catalog', label: t('dash.allItems'), icon: icon(ShoppingCart, 15) },
            { to: 'catalog:categories', label: t('nav.categories'), icon: icon(Tags, 15) },
            { to: 'catalog:add', label: t('dash.addProduct'), icon: icon(PlusCircle, 15) },
          ],
        },
        ...(can('orders.view') ? [{ to: 'orders', label: t('dash.orders'), icon: icon(ShoppingCart) }] : []),
        ...(can('payments.view') ? [{ to: 'invoices', label: t('invoices.title'), icon: icon(ScrollText) }] : []),
        ...(can('inventory.view') ? [{ to: 'inventory', label: t('inventory.title'), icon: icon(Boxes) }] : []),
        ...(can('purchasing.view') ? [{ to: 'purchasing', label: t('purchasing.title'), icon: icon(Truck) }] : []),
        ...(can('reports.view') ? [{ to: 'finreports', label: t('finrep.title'), icon: icon(BadgeDollarSign) }] : []),
        ...(can('reports.view') ? [{ to: 'reports', label: t('reportsCenter.title'), icon: icon(Table2) }] : []),
        ...(can('ledger.view') ? [{ to: 'ledger', label: t('ledger.title'), icon: icon(BookOpen) }] : []),
        ...(can('customers.view') ? [{ to: 'customers', label: t('customers.title'), icon: icon(UserRoundPlus) }] : []),
        ...(can('shifts.view') ? [{ to: 'shifts', label: t('shifts.title'), icon: icon(Clock) }] : []),
      ],
    },
    {
      title: 'Admin',
      items: [
        ...(can('users.view') ? [{ to: 'users', label: t('nav.users'), icon: icon(UsersIcon) }] : []),
        ...(can('employees.view') ? [{ to: 'employees', label: t('employees.title'), icon: icon(IdCard) }] : []),
        ...(can('roles.view') ? [{ to: 'roles', label: t('nav.roles'), icon: icon(ShieldCheck) }] : []),
        ...(can('orders.view') ? [{ to: 'tables', label: t('nav.tables'), icon: icon(Grid3X3) }] : []),
        ...(can('devices.view') ? [{ to: 'devices', label: t('nav.devices'), icon: icon(MonitorSmartphone) }] : []),
        ...(can('system.logs') ? [{ to: 'audit', label: t('nav.audit'), icon: icon(ScrollText) }] : []),
        ...(can('system.configuration') ? [{ to: 'settings', label: t('nav.settings'), icon: icon(SettingsIcon) }] : []),
      ],
    },
  ];

  // Default to the first visible route.
  const activePath = sections.some((s) => s.items.some((i) => i.to === route || i.children?.some((c) => c.to === route)))
    ? route
    : sections[0].items[0]?.to ?? 'overview';

  const navigate = (to: string) => {
    window.location.hash = to;
    setRoute(to as Route);
  };

  return (
    <DashboardShell
      brand="Showake"
      brandSub={t('shell.admin')}
      emblem={<ChefHat size={19} />}
      sections={sections}
      activePath={activePath}
      onNavigate={navigate}
      greeting={t('shell.greeting')}
      userName={session.user.username}
      searchPlaceholder={t('shell.search')}
      connected={wsConnected}
      logoutLabel={t('nav.logout')}
      onLogout={async () => {
        try {
          await api.logout();
        } finally {
          setSession(null);
          window.location.hash = '';
        }
      }}
    >
      {activePath === 'overview' && <OverviewScreen />}
      {activePath === 'analytics' && <AnalyticsScreen />}
      {activePath === 'catalog' && <CatalogScreen initialView="items" />}
      {activePath === 'catalog:categories' && <CatalogScreen initialView="categories" />}
      {activePath === 'catalog:add' && <CatalogScreen initialView="add" />}
      {activePath === 'orders' && <OrdersScreen />}
      {activePath === 'invoices' && <InvoicesScreen canRefund={can('orders.refund')} />}
      {activePath === 'inventory' && <InventoryScreen />}
      {activePath === 'purchasing' && <PurchasingScreen />}
      {activePath === 'finreports' && <FinReportsScreen />}
      {activePath === 'reports' && <ReportsScreen />}
      {activePath === 'ledger' && (
        <LedgerScreen canPost={can('ledger.post')} canClose={can('ledger.close')} />
      )}
      {activePath === 'customers' && <CustomersScreen />}
      {activePath === 'employees' && <EmployeesScreen canManageUsers={can('users.view')} />}
      {activePath === 'shifts' && <ShiftsScreen />}
      {activePath === 'users' && <UsersScreen onChanged={refreshSession} canManage={can('users.manage')} />}
      {activePath === 'roles' && <RolesScreen onChanged={refreshSession} />}
      {activePath === 'tables' && <TablesScreen />}
      {activePath === 'devices' && <DevicesScreen />}
      {activePath === 'audit' && <AuditScreen />}
      {activePath === 'settings' && <SettingsScreen onChanged={refreshSession} />}
    </DashboardShell>
  );
}

export default function App() {
  return (
    <ErrorBoundary>
      <ThemeProvider>
        <ToasterProvider>
          <AdminInner />
        </ToasterProvider>
      </ThemeProvider>
    </ErrorBoundary>
  );
}

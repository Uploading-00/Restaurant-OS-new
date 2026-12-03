/** Dashboard shell: sidebar, topbar, language switcher, clock. */
import React, { useEffect, useId, useRef, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { ChevronDown, LogOut, PanelLeftClose, PanelLeftOpen, Search } from 'lucide-react';
import { ThemeToggle } from './theme';

// ---------------------------------------------------------------------------
// Dashboard shell — rounded sidebar + topbar (Showake layout, RTL-mirrored
// automatically by flex + logical properties).
// ---------------------------------------------------------------------------

export interface ShellItem {
  to: string;
  label: string;
  icon?: React.ReactNode;
  children?: { to: string; label: string; icon?: React.ReactNode }[];
}

export interface ShellSection {
  title?: string;
  items: ShellItem[];
}

export function SidebarLink({ item, activePath, onNavigate, collapsed }: {
  item: ShellItem;
  activePath: string;
  onNavigate: (to: string) => void;
  collapsed: boolean;
}) {
  const [open, setOpen] = useState(false);
  const pillId = `ros-nav-pill-${useId().replace(/:/g, '')}`;
  const hasChildren = !!item.children?.length;
  const expanded = open && hasChildren && !collapsed;
  const isActiveParent = activePath === item.to || (!!hasChildren && !!item.children?.some((c) => c.to === activePath));

  useEffect(() => {
    if (hasChildren && item.children?.some((c) => c.to === activePath)) setOpen(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activePath]);

  return (
    <>
      <a
        href={`#${item.to}`}
        className={`ros-sidebar__link ${isActiveParent ? 'ros-sidebar__link--active' : ''}`}
        onClick={(e) => {
          e.preventDefault();
          if (hasChildren && !collapsed) {
            setOpen((o) => !o);
          }
          onNavigate(item.children ? item.children[0].to : item.to);
        }}
        title={collapsed ? item.label : undefined}
      >
        {isActiveParent && !expanded && (
          <motion.span layoutId={pillId} className="ros-sidebar__pill" transition={{ type: 'spring', stiffness: 420, damping: 34 }} />
        )}
        {item.icon && <span style={{ display: 'flex' }}>{item.icon}</span>}
        {!collapsed && <span>{item.label}</span>}
        {!collapsed && hasChildren && (
          <ChevronDown size={15} className={`ros-sidebar__chevron ${expanded ? 'ros-sidebar__chevron--open' : ''}`} />
        )}
      </a>
      <AnimatePresence initial={false}>
        {expanded && (
          <motion.div
            className="ros-sidebar__sub"
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: 'auto', opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.24, ease: [0.22, 1, 0.36, 1] }}
          >
            {item.children?.map((c) => (
              <a
                key={c.to}
                href={`#${c.to}`}
                className={`ros-sidebar__link ${activePath === c.to ? 'ros-sidebar__link--active' : ''}`}
                onClick={(e) => {
                  e.preventDefault();
                  onNavigate(c.to);
                }}
              >
                {c.icon && <span style={{ display: 'flex' }}>{c.icon}</span>}
                <span>{c.label}</span>
              </a>
            ))}
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}

/** Pinned bottom widget: live clock + status dot, warm atmospheric backdrop. */
export function ClockWidget({ statusLabel, tone = 'ok' }: { statusLabel?: string; tone?: 'ok' | 'warn' }) {
  const [now, setNow] = useState(new Date());
  useEffect(() => {
    const id = setInterval(() => setNow(new Date()), 20_000);
    return () => clearInterval(id);
  }, []);


  // Re-render on language change: `documentElement.lang` is not reactive.
  const locale = typeof document !== 'undefined' ? document.documentElement.lang || 'ar' : 'ar';
  const time = now.toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit', hour12: false });
  const date = now.toLocaleDateString(locale, { weekday: 'long', day: 'numeric', month: 'long' });

  return (
    <div className="ros-clock">
      <span className="ros-clock__dot" style={tone === 'warn' ? { background: 'var(--ros-danger)', boxShadow: '0 0 0 3px var(--ros-danger-soft)' } : undefined} />
      <div>
        <div className="ros-clock__time ros-num">{time}</div>
        <div className="ros-clock__meta">
          {date}
          {statusLabel ? <> · {statusLabel}</> : null}
        </div>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Language switcher — Apple-style segmented control (ar / en / fr).
// Labels are native names (proper nouns) — identical across locales.
// ---------------------------------------------------------------------------

export function LanguageSwitcher({ value, onChange }: {
  value: string;
  onChange: (lang: 'ar' | 'en' | 'fr') => void;
}) {
  const thumbId = `ros-seg-thumb-${useId().replace(/:/g, '')}`;
  const langs: { id: 'ar' | 'en' | 'fr'; label: string }[] = [
    { id: 'ar', label: 'العربية' },
    { id: 'en', label: 'English' },
    { id: 'fr', label: 'Français' },
  ];
  return (
    <div className="ros-seg" role="group" aria-label="language">
      {langs.map((l) => (
        <button
          key={l.id}
          type="button"
          className={`ros-seg__item ${value === l.id ? 'ros-seg__item--active' : ''}`}
          onClick={() => onChange(l.id)}
          aria-pressed={value === l.id}
        >
          {value === l.id && (
            <motion.span
              layoutId={thumbId}
              className="ros-seg__thumb"
              transition={{ type: 'spring', stiffness: 420, damping: 34 }}
            />
          )}
          <span style={{ position: 'relative', zIndex: 1 }}>{l.label}</span>
        </button>
      ))}
    </div>
  );
}

export function DashboardShell({ brand, brandSub, emblem, sections, activePath, onNavigate, greeting, userName, searchPlaceholder, connected, footer, logoutLabel, onLogout, children }: {
  brand: string;
  brandSub?: string;
  emblem?: React.ReactNode;
  sections: ShellSection[];
  activePath: string;
  onNavigate: (to: string) => void;
  greeting: string;
  userName: string;
  searchPlaceholder?: string;
  connected?: boolean;
  footer?: React.ReactNode;
  logoutLabel?: string;
  onLogout?: () => void;
  children: React.ReactNode;
}) {
  const [collapsed, setCollapsed] = useState(false);
  const [query, setQuery] = useState('');
  const searchRef = useRef<HTMLInputElement>(null);
  const isMac = /Mac|iPhone|iPad/.test(navigator.platform ?? '');

  // ⌘K / Ctrl+K focuses global search (Apple touch).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        searchRef.current?.focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  // The search bar filters the navigation: a real action, not dead UI.
  const q = query.trim().toLowerCase();
  const visibleSections: ShellSection[] = q
    ? sections
        .map((s) => ({
          ...s,
          items: s.items.filter(
            (item) =>
              item.label.toLowerCase().includes(q) ||
              item.children?.some((c) => c.label.toLowerCase().includes(q)),
          ),
        }))
        .filter((s) => s.items.length > 0 || (s.title ?? '').toLowerCase().includes(q))
    : sections;

  const initials = userName
    .split(/[\s._-]+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((p) => p[0]?.toUpperCase())
    .join('') || '?';

  return (
    <div className="ros-shell">
      <motion.aside
        className={`ros-sidebar ${collapsed ? 'ros-sidebar--collapsed' : ''}`}
        animate={{ width: collapsed ? 76 : 238 }}
        transition={{ type: 'spring', stiffness: 320, damping: 34 }}
        style={{ overflow: 'hidden' }}
      >
        <div className="ros-sidebar__brand">
          <div className="ros-sidebar__emblem">{emblem}</div>
          {!collapsed && (
            <div>
              <div className="ros-sidebar__brand-name">{brand}</div>
              {brandSub && <div className="ros-sidebar__brand-sub">{brandSub}</div>}
            </div>
          )}
        </div>

        <button
          className="ros-icon-btn"
          style={{ margin: '2px 10px 6px', width: 34, height: 30 }}
          onClick={() => setCollapsed((c) => !c)}
          aria-label="toggle sidebar"
        >
          {collapsed ? <PanelLeftOpen size={16} /> : <PanelLeftClose size={16} />}
        </button>

        {visibleSections.map((section, i) => (
          <React.Fragment key={i}>
            {i > 0 && <div className="ros-sidebar__divider" />}
            {section.title && !collapsed && <div className="ros-sidebar__section">{section.title}</div>}
            {section.items.map((item) => (
              <SidebarLink key={item.to} item={item} activePath={activePath} onNavigate={onNavigate} collapsed={collapsed} />
            ))}
          </React.Fragment>
        ))}
        {q && visibleSections.length === 0 && !collapsed && (
          <div style={{ color: 'var(--ros-text-muted)', fontSize: 12, padding: '8px 14px' }}>
            {query} — 0
          </div>
        )}

        <div style={{ marginTop: 'auto', paddingTop: 10, display: 'flex', flexDirection: 'column', gap: 8 }}>
          {footer}
          {!collapsed && <ClockWidget tone={connected === false ? 'warn' : 'ok'} />}
          {onLogout && (
            <a
              href="#logout"
              className="ros-sidebar__link"
              onClick={(e) => {
                e.preventDefault();
                onLogout();
              }}
              title={logoutLabel}
            >
              <LogOut size={17} />
              {!collapsed && <span>{logoutLabel}</span>}
            </a>
          )}
        </div>
      </motion.aside>

      <div className="ros-main">
        <div className="ros-topbar">
          <div className="ros-topbar__greeting">
            {greeting} <span className="ros-muted">{userName}</span>
          </div>

          <div className="ros-topbar__search">
            <span className="ros-topbar__search-icon"><Search size={15} /></span>
            <input
              ref={searchRef}
              className="ros-input"
              placeholder={searchPlaceholder}
              aria-label={searchPlaceholder}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            <span className="ros-topbar__kbd">{isMac ? '⌘K' : 'Ctrl+K'}</span>
          </div>

          <div className="ros-topbar__actions">
            <ThemeToggle />
            <div className="ros-profile">
              <span className="ros-profile__avatar">{initials}</span>
              <span className="ros-profile__name">{userName}</span>
            </div>
          </div>
        </div>

        <main className="ros-content">{children}</main>
      </div>
    </div>
  );
}

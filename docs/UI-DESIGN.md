# UI design system — "Showake" identity

The entire front end (POS + Admin console) follows one design language:
**Showake / "Dashboard V32"** aesthetics infused with Apple's Human Interface
Guidelines (clarity, deference, depth, fluid motion, generous whitespace).

Everything lives in `packages/ui` (`src/styles.css` + `src/index.tsx`) — one
source of truth consumed by both apps.

## Core principles

- **Clarity & hierarchy**: system typography stack
  (`-apple-system, SF Pro Display/Text, Inter, Segoe UI, Noto Sans Arabic`),
  tight tracking on headings, and `tabular-nums` on every metric
  (`.ros-num`) so live numbers never jitter.
- **Depth & layering**: layered surface hierarchy (`--ros-bg` →
  `--ros-bg-elevated` → `--ros-panel`) with soft borders and restrained
  shadows — no heavy drop shadows.
- **Seamless light & dark**: warm neutral light (`#F6F4F0` surfaces,
  white cards) and deep obsidian dark (`#0D0D0F / #141416 / #1C1C1E`),
  switched via `data-theme` on `<html>` (persisted in `localStorage:
  ros.theme`), with smooth 0.4 s color transitions. Warm amber/orange
  accents (`#F97316` dark, `#E0630F` light) for active states, primary
  charts and highlights.
- **Fluid motion**: framer-motion springs throughout — nav pill
  (`layoutId` sliding highlight), KPI entrance stagger, bar-chart growth,
  gauge arc sweep, dialog/toast spring pop, theme-icon rotation. All
  suppressed under `prefers-reduced-motion`.

## Layout

- **Sidebar** (238 px, rounded 24 px floating container, collapsible to
  76 px): brand emblem + name, lucide icons, sections with dividers,
  expandable sub-items (Products → All Items / Categories / Add Product),
  and a pinned bottom clock widget with live time and connection dot on a
  warm atmospheric backdrop.
- **Topbar**: greeting (localized), global search with ⌘K focus shortcut,
  theme toggle, notifications, user profile badge.
- **Overview grid**: 4 equal KPI cards → asymmetric middle
  (wide revenue bar chart + completion gauge) → bottom analytical cards
  (Sales by Category progress bars, Top Items table, recent invoices).

## RTL & i18n

- Arabic is default and RTL-first; direction follows the active language
  (`document.documentElement.dir`) and **every** rule uses CSS logical
  properties — mirroring is automatic, with no duplicate styles.
- Dictionary namespaces: `shell.*` (topbar/sidebar), `dash.*` (analytics),
  plus existing app namespaces. fr/languages fall back to English.

## Component inventory (packages/ui)

Shell: `DashboardShell`, `SidebarLink` (exported), `ClockWidget`,
`ThemeToggle`, `ThemeProvider`, `ConnectionBanner`. `AppShell` was removed —
it was an unused duplicate of `DashboardShell`.
Analytics: `KpiCard`, `TrendBadge`, `BarChart` (animated bars + tooltip),
`GaugeArc` (SVG gradient arc).
Primitives (stable legacy API): `Button`, `Field`, `Input`, `Select`,
`Textarea`, `Card`, `Badge`, `Dialog`, `ConfirmDialog`, `DataTable`,
`Spinner`, `EmptyState`, `ErrorState`, `ToasterProvider` / `useToast`.

## Design tokens (excerpt)

| Token | Dark | Light |
|---|---|---|
| `--ros-bg` | `#0D0D0F` | `#F6F4F0` |
| `--ros-bg-elevated` | `#141416` | `#FFFFFF` |
| `--ros-panel` | `#1C1C1E` | `#FFFFFF` |
| `--ros-accent` | `#F97316` | `#E0630F` |
| `--ros-radius-xl / lg / md` | `24 / 16 / 12 px` | same |

Radii scale: 24 px major containers, 16 px cards, 12 px controls,
8 px small chips. Spacing stays in the 16–24 px band so data remains the
hero.

## Verified visually

Screenshots under `docs/screenshots/` (live session, real data):
admin overview (dark/light), analytics, expanded sidebar, add-product
dialog, POS login, floor (dark/light), order cart, issued receipt.

/** Analytics primitives: trend badge, KPI card, bar chart, gauge. */
import React, { useId, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { ArrowDownRight, ArrowUpRight, Minus } from 'lucide-react';

// ---------------------------------------------------------------------------
// KPI cards, trend badge, bar chart, gauge — the analytics layer.
// ---------------------------------------------------------------------------

export function TrendBadge({ value, suffix = '%', dir }: { value: number | string; suffix?: string; dir: 'up' | 'down' | 'flat' }) {
  const cls = dir === 'up' ? 'ros-trend--up' : dir === 'down' ? 'ros-trend--down' : 'ros-trend--flat';
  const arrow = dir === 'up' ? <ArrowUpRight size={12} /> : dir === 'down' ? <ArrowDownRight size={12} /> : <Minus size={12} />;
  return (
    <span className={`ros-trend ${cls} ros-num`}>
      {arrow}
      {typeof value === 'number' ? Math.abs(value).toLocaleString(undefined, { maximumFractionDigits: 1 }) : value}
      {suffix}
    </span>
  );
}

export function KpiCard({ label, value, sub, trend, trendDir, icon, delay = 0 }: {
  label: string;
  value: string | number;
  sub?: string;
  trend?: number | string;
  trendDir?: 'up' | 'down' | 'flat';
  icon?: React.ReactNode;
  delay?: number;
}) {
  return (
    <motion.section
      className="ros-card ros-card--hover ros-kpi"
      initial={{ opacity: 0, y: 16 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ type: 'spring', stiffness: 260, damping: 26, delay }}
    >
      <div className="ros-kpi__head">
        <div className="ros-kpi__icon">{icon}</div>
        {trend !== undefined && trendDir && <TrendBadge value={trend} dir={trendDir} />}
      </div>
      <div className="ros-kpi__value ros-num">{value}</div>
      <div>
        <div className="ros-kpi__label">{label}</div>
        {sub && <div className="ros-kpi__label" style={{ marginTop: 2, fontSize: 11.5 }}>{sub}</div>}
      </div>
    </motion.section>
  );
}

export interface ChartPoint {
  label: string;
  value: number;
}

/** Animated vertical bar chart with hover tooltip (framer-motion springs). */
export function BarChart({ data, height = 220, format, dimLast = 0 }: {
  data: ChartPoint[];
  height?: number;
  format?: (v: number) => string;
  /** treat the last N bars as dimmed (e.g. current, incomplete month) */
  dimLast?: number;
}) {
  const [hovered, setHovered] = useState<number | null>(null);
  const max = Math.max(...data.map((d) => d.value), 1);
  const dimStart = data.length - dimLast;
  const fmt = format ?? ((v: number) => v.toLocaleString());

  return (
    <div className="ros-chart" style={{ height }}>
      {data.map((d, i) => {
        const h = Math.max((d.value / max) * (height - 34), d.value > 0 ? 6 : 3);
        const dim = i >= dimStart && dimLast > 0;
        return (
          <div key={i} className="ros-chart__col" onMouseEnter={() => setHovered(i)} onMouseLeave={() => setHovered(null)}>
            <div className="ros-chart__barwrap">
              <AnimatePresence>
                {hovered === i && (
                  <motion.div
                    className="ros-chart__tooltip"
                    initial={{ opacity: 0, y: 6, scale: 0.9 }}
                    animate={{ opacity: 1, y: 0, scale: 1 }}
                    exit={{ opacity: 0, scale: 0.92 }}
                    transition={{ duration: 0.15 }}
                  >
                    <b className="ros-num">{fmt(d.value)}</b> · {d.label}
                  </motion.div>
                )}
              </AnimatePresence>
              <motion.div
                className={`ros-chart__bar ${dim ? 'ros-chart__bar--dim' : ''}`}
                initial={{ height: 0 }}
                animate={{ height: h }}
                transition={{ type: 'spring', stiffness: 160, damping: 24, delay: i * 0.05 }}
              />
            </div>
            <div className="ros-chart__xlabel">{d.label}</div>
          </div>
        );
      })}
    </div>
  );
}

/** Semi-circular animated gauge with gradient progress + supporting stats. */
export function GaugeArc({ percent, label, stats, size = 210 }: {
  percent: number;
  label?: string;
  stats?: { label: string; value: React.ReactNode }[];
  size?: number;
}) {
  // Unique gradient id: two gauges on one page must not share <defs>.
  const gradientId = `ros-gauge-${useId().replace(/:/g, '')}`;
  const safePercent = Number.isFinite(percent) ? percent : 0;
  const clamped = Math.min(Math.max(safePercent, 0), 100);
  return (
    <div className="ros-gauge" style={{ maxWidth: size }}>
      <svg viewBox="0 0 220 122" width="100%" style={{ display: 'block' }}>
        <defs>
          <linearGradient id={gradientId} x1="0%" y1="0%" x2="100%" y2="0%">
            <stop offset="0%" stopColor="#f97316" />
            <stop offset="100%" stopColor="#fbbf24" />
          </linearGradient>
        </defs>
        <path
          d="M 24 112 A 86 86 0 0 1 196 112"
          fill="none"
          stroke="var(--ros-border)"
          strokeWidth="15"
          strokeLinecap="round"
        />
        <motion.path
          d="M 24 112 A 86 86 0 0 1 196 112"
          fill="none"
          stroke={`url(#${gradientId})`}
          strokeWidth="15"
          strokeLinecap="round"
          pathLength={1}
          strokeDasharray={1}
          initial={{ strokeDashoffset: 1 }}
          animate={{ strokeDashoffset: 1 - clamped / 100 }}
          transition={{ type: 'spring', stiffness: 60, damping: 18 }}
        />
        <text
          x="110"
          y="96"
          textAnchor="middle"
          fill="var(--ros-text)"
          fontSize="30"
          fontWeight="800"
          style={{ fontVariantNumeric: 'tabular-nums' }}
        >
          {clamped.toLocaleString(undefined, { maximumFractionDigits: 1 })}%
        </text>
      </svg>
      {label && <div className="ros-gauge__label">{label}</div>}
      {stats && stats.length > 0 && (
        <div className="ros-gauge__stats">
          {stats.map((s, i) => (
            <div key={i} className="ros-gauge__stat">
              <span>{s.label}</span>
              <b className="ros-num">{s.value}</b>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

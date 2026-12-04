/** Emblem, title, the station filter buttons, the live clock and logout. */
import { useTranslation } from 'react-i18next';
import { ChefHat } from 'lucide-react';
import type { KdsStation } from '@ros/types';
import { Button } from '@ros/ui';
import { clockTime } from './format';

export function KdsHeader({
  stations,
  stationFilter,
  onStationFilter,
  now,
  onLogout,
}: {
  stations: KdsStation[];
  stationFilter: string | null;
  onStationFilter: (id: string | null) => void;
  now: number;
  onLogout: () => void;
}) {
  const { t } = useTranslation();

  return (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-between',
        gap: 12,
        marginBottom: 14,
        flexWrap: 'wrap',
      }}
    >
      <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
        <span className="ros-sidebar__emblem" style={{ width: 40, height: 40 }}>
          <ChefHat size={20} />
        </span>
        <div>
          <h1 className="ros-page-title" style={{ margin: 0, fontSize: 22 }}>
            {t('kds.title')}
          </h1>
          <div className="ros-kpi__label">{t('kds.liveNote')}</div>
        </div>
      </div>

      <div className="ros-row" style={{ flexWrap: 'wrap', gap: 8 }}>
        <button
          className={`ros-btn ros-btn--sm ${!stationFilter ? 'ros-btn--primary' : ''}`}
          onClick={() => onStationFilter(null)}
        >
          {t('kds.allStations')}
        </button>
        {stations.map((s) => (
          <button
            key={s.id}
            className={`ros-btn ros-btn--sm ${stationFilter === s.id ? 'ros-btn--primary' : ''}`}
            onClick={() => onStationFilter(s.id)}
          >
            {s.name}
          </button>
        ))}
        <span className="ros-num ros-muted" style={{ fontSize: 20, marginInlineStart: 8 }}>
          {clockTime(new Date(now))}
        </span>
        <Button variant="ghost" size="sm" onClick={onLogout}>
          {t('nav.logout')}
        </Button>
      </div>
    </div>
  );
}

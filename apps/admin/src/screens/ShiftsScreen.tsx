/**
 * Shifts (Phase 7, shifts.view / shifts.manage): open a drawer session, watch
 * its live totals, close it with a cash count and read the variance history.
 * Server totals only; closing a shift never touches payments or the X/Z
 * window (D-14/D-15).
 *
 * This screen owns the state and the writes; `shifts/` only renders.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { LockKeyhole } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import type { Paged, Shift, ShiftSummary } from '@ros/types';
import { Button, ErrorState, Spinner, useToast } from '@ros/ui';
import { CloseShiftDialog } from './shifts/CloseShiftDialog';
import { CurrentShiftCard, OpenShiftCard, ShiftHistoryCard } from './shifts/ShiftPanels';

export function ShiftsScreen() {
  const { t } = useTranslation();
  const toast = useToast();
  const [current, setCurrent] = useState<Shift | null>(null);
  const [history, setHistory] = useState<ShiftSummary[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [openingFloat, setOpeningFloat] = useState('0');
  const [closeOpen, setCloseOpen] = useState(false);
  const [countedCash, setCountedCash] = useState('');
  const [closingNotes, setClosingNotes] = useState('');
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setError(null);
    try {
      const [currentData, historyData] = await Promise.all([
        api.get<{ shift: Shift | null }>('/shifts/current'),
        api.get<Paged<ShiftSummary>>('/shifts?page_size=25'),
      ]);
      setCurrent(currentData.shift);
      setHistory(historyData.items);
    } catch (e) {
      setError(e instanceof ApiClientError ? e.message : t('errors.network'));
    } finally {
      setLoading(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const fail = (e: unknown) =>
    toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');

  const openShift = async () => {
    setBusy(true);
    try {
      await api.post('/shifts/open', { opening_float: openingFloat || '0' });
      toast(t('shifts.openedToast'), 'success');
      await load();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  const closeShift = async () => {
    if (!current) return;
    setBusy(true);
    try {
      await api.post(`/shifts/${current.id}/close`, {
        counted_cash: countedCash || '0',
        notes: closingNotes || null,
      });
      toast(t('shifts.closedToast'), 'success');
      setCloseOpen(false);
      setCountedCash('');
      setClosingNotes('');
      await load();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  if (loading) return <Spinner />;
  if (error) return <ErrorState message={error} onRetry={() => void load()} />;

  return (
    <div className="ros-anim-in">
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14, flexWrap: 'wrap' }}>
        <h1 className="ros-page-title" style={{ margin: 0 }}>
          {t('shifts.title')}
        </h1>
        {current && (
          <Button variant="primary" onClick={() => setCloseOpen(true)}>
            <LockKeyhole size={15} style={{ marginInlineEnd: 6 }} />
            {t('shifts.close')}
          </Button>
        )}
      </div>
      <div className="ros-kpi__label" style={{ marginBottom: 12 }}>
        {t('shifts.note')}
      </div>

      {current ? (
        <CurrentShiftCard shift={current} />
      ) : (
        <OpenShiftCard
          openingFloat={openingFloat}
          busy={busy}
          onChange={setOpeningFloat}
          onOpen={() => void openShift()}
        />
      )}

      <ShiftHistoryCard shifts={history} />

      <CloseShiftDialog
        open={closeOpen}
        current={current}
        countedCash={countedCash}
        notes={closingNotes}
        busy={busy}
        onCounted={setCountedCash}
        onNotes={setClosingNotes}
        onSubmit={() => void closeShift()}
        onClose={() => setCloseOpen(false)}
      />
    </div>
  );
}

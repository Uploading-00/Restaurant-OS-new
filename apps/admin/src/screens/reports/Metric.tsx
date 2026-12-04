/** One headline figure above a report table — a value the server computed. */
export function Metric({ label, value }: { label: string; value: string }) {
  return (
    <div className="ros-card" style={{ padding: 12 }}>
      <div className="ros-kpi__label">{label}</div>
      <div className="ros-num" style={{ fontSize: 18, fontWeight: 800, marginTop: 4 }}>{value}</div>
    </div>
  );
}

/** A `table` in a table: the financial report is a label/value list. */
export function SummaryRow({ label, value }: { label: string; value: string }) {
  return (
    <tr>
      <td>{label}</td>
      <td className="ros-num" style={{ fontWeight: 700 }}>{value}</td>
    </tr>
  );
}

/** The responsive grid the metrics sit in. */
export const METRICS_GRID = {
  gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))',
  gap: 10,
  marginBottom: 14,
} as const;

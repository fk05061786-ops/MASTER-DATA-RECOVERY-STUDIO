import { useState } from "react";
import { formatBytes, SAMPLE_DEVICES } from "../types";
import { useDevices } from "../hooks/useDevices";

export function Drives() {
  const { devices: tauriDevices, loading, error, isTauri } = useDevices();
  const [showSample, setShowSample] = useState(false);

  const devices = tauriDevices.map((d) => ({
    id: d.id,
    name: d.name,
    sizeBytes: d.sizeBytes ?? 0,
    filesystem: d.kind,
  }));

  const rows = showSample ? SAMPLE_DEVICES : devices;

  return (
    <section>
      <h1>Drives</h1>
      {isTauri ? (
        <>
          {loading && <p className="loading">Loading devices…</p>}
          {error && <p className="error">Error: {error}</p>}
          {!loading && !error && devices.length === 0 && (
            <p className="empty-state">No devices found</p>
          )}
        </>
      ) : (
        <p className="empty-state">Not connected to engine yet (run in Tauri to list devices)</p>
      )}
      <label className="sample-toggle">
        <input
          type="checkbox"
          checked={showSample}
          onChange={(e) => setShowSample(e.target.checked)}
        />
        Show sample data (layout testing only — not real devices)
      </label>
      {rows.length === 0 && !showSample ? null : (
        <table className="device-table">
          <thead>
            <tr>
              <th>Name</th>
              <th>Size</th>
              <th>Type</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((d) => (
              <tr key={d.id}>
                <td>{d.name}</td>
                <td>{formatBytes(d.sizeBytes)}</td>
                <td>{d.filesystem}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {showSample && rows.length > 0 ? (
        <p className="sample-note">Sample data — not real devices.</p>
      ) : null}
    </section>
  );
}

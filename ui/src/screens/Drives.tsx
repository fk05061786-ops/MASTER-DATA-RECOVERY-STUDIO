import { useState } from "react";
import { formatBytes, SAMPLE_DEVICES, type DeviceInfo } from "../types";

interface DrivesProps {
  /** Real device rows when the engine is connected; empty until then. */
  devices?: DeviceInfo[];
}

export function Drives({ devices = [] }: DrivesProps) {
  const [showSample, setShowSample] = useState(false);
  const rows = showSample ? SAMPLE_DEVICES : devices;

  return (
    <section>
      <h1>Drives</h1>
      <label className="sample-toggle">
        <input
          type="checkbox"
          checked={showSample}
          onChange={(e) => setShowSample(e.target.checked)}
        />
        Show sample data (layout testing only — not real devices)
      </label>
      {rows.length === 0 ? (
        <p className="empty-state">Not connected to engine yet</p>
      ) : (
        <table className="device-table">
          <thead>
            <tr>
              <th>Name</th>
              <th>Size</th>
              <th>Filesystem</th>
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

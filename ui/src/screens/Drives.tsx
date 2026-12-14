import type { SourceControls } from "../components/SourcePicker";
import { useDevices } from "../hooks/useDevices";
import { formatBytes } from "../types";

interface DrivesProps {
  sourceProps: SourceControls;
}

export function Drives({ sourceProps }: DrivesProps) {
  const { devices, loading, error, isTauri, refresh } = useDevices();

  function selectDevice(id: string) {
    sourceProps.onDeviceChange(id);
    sourceProps.onKindChange("device");
  }

  function selectImage(path: string) {
    sourceProps.onImagePathChange(path);
    sourceProps.onKindChange("image");
  }

  return (
    <section>
      <h1>Drives</h1>
      <p>
        Detected drives and partitions. Click a row to use it as the source on the other
        screens. Discovery is read-only — no device is opened here.
      </p>
      {!isTauri ? (
        <p className="empty-state">
          Not connected to the engine (run in the desktop app to list devices).
        </p>
      ) : (
        <>
          <p>
            <button type="button" onClick={() => void refresh()} disabled={loading}>
              {loading ? "Refreshing…" : "Refresh"}
            </button>
          </p>
          {loading && <p className="loading">Loading devices…</p>}
          {error && <p className="error">Error: {error}</p>}
          {!loading && !error && devices.length === 0 && (
            <p className="empty-state">
              No devices found. On Windows, physical-drive discovery may return nothing for a
              non-elevated user — disk image files (below) always work.
            </p>
          )}
          {devices.length > 0 && (
            <table className="device-table">
              <thead>
                <tr>
                  <th>Name</th>
                  <th>Id</th>
                  <th>Type</th>
                  <th>Parent</th>
                  <th>Size</th>
                  <th>Removable</th>
                  <th>Access</th>
                </tr>
              </thead>
              <tbody>
                {devices.map((d) => (
                  <tr
                    key={d.id}
                    onClick={() => selectDevice(d.id)}
                    style={
                      sourceProps.kind === "device" && sourceProps.deviceId === d.id
                        ? { outline: "2px solid #2563eb" }
                        : undefined
                    }
                  >
                    <td>{d.name}</td>
                    <td>{d.id}</td>
                    <td>{d.kind}</td>
                    <td>{d.parentId ?? "—"}</td>
                    <td>{d.sizeBytes !== null ? formatBytes(d.sizeBytes) : "unknown"}</td>
                    <td>{d.removable === null ? "—" : d.removable ? "Yes" : "No"}</td>
                    <td>
                      <span className="badge" title="All sources are opened read-only by the backend">
                        Read-only
                      </span>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <p className="warn-note">
            Filesystem type is not reported by discovery; it is detected when you scan.
          </p>
        </>
      )}

      <h2>Disk image file</h2>
      <p>
        Or work from an image file instead of a physical drive — safest for testing. The file
        is opened read-only.
      </p>
      <p>
        <input
          type="text"
          value={sourceProps.imagePath}
          onChange={(e) => selectImage(e.target.value)}
          placeholder="Path to disk image (.img / .dd / .raw)"
          size={52}
        />
      </p>
      <p>
        {sourceProps.kind === "image"
          ? sourceProps.imagePath.trim()
            ? `Selected image: ${sourceProps.imagePath.trim()}`
            : "No image selected yet."
          : sourceProps.deviceId
            ? `Selected device: ${sourceProps.deviceId}`
            : "No source selected yet."}
      </p>
    </section>
  );
}

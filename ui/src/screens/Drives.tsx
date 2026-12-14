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

  const maxSize = devices.reduce((m, d) => Math.max(m, d.sizeBytes ?? 0), 0);

  return (
    <section>
      <h1>Drives</h1>
      <p className="section-intro">
        Detected drives and partitions. Click a card to use it as the source on the other
        screens. Discovery is read-only — no device is opened here.
      </p>
      {!isTauri ? (
        <p className="empty-state">
          Not connected to the engine (run in the desktop app to list devices).
        </p>
      ) : (
        <>
          <div className="row">
            <button type="button" onClick={() => void refresh()} disabled={loading}>
              {loading ? "Refreshing…" : "Refresh"}
            </button>
            {loading && <span className="loading">Loading devices…</span>}
          </div>
          {error && <p className="error">Error: {error}</p>}
          {!loading && !error && devices.length === 0 && (
            <p className="empty-state">
              No devices found. On Windows, physical-drive discovery may return nothing for a
              non-elevated user — disk image files (below) always work.
            </p>
          )}
          {devices.length > 0 && (
            <div className="drive-grid">
              {devices.map((d) => {
                const selected = sourceProps.kind === "device" && sourceProps.deviceId === d.id;
                const pct =
                  d.sizeBytes !== null && maxSize > 0
                    ? Math.max(2, Math.round((d.sizeBytes / maxSize) * 100))
                    : 2;
                return (
                  <button
                    key={d.id}
                    type="button"
                    className={selected ? "drive-card selected" : "drive-card"}
                    onClick={() => selectDevice(d.id)}
                    aria-pressed={selected}
                  >
                    <span className="drive-name">{d.name}</span>
                    <span className="drive-badges">
                      <span className="pill">{d.kind}</span>
                      {d.removable ? <span className="pill">Removable</span> : null}
                      {d.removable === false ? <span className="pill">Fixed</span> : null}
                      {selected && <span className="pill pill-verified">Selected source</span>}
                    </span>
                    <span className="drive-size mono">
                      {d.sizeBytes !== null ? formatBytes(d.sizeBytes) : "unknown size"}
                    </span>
                    <span className="capacity-track" aria-hidden="true">
                      <span className="capacity-fill" style={{ width: `${pct}%`, display: "block" }} />
                    </span>
                    <span className="drive-meta mono">id: {d.id}</span>
                    {d.parentId && <span className="drive-meta mono">parent: {d.parentId}</span>}
                    <span className="badge">READ-ONLY PROTECTED</span>
                  </button>
                );
              })}
            </div>
          )}
          <p className="warn-note">
            Filesystem type is not reported by discovery; it is detected when you scan.
          </p>
        </>
      )}

      <div className="panel">
        <p className="panel-title">Disk image file — safest for testing</p>
        <p>
          Work from an image file instead of a physical drive. The file is opened read-only;
          outputs must still be new files that do not collide with it.
        </p>
        <input
          type="text"
          className="mono"
          value={sourceProps.imagePath}
          onChange={(e) => selectImage(e.target.value)}
          placeholder="Path to disk image (.img / .dd / .raw)"
          size={64}
        />
        <p className="mt">
          {sourceProps.kind === "image" ? (
            sourceProps.imagePath.trim() ? (
              <>
                Selected image: <span className="mono">{sourceProps.imagePath.trim()}</span>{" "}
                <span className="badge">READ-ONLY PROTECTED</span>
              </>
            ) : (
              "No image selected yet."
            )
          ) : sourceProps.deviceId ? (
            <>
              Selected device: <span className="mono">{sourceProps.deviceId}</span>{" "}
              <span className="badge">READ-ONLY PROTECTED</span>
            </>
          ) : (
            "No source selected yet."
          )}
        </p>
      </div>
    </section>
  );
}

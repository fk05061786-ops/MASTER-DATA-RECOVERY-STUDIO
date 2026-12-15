import type { SourceControls } from "../components/SourcePicker";
import type { DevicesState } from "../hooks/useDevices";
import { formatBytes } from "../types";

interface DrivesProps {
  sourceProps: SourceControls;
  devicesState: DevicesState;
}

export function Drives({ sourceProps, devicesState }: DrivesProps) {
  const { devices, loading, error, isTauri, refresh } = devicesState;

  function selectDevice(id: string) {
    sourceProps.onDeviceChange(id);
    sourceProps.onKindChange("device");
  }

  // Typing an image path must not flip the global source mode on every
  // keystroke; the path is adopted only via the explicit button below.
  function applyImage() {
    sourceProps.onKindChange("image");
  }

  const staleSelection =
    sourceProps.kind === "device" &&
    sourceProps.deviceId !== "" &&
    !loading &&
    !devices.some((d) => d.id === sourceProps.deviceId);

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
              No devices found. On Windows, a non-elevated launch can hide physical drives
              (raw-drive access is denied without Administrator) — restart the app as
              Administrator to scan a physical drive, or use an Image file (below), which never
              needs elevation.
            </p>
          )}
          {!loading && !error && devices.length > 0 && (
            <p className="loading">
              {devices.length} device(s) found.
            </p>
          )}
          {staleSelection && (
            <p className="warn-note">
              Previously selected device <span className="mono">{sourceProps.deviceId}</span> is
              no longer listed (unplugged, or not visible without Administrator on Windows).
              Pick another device above, or use an image file below.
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
          onChange={(e) => sourceProps.onImagePathChange(e.target.value)}
          placeholder="Path to disk image (.img / .dd / .raw)"
          size={64}
        />
        <div className="row mt">
          <button
            type="button"
            onClick={applyImage}
            disabled={
              !sourceProps.imagePath.trim() ||
              (sourceProps.kind === "image" && sourceProps.imagePath.trim() !== "")
            }
          >
            Use image file as source
          </button>
          {sourceProps.kind === "image" && sourceProps.imagePath.trim() && (
            <span className="pill pill-verified">Image file is the current source</span>
          )}
        </div>
        <p className="mt">
          {sourceProps.kind === "image" ? (
            sourceProps.imagePath.trim() ? (
              <>
                Selected image: <span className="mono">{sourceProps.imagePath.trim()}</span>{" "}
                <span className="badge">READ-ONLY PROTECTED</span>
                {sourceProps.deviceId && (
                  <>
                    {" "}
                    Device retained: <span className="mono">{sourceProps.deviceId}</span> (switch
                    back in the picker on Scan/Image/Carve)
                  </>
                )}
              </>
            ) : sourceProps.deviceId ? (
              <>
                No image selected yet. Device retained:{" "}
                <span className="mono">{sourceProps.deviceId}</span>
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

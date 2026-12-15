import { formatBytes, type DeviceInfo, type SourceKind } from "../types";
import { AccessDeniedGuidance } from "./ErrorGuidance";
import { isWindowsPlatform } from "../hooks/useDevices";

/** Controlled source-selection state, owned by App and shared across screens. */
export interface SourceControls {
  kind: SourceKind;
  onKindChange: (kind: SourceKind) => void;
  deviceId: string;
  onDeviceChange: (deviceId: string) => void;
  imagePath: string;
  onImagePathChange: (path: string) => void;
}

interface SourcePickerProps {
  /** Unique prefix for the radio group name (several pickers may coexist). */
  idPrefix: string;
  kind: SourceKind;
  onKindChange: (kind: SourceKind) => void;
  deviceId: string;
  onDeviceChange: (deviceId: string) => void;
  imagePath: string;
  onImagePathChange: (path: string) => void;
  devices: DeviceInfo[];
  /** Device-list fetch state (lifted via useDevices in App). All optional. */
  devicesLoading?: boolean;
  devicesError?: string | null;
  onRefreshDevices?: () => void;
}

/**
 * Device-or-image source selection shared by Scan/Image/Carve/Results.
 * There is no native file dialog in this backend (no dialog plugin), so
 * image paths are entered as text; the backend opens them read-only and
 * validates them exactly like device ids.
 */
export function SourcePicker(props: SourcePickerProps) {
  const {
    idPrefix,
    kind,
    onKindChange,
    deviceId,
    onDeviceChange,
    imagePath,
    onImagePathChange,
    devices,
    devicesLoading = false,
    devicesError = null,
    onRefreshDevices,
  } = props;

  const selectedMissing =
    deviceId !== "" && !devicesLoading && !devices.some((d) => d.id === deviceId);
  const showUnavailable =
    selectedMissing && devices.length > 0 && !devicesError;
  const showEmptyGuidance = !devicesLoading && !devicesError && devices.length === 0;
  const onWindows = isWindowsPlatform();

  return (
    <div className="source-picker">
      <div className="source-modes">
        <label>
          <input
            type="radio"
            name={`${idPrefix}-source`}
            checked={kind === "device"}
            onChange={() => onKindChange("device")}
          />{" "}
          Device
        </label>
        <label>
          <input
            type="radio"
            name={`${idPrefix}-source`}
            checked={kind === "image"}
            onChange={() => onKindChange("image")}
          />{" "}
          Image file
        </label>
      </div>
      {kind === "device" ? (
        <>
          <select
            value={deviceId}
            disabled={devicesLoading}
            onChange={(e) => onDeviceChange(e.target.value)}
          >
            <option value="">
              {devicesLoading ? "Loading devices…" : "Select a device…"}
            </option>
            {selectedMissing && (
              <option value={deviceId} disabled>
                (unavailable: {deviceId})
              </option>
            )}
            {devices.map((d) => (
              <option key={d.id} value={d.id}>
                {d.sizeBytes !== null ? `${d.name} — ${formatBytes(d.sizeBytes)}` : d.name}
              </option>
            ))}
          </select>
          {devicesLoading && <p className="loading source-hint">Loading devices…</p>}
          {!devicesLoading && devicesError && (
            <div className="source-hint">
              <p className="error">Could not list devices: {devicesError}</p>
              <AccessDeniedGuidance
                error={devicesError}
                onSwitchToImage={() => onKindChange("image")}
              />
              {onRefreshDevices && (
                <button type="button" onClick={() => onRefreshDevices()}>
                  Retry
                </button>
              )}
            </div>
          )}
          {!devicesLoading && !devicesError && showEmptyGuidance && (
            <div className="source-hint">
              <p className="warn-note">
                No physical drives visible.
                {onWindows
                  ? " On Windows, a non-elevated launch can hide physical drives (raw-drive access is denied without Administrator) — restart the app as Administrator to scan a physical drive."
                  : " Physical drives may require Administrator/root privileges to enumerate."}{" "}
                Or use an Image file (.img / .dd / .raw), which never needs elevation.
              </p>
              <div className="row">
                {onRefreshDevices && (
                  <button type="button" onClick={() => onRefreshDevices()}>
                    Refresh devices
                  </button>
                )}
                <button type="button" onClick={() => onKindChange("image")}>
                  Switch to Image file
                </button>
              </div>
            </div>
          )}
          {showUnavailable && (
            <p className="warn-note source-hint">
              Selected device is not in the current list (unplugged, or not visible without
              Administrator on Windows). Refresh, pick another device, or switch to Image file.
            </p>
          )}
          {!devicesLoading && !devicesError && devices.length > 0 && onRefreshDevices && (
            <div className="row source-hint">
              <button type="button" onClick={() => onRefreshDevices()}>
                Refresh devices
              </button>
            </div>
          )}
        </>
      ) : (
        <input
          type="text"
          className="mono"
          value={imagePath}
          onChange={(e) => onImagePathChange(e.target.value)}
          placeholder="Path to disk image (.img / .dd / .raw) — opened read-only"
        />
      )}
    </div>
  );
}

export function sourceReady(kind: SourceKind, deviceId: string, imagePath: string): boolean {
  return kind === "device" ? deviceId !== "" : imagePath.trim() !== "";
}

/** One-line description of the current selection, for summary cards/headers. */
export function describeSource(kind: SourceKind, deviceId: string, imagePath: string): string {
  if (kind === "device") return deviceId ? `Device ${deviceId}` : "No device selected";
  return imagePath.trim() ? imagePath.trim() : "No image selected";
}

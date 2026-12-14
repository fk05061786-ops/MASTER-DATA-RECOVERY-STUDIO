import type { DeviceInfo, SourceKind } from "../types";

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
}

/**
 * Device-or-image source selection shared by Scan/Image/Carve/Results.
 * There is no native file dialog in this backend (no dialog plugin), so
 * image paths are entered as text; the backend opens them read-only and
 * validates them exactly like device ids.
 */
export function SourcePicker(props: SourcePickerProps) {
  const { idPrefix, kind, onKindChange, deviceId, onDeviceChange, imagePath, onImagePathChange, devices } =
    props;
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
        <select value={deviceId} onChange={(e) => onDeviceChange(e.target.value)}>
          <option value="">Select a device…</option>
          {devices.map((d) => (
            <option key={d.id} value={d.id}>
              {d.name} ({d.id})
            </option>
          ))}
        </select>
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

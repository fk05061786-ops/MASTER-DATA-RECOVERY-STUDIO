import { isAccessDeniedError } from "../hooks/useDevices";

interface AccessDeniedGuidanceProps {
  error: string | null;
  onSwitchToImage?: () => void;
  onOpenHelp?: () => void;
}

/**
 * Friendly guidance shown alongside the exact backend error whenever a
 * device operation fails with Windows "Access is denied" (os error 5).
 * Renders nothing for any other error.
 */
export function AccessDeniedGuidance({ error, onSwitchToImage, onOpenHelp }: AccessDeniedGuidanceProps) {
  if (!error || !isAccessDeniedError(error)) return null;
  return (
    <div className="guidance-banner" role="alert">
      <p>
        <strong>Administrator required for physical drives.</strong> Opening physical or
        partition devices (<span className="mono">\\.\PhysicalDriveN</span> / partitions) for
        read-only scanning requires running MASTER DATA RECOVERY STUDIO{" "}
        <strong>as Administrator</strong> on Windows. Restart the app elevated to scan the
        drive, or switch to <strong>Image file</strong> mode (.img / .dd / .raw), which never
        needs elevation.
      </p>
      {(onSwitchToImage || onOpenHelp) && (
        <div className="row guidance-actions">
          {onSwitchToImage && (
            <button type="button" onClick={onSwitchToImage}>
              Switch to Image file
            </button>
          )}
          {onOpenHelp && (
            <button type="button" onClick={onOpenHelp}>
              Open Help
            </button>
          )}
        </div>
      )}
    </div>
  );
}

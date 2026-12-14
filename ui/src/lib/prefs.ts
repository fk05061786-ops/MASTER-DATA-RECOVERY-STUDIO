/** UI-only preferences (Settings screen). Stored in localStorage; never
 * sent to the backend except as ordinary path/toggle values the user
 * already controls on each screen. */

export interface UiPrefs {
  /** Default recovery/extract destination folder ("" = unset). */
  defaultDestFolder: string;
  /** Offer a recovery report by default on the Results screen. */
  reportByDefault: boolean;
}

const KEY = "mdrs-ui-prefs-v1";
const DEFAULTS: UiPrefs = { defaultDestFolder: "", reportByDefault: false };

export function loadPrefs(): UiPrefs {
  try {
    const raw = window.localStorage.getItem(KEY);
    if (!raw) return { ...DEFAULTS };
    const parsed = JSON.parse(raw) as Partial<UiPrefs>;
    return {
      defaultDestFolder:
        typeof parsed.defaultDestFolder === "string" ? parsed.defaultDestFolder : "",
      reportByDefault: parsed.reportByDefault === true,
    };
  } catch {
    return { ...DEFAULTS };
  }
}

export function savePrefs(prefs: UiPrefs): void {
  try {
    window.localStorage.setItem(KEY, JSON.stringify(prefs));
  } catch {
    //Storage unavailable (e.g. webview restrictions) — prefs just won't persist.
  }
}

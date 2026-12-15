import type { ReactNode } from "react";

export const SCREENS = ["Dashboard", "Drives", "Scan", "Results", "Image", "Carve", "Help", "Settings"] as const;
export type Screen = (typeof SCREENS)[number];

/** Workflow step numbers shown in the sidebar (Dashboard is the hub). */
const STEP_LABEL: Record<Screen, string | null> = {
  Dashboard: null,
  Drives: "1",
  Scan: "2",
  Results: "3",
  Image: "4",
  Carve: "5",
  Help: null,
  Settings: "6",
};

function Icon({ children }: { children: ReactNode }) {
  return (
    <svg
      width="18"
      height="18"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {children}
    </svg>
  );
}

const ICONS: Record<Screen, ReactNode> = {
  Dashboard: (
    <>
      <rect x="3" y="3" width="7" height="7" rx="1.5" />
      <rect x="14" y="3" width="7" height="7" rx="1.5" />
      <rect x="3" y="14" width="7" height="7" rx="1.5" />
      <rect x="14" y="14" width="7" height="7" rx="1.5" />
    </>
  ),
  Drives: (
    <>
      <rect x="2.5" y="6" width="19" height="12" rx="2" />
      <line x1="6" y1="12" x2="6.01" y2="12" />
      <line x1="10" y1="12" x2="17" y2="12" />
    </>
  ),
  Scan: (
    <>
      <circle cx="11" cy="11" r="7" />
      <line x1="16.5" y1="16.5" x2="21" y2="21" />
      <line x1="11" y1="8" x2="11" y2="14" />
      <line x1="8" y1="11" x2="14" y2="11" />
    </>
  ),
  Results: (
    <>
      <line x1="9" y1="6" x2="20" y2="6" />
      <line x1="9" y1="12" x2="20" y2="12" />
      <line x1="9" y1="18" x2="20" y2="18" />
      <polyline points="3.5,6.2 4.6,7.3 6.2,4.8" />
      <polyline points="3.5,12.2 4.6,13.3 6.2,10.8" />
      <polyline points="3.5,18.2 4.6,19.3 6.2,16.8" />
    </>
  ),
  Image: (
    <>
      <rect x="8" y="8" width="12" height="12" rx="2" />
      <rect x="4" y="4" width="12" height="12" rx="2" />
    </>
  ),
  Carve: (
    <>
      <circle cx="6" cy="6" r="2.6" />
      <circle cx="6" cy="18" r="2.6" />
      <line x1="8.2" y1="7.8" x2="20" y2="19" />
      <line x1="8.2" y1="16.2" x2="20" y2="5" />
    </>
  ),
  Help: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M9.5 9.3A2.6 2.6 0 1 1 12 12.4V14" />
      <line x1="12" y1="17" x2="12.01" y2="17" />
    </>
  ),
  Settings: (
    <>
      <line x1="4" y1="7" x2="20" y2="7" />
      <circle cx="9" cy="7" r="2" />
      <line x1="4" y1="12" x2="20" y2="12" />
      <circle cx="15" cy="12" r="2" />
      <line x1="4" y1="17" x2="20" y2="17" />
      <circle cx="7" cy="17" r="2" />
    </>
  ),
};

interface SidebarProps {
  current: Screen;
  onNavigate: (screen: Screen) => void;
}

export function Sidebar({ current, onNavigate }: SidebarProps) {
  return (
    <aside className="sidebar">
      <div className="brand">
        <span className="brand-mark" aria-hidden="true">
          <svg
            width="30"
            height="30"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
          >
            <path d="M12 2.5 4 5.5v6c0 5 3.4 8.4 8 10 4.6-1.6 8-5 8-10v-6Z" />
            <polyline points="8.8,12 11,14.2 15.4,9.6" />
          </svg>
        </span>
        <span>
          <span className="brand-text">MASTER DATA<br />RECOVERY STUDIO</span>
          <br />
          <span className="brand-sub">READ-ONLY ENGINE</span>
        </span>
      </div>
      <nav aria-label="Main navigation">
        <ul>
          {SCREENS.map((screen) => (
            <li key={screen}>
              <button
                type="button"
                className={screen === current ? "nav-item active" : "nav-item"}
                aria-current={screen === current ? "page" : undefined}
                onClick={() => onNavigate(screen)}
              >
                <Icon>{ICONS[screen]}</Icon>
                {screen}
                {STEP_LABEL[screen] && <span className="nav-step">{STEP_LABEL[screen]}</span>}
              </button>
            </li>
          ))}
        </ul>
      </nav>
      <div className="sidebar-footer">
        <svg
          width="15"
          height="15"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
        >
          <rect x="4" y="10.5" width="16" height="10" rx="2" />
          <path d="M8 10.5V7a4 4 0 0 1 8 0v3.5" />
        </svg>
        <span>
          Sources are opened <strong>read-only</strong> and never written. Outputs must be new,
          non-colliding files.
        </span>
      </div>
    </aside>
  );
}

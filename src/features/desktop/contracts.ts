export type Provider = "claude" | "codex" | "gemini-cli" | "antigravity" | "copilot" | "cursor";
export type ConnectionStatus = "ready" | "stale" | "needs_login" | "error";

export interface QuotaWindow {
  key: string;
  label: string;
  usedPercent: number;
  resetsAt?: string;
  /** True when the provider sets no cap. `usedPercent` is 0. */
  unlimited?: boolean;
  /** The absolute count when exposed. A paid `credits` window without an
   * amount or unlimited flag reports availability: 0 = available, 100 = blocked. */
  amount?: QuotaAmount;
  /** A paid allowance past the plan: extra usage, credits. Never drives the menu bar. */
  paid?: boolean;
}

/** "677 of 1,500 credits, plus 12 over the cap". */
export interface QuotaAmount {
  /** Absent for a balance the provider only reports as "left". On an
   * unlimited window, the spend so far. */
  used?: number;
  /** The cap. 0 and ignored on an unlimited window. */
  total: number;
  /** A short unit name ("credits") or an ISO currency code ("USD"). */
  unit?: string;
  /** Usage past the cap, billed extra. Absent when the provider allows none. */
  overage?: number;
}

export interface RemoteIdentity {
  providerUserId?: string;
  displayName?: string;
  plan?: string;
}

export interface ConnectionAlerts {
  lowQuota: boolean;
  resetSoon: boolean;
  resetHappened: boolean;
}

export interface AutoPingState {
  enabled: boolean;
  lastPingAt?: string;
  lastError?: string;
}

export interface ProviderConnection {
  id: string;
  provider: Provider;
  label: string;
  /** `oauth/<provider>/<account>` for an app sign-in, `cli/<provider>/<account>` for a CLI's. */
  sourceLocator: string;
  enabled: boolean;
  status: ConnectionStatus;
  source: string;
  /** Time the provider data was observed; cached reads preserve it. */
  lastUpdatedAt?: string;
  lastError?: string;
  /** A name the user typed for this account. */
  customLabel?: string;
  identity?: RemoteIdentity;
  alerts: ConnectionAlerts;
  autoPing: AutoPingState;
  windows: QuotaWindow[];
  /** Keys of the quota windows the user hid on this account's card. */
  hiddenWindows?: string[];
  /** Codex only: banked reset credits the user can spend. */
  resetCredits?: ResetCredit[];
}

/** One Codex reset credit. Spending it resets every window of the account. */
export interface ResetCredit {
  /** Local display key; redemption consumes the next available provider credit. */
  id: string;
  title?: string;
  grantedAt?: string;
  expiresAt?: string;
}

/** The quota window the menu bar item shows: one provider logo, one percent. */
export interface TraySummary {
  connectionId: string;
  windowKey: string;
}

/** The CrabNebula Cloud release channel updates come from. */
export type UpdateChannel = "stable" | "nightly";

export interface AppSettings {
  showMenuBarItem: boolean;
  /** Absent: the menu bar shows the window with the least quota left. */
  traySummary?: TraySummary;
  updateChannel: UpdateChannel;
  /** Anonymous usage events and crash reports go to PostHog (EU). */
  telemetryEnabled: boolean;
}

export interface DashboardState {
  mode: "native" | "preview";
  connections: ProviderConnection[];
  refreshedAt?: string;
  settings: AppSettings;
}

export interface LoginStart {
  sessionId: string;
  provider: Provider;
  /** The page the browser opened. */
  url: string;
  /** Device flow only: the code to type on the provider page. */
  userCode?: string;
  /** True when the user can paste an authorization code by hand. */
  acceptsManualCode: boolean;
  /**
   * Claude only: the same sign-in on a page that shows a code to paste.
   * Equal to `url` when the callback port was busy and no redirect can arrive.
   */
  manualUrl?: string;
}

/** Whether the Antigravity CLI (`agy`) can lend its signed-in account. */
export interface AntigravityCliStatus {
  installed: boolean;
  signedIn: boolean;
  /** The account email, when the CLI names it. */
  account?: string;
}

/** One Codex reset announcement, from codex-resets.com. */
export interface CodexResetNews {
  /** The source post id, or an "observed-…" id. Stable across reads. */
  id: string;
  announcedAt: string;
  /** "regular" for a reset, "banked" for a granted reset credit. */
  resetType: string;
  text: string;
  sourceUrl?: string;
}

/** An active forecast of a coming Codex reset. Community data, not official. */
export interface CodexResetWatch {
  level: "elevated" | "strong" | string;
  resetChancePercent?: number;
  /** Free text, for example "by end of thursday". */
  forecastWindow: string;
  observedAt: string;
  expiresAt: string;
  text: string;
  sourceUrl?: string;
}

export interface CodexResetsStatus {
  latestReset?: CodexResetNews;
  activeWatch?: CodexResetWatch;
  stats: {
    total: number;
    lastResetAt?: string;
    daysSinceLast?: number;
    avgIntervalDays?: number;
  };
  siteUrl: string;
  fetchedAt: string;
}

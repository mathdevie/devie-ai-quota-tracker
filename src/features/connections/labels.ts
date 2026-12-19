import type { Provider, ProviderConnection, QuotaWindow } from "@/features/desktop/contracts";

export const PROVIDER_NAMES: Record<Provider, string> = {
  claude: "Claude Code",
  codex: "Codex",
  "gemini-cli": "Gemini CLI",
  antigravity: "Antigravity",
  copilot: "GitHub Copilot",
  cursor: "Cursor",
};

/** Providers without a documented quota API; their page shows a warning. */
const UNOFFICIAL_PROVIDERS: Provider[] = ["antigravity"];

export function isUnofficial(provider: Provider): boolean {
  return UNOFFICIAL_PROVIDERS.includes(provider);
}

export const PROVIDERS: Provider[] = [
  "claude",
  "codex",
  "gemini-cli",
  "antigravity",
  "copilot",
  "cursor",
];

/** The user's label, else the account email or id, else the discovered label. */
export function accountLabel(connection: ProviderConnection): string {
  return (
    connection.customLabel ||
    connection.identity?.displayName ||
    connection.identity?.providerUserId ||
    connection.label
  );
}

/** True for an account read through a provider CLI, which keeps its own login. */
export function isCliAccount(connection: ProviderConnection): boolean {
  return connection.sourceLocator.startsWith("cli/");
}

/**
 * True once the reset time has passed, from the moment the countdown says
 * "now": the saved percent describes the window before its reset. Mirrors
 * QuotaWindow::has_reset in the native model.
 */
export function hasReset(window: Pick<QuotaWindow, "resetsAt">, now: number = Date.now()): boolean {
  if (!window.resetsAt) return false;
  const time = Date.parse(window.resetsAt);
  return !Number.isNaN(time) && Math.round((time - now) / 60_000) <= 0;
}

/** The quota windows the user did not hide on this account's card. */
export function visibleWindows(connection: ProviderConnection): QuotaWindow[] {
  const hidden = connection.hiddenWindows ?? [];
  if (hidden.length === 0) return connection.windows;
  return connection.windows.filter((window) => !hidden.includes(window.key));
}

/** Mirrors QuotaWindow::is_credit_status in the native model. */
export function isCreditStatus(window: QuotaWindow): boolean {
  return window.key === "credits" && !!window.paid && !window.unlimited && !window.amount;
}

/** "Claude Code work@example.com" for menus and accessible names. */
export function fullName(connection: ProviderConnection): string {
  return `${PROVIDER_NAMES[connection.provider]} ${accountLabel(connection)}`;
}

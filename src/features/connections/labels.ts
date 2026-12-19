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

/** "work@example.com" becomes "w•••@e•••.com". Mirrors `mask_emails` in the native alerts. */
export function maskEmails(text: string): string {
  return text.replace(
    /([\p{L}\p{N}])[^\s@]*@([\p{L}\p{N}])[^\s@]*\.([^\s@.]+)/gu,
    "$1•••@$2•••.$3",
  );
}

/**
 * The account name in quota summaries: cards, the menu bar popover, and the
 * dialogs they open. A shared screen shows these, so an email is masked. A
 * name the user typed shows as typed. The provider page keeps `accountLabel`.
 */
export function summaryLabel(connection: ProviderConnection): string {
  return connection.customLabel || maskEmails(accountLabel(connection));
}

/** "Claude Code w•••@e•••.com", for the accessible names of a quota summary. */
export function summaryName(connection: ProviderConnection): string {
  return `${PROVIDER_NAMES[connection.provider]} ${summaryLabel(connection)}`;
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

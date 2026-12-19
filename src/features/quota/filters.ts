import type { Provider, ProviderConnection } from "@/features/desktop/contracts";
import {
  accountLabel,
  hasReset,
  PROVIDER_NAMES,
  visibleWindows,
} from "@/features/connections/labels";

export type ProviderFilter = "all" | Provider;
export type Sort = "expiring" | "least-left" | "most-left" | "name";

export interface Filters {
  provider: ProviderFilter;
  sort: Sort;
}

/** The main window and the menu bar popover each keep their own filters. */
export type FilterScope = "main" | "popover";

const STORAGE_KEYS: Record<FilterScope, string> = {
  main: "devie-quota-filters:v1",
  popover: "devie-quota-popover-filters:v1",
};

export const DEFAULT_FILTERS: Filters = { provider: "all", sort: "expiring" };

/** In menu order. The labels live in the locale files. */
export const PROVIDER_FILTERS: ProviderFilter[] = [
  "all",
  "claude",
  "codex",
  "gemini-cli",
  "antigravity",
  "copilot",
  "cursor",
];

export const SORTS: Sort[] = ["expiring", "least-left", "most-left", "name"];

export function readFilters(scope: FilterScope): Filters {
  if (typeof window === "undefined") return DEFAULT_FILTERS;
  try {
    // The popover starts from the main filters: both shared one key before.
    const saved =
      localStorage.getItem(STORAGE_KEYS[scope]) ?? localStorage.getItem(STORAGE_KEYS.main);
    const parsed: unknown = saved ? JSON.parse(saved) : null;
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return DEFAULT_FILTERS;
    const fields = parsed as Record<string, unknown>;
    return {
      provider:
        PROVIDER_FILTERS.find((provider) => provider === fields.provider) ??
        DEFAULT_FILTERS.provider,
      sort: SORTS.find((sort) => sort === fields.sort) ?? DEFAULT_FILTERS.sort,
    };
  } catch {
    return DEFAULT_FILTERS;
  }
}

export function writeFilters(scope: FilterScope, filters: Filters): void {
  try {
    localStorage.setItem(STORAGE_KEYS[scope], JSON.stringify(filters));
  } catch {
    // Storage unavailable
  }
}

/** The shown windows whose reading still holds: a window past its reset has none. */
function currentWindows(connection: ProviderConnection, now: number) {
  return visibleWindows(connection).filter((window) => !hasReset(window, now));
}

/** The time of the soonest coming reset, or Infinity without one. A past deadline is no deadline. */
function nextReset(connection: ProviderConnection, now: number): number {
  const times = currentWindows(connection, now)
    .map((window) => (window.resetsAt ? Date.parse(window.resetsAt) : NaN))
    .filter((time) => !Number.isNaN(time));
  return times.length > 0 ? Math.min(...times) : Number.POSITIVE_INFINITY;
}

/** The lowest remaining percent across the current windows, or 101 without data. */
function leastLeft(connection: ProviderConnection, now: number): number {
  const windows = currentWindows(connection, now).filter((w) => !w.paid && !w.unlimited);
  if (windows.length === 0) return 101;
  return 100 - Math.max(...windows.map((w) => w.usedPercent));
}

/**
 * 0 for a current reading, 1 for a saved one: the last refresh failed, or the
 * account is signed out. Its numbers describe an earlier moment.
 */
function staleness(connection: ProviderConnection): number {
  return connection.status === "ready" ? 0 : 1;
}

type Sorter = (a: ProviderConnection, b: ProviderConnection, now: number) => number;

/** The quota sorts rank current readings first, then saved ones in the same order. */
function currentFirst(compare: Sorter): Sorter {
  return (a, b, now) => staleness(a) - staleness(b) || compare(a, b, now);
}

const SORTERS: Record<Sort, Sorter> = {
  expiring: currentFirst((a, b, now) => order(nextReset(a, now), nextReset(b, now))),
  "least-left": currentFirst((a, b, now) => leastLeft(a, now) - leastLeft(b, now)),
  "most-left": currentFirst((a, b, now) => leastLeft(b, now) - leastLeft(a, now)),
  name: (a, b) =>
    `${PROVIDER_NAMES[a.provider]} ${accountLabel(a)}`.localeCompare(
      `${PROVIDER_NAMES[b.provider]} ${accountLabel(b)}`,
    ),
};

/** Ascending, with two infinities equal (their difference is NaN). */
function order(a: number, b: number): number {
  return a === b ? 0 : a - b;
}

/** Enabled accounts that match the provider filter, in the chosen order. */
export function applyFilters(
  connections: ProviderConnection[],
  filters: Filters,
  now: number = Date.now(),
): ProviderConnection[] {
  const compare = SORTERS[filters.sort];
  return connections
    .filter((connection) => connection.enabled)
    .filter((connection) => filters.provider === "all" || connection.provider === filters.provider)
    .sort((a, b) => compare(a, b, now));
}

import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vite-plus/test";
import PopoverRow from "@/features/app-shell/PopoverRow";
import ConnectionCard from "@/features/connections/ConnectionCard";
import type { ProviderConnection } from "@/features/desktop/contracts";
import { account, quota, renderApp } from "./helpers";

const NOON = Date.parse("2026-10-27T12:00:00Z");

beforeEach(() => {
  vi.spyOn(Date, "now").mockReturnValue(NOON);
});

const person = account({
  provider: "claude",
  identity: { displayName: "person@example.test", plan: "Max 5x" },
});

function popoverRow(connection = person) {
  return (
    <PopoverRow
      connection={connection}
      onOverlayChange={vi.fn()}
      onPin={vi.fn()}
      onUseReset={vi.fn()}
    />
  );
}

describe("account emails in quota summaries", () => {
  it("masks the address on a card, in its menu, and in its sign-in button", async () => {
    const user = userEvent.setup();
    const onSignIn = vi.fn();
    const connection = { ...person, status: "needs_login" as const };
    const { container } = renderApp(
      <ConnectionCard connection={connection} onRefresh={vi.fn()} onSignIn={onSignIn} />,
    );
    const card = screen.getByRole("article");
    expect(within(card).getByRole("heading", { name: "Claude Code" })).toBeTruthy();
    expect(within(card).getByText("p•••@e•••.test")).toBeTruthy();
    expect(within(card).getByText("(Max 5x)")).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Actions for Claude Code p•••@e•••.test" }),
    ).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Sign in to Claude Code p•••@e•••.test" }));
    // The sign-in itself still receives the whole account.
    expect(onSignIn).toHaveBeenCalledExactlyOnceWith(connection);
    expect(container.innerHTML).not.toContain("person@example.test");
  });

  it("masks the address in a menu bar popover row", () => {
    const { container } = renderApp(popoverRow());
    expect(screen.getByText(/p•••@e•••\.test \(Max 5x\)/)).toBeTruthy();
    expect(container.innerHTML).not.toContain("person@example.test");
  });

  it("shows a name the user typed as typed", () => {
    const named = { ...person, customLabel: "Work" };
    renderApp(<ConnectionCard connection={named} />);
    renderApp(popoverRow(named));
    expect(screen.getAllByText("Work")).toHaveLength(1);
    expect(screen.getByText(/Work \(Max 5x\)/)).toBeTruthy();
    expect(screen.queryByText(/•/)).toBeNull();
  });
});

describe("saved quotas of a signed-out account", () => {
  const signedOut = account({
    provider: "claude",
    status: "needs_login",
    lastUpdatedAt: "2026-10-27T09:00:00Z",
    lastError: "The Claude login expired. Sign in again.",
    windows: [quota({ usedPercent: 41, resetsAt: "2026-10-30T12:00:00Z" })],
  });

  it("says how old the numbers are on the card and in the popover", () => {
    renderApp(<ConnectionCard connection={signedOut} />);
    const note = screen.getByText("Last read 3 hours ago");
    expect(note.getAttribute("title")).toBe("October 27, 2026 9:00 AM");
    // The saved reading stays visible next to its age.
    expect(screen.getByRole("meter", { name: "Session" }).getAttribute("aria-valuenow")).toBe("59");
    renderApp(popoverRow(signedOut));
    expect(screen.getAllByText("Last read 3 hours ago")).toHaveLength(2);
  });

  it.each([
    ["a day later", "2026-10-26T09:00:00Z", "Last read yesterday"],
    ["a week later", "2026-10-20T12:00:00Z", "Last read 7 days ago"],
    ["minutes later", "2026-10-27T11:40:00Z", "Last read 20 minutes ago"],
  ])("counts the age %s", (_, lastUpdatedAt, text) => {
    renderApp(<ConnectionCard connection={{ ...signedOut, lastUpdatedAt }} />);
    expect(screen.getByText(text)).toBeTruthy();
  });

  it.each([
    ["is signed in", { status: "ready" as const }],
    ["only failed its last refresh", { status: "stale" as const }],
    ["was never read", { lastUpdatedAt: undefined }],
    ["has every bar hidden", { hiddenWindows: ["session"] }],
    ["has no saved quota", { windows: [] }],
  ])("adds no age when the account %s", (_, change) => {
    const connection = { ...signedOut, ...change };
    renderApp(<ConnectionCard connection={connection} />);
    renderApp(popoverRow(connection));
    expect(screen.queryByText(/Last read/)).toBeNull();
  });

  it("explains an account without bars instead of an empty panel", () => {
    renderApp(<ConnectionCard connection={{ ...signedOut, windows: [] }} />);
    expect(screen.getByText("The Claude login expired. Sign in again.")).toBeTruthy();
    renderApp(popoverRow({ ...signedOut, hiddenWindows: ["session"] }));
    expect(screen.getByText("All quota bars are hidden.")).toBeTruthy();
  });
});

describe("card status and actions", () => {
  it("runs each menu action for its account", async () => {
    const user = userEvent.setup();
    const actions = {
      onRefresh: vi.fn(),
      onRename: vi.fn(),
      onBars: vi.fn(),
      onAlerts: vi.fn(),
      onAutoPing: vi.fn(),
      onEnabledChange: vi.fn(),
      onRemove: vi.fn(),
    };
    renderApp(<ConnectionCard connection={person} {...actions} />);
    const steps: [RegExp, ReturnType<typeof vi.fn>, unknown[]][] = [
      [/^Rename/, actions.onRename, [person]],
      [/^Quota bars/, actions.onBars, [person]],
      [/^Alerts/, actions.onAlerts, [person]],
      [/^Quota Optimizer/, actions.onAutoPing, [person]],
      [/^Refresh/, actions.onRefresh, [person.id]],
      [/^Disable/, actions.onEnabledChange, [person.id, false]],
      [/^Remove/, actions.onRemove, [person.id]],
    ];
    for (const [item, action, expected] of steps) {
      await user.click(screen.getByRole("button", { name: /^Actions for/ }));
      await user.click(await screen.findByRole("menuitem", { name: item }));
      expect(action).toHaveBeenCalledExactlyOnceWith(...expected);
    }
  });

  it("offers only the actions it was given, and Enable for a disabled account", async () => {
    const user = userEvent.setup();
    const onEnabledChange = vi.fn();
    const off = { ...person, enabled: false, windows: [] };
    renderApp(
      <ConnectionCard connection={off} onBars={vi.fn()} onEnabledChange={onEnabledChange} />,
    );
    await user.click(screen.getByRole("button", { name: /^Actions for/ }));
    // No bars to show or hide without a quota window.
    expect((await screen.findAllByRole("menuitem")).map((item) => item.textContent)).toEqual([
      "Enable",
    ]);
    await user.click(screen.getByRole("menuitem", { name: "Enable" }));
    expect(onEnabledChange).toHaveBeenCalledExactlyOnceWith(off.id, true);
  });

  it("has no menu without actions, and a disabled one while the account is busy", () => {
    renderApp(<ConnectionCard connection={person} />);
    expect(screen.queryByRole("button")).toBeNull();
    renderApp(<ConnectionCard busy connection={person} onRefresh={vi.fn()} />);
    expect(
      (screen.getByRole("button", { name: /^Actions for/ }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });

  it("shows the alert and optimizer shortcuts with their state", async () => {
    const user = userEvent.setup();
    const onAlerts = vi.fn();
    const onAutoPing = vi.fn();
    const active = {
      ...person,
      alerts: { lowQuota: true, resetSoon: false, resetHappened: false },
      autoPing: { enabled: true },
    };
    const view = renderApp(
      <ConnectionCard connection={active} onAlerts={onAlerts} onAutoPing={onAutoPing} />,
    );
    const alerts = screen.getByRole("button", { name: "Alerts" });
    const optimizer = screen.getByRole("button", { name: "Quota Optimizer" });
    expect(alerts.getAttribute("aria-pressed")).toBe("true");
    expect(optimizer.getAttribute("aria-pressed")).toBe("true");
    await user.click(alerts);
    await user.click(optimizer);
    expect(onAlerts).toHaveBeenCalledExactlyOnceWith(active);
    expect(onAutoPing).toHaveBeenCalledExactlyOnceWith(active);
    await user.click(screen.getByRole("button", { name: /^Actions for/ }));
    expect((await screen.findByRole("menuitem", { name: /^Alerts/ })).textContent).toBe("AlertsOn");
    view.unmount();
    renderApp(<ConnectionCard connection={person} onAlerts={onAlerts} onAutoPing={onAutoPing} />);
    expect(screen.getByRole("button", { name: "Alerts" }).getAttribute("aria-pressed")).toBe(
      "false",
    );
    expect(
      screen.getByRole("button", { name: "Quota Optimizer" }).getAttribute("aria-pressed"),
    ).toBe("false");
  });

  it("says when a stale reading was last updated", async () => {
    const user = userEvent.setup();
    const stale = { ...person, status: "stale" as const, lastUpdatedAt: "2026-10-27T11:15:00Z" };
    renderApp(<ConnectionCard connection={stale} />);
    await user.hover(screen.getByText("Stale"));
    expect(await screen.findByText(/^Last updated 45 minutes ago\./)).toBeTruthy();
    // The age of a failed refresh lives in the badge, not in a second line.
    expect(screen.queryByText(/Last read/)).toBeNull();
  });

  it.each([
    ["stale", "Stale"],
    ["error", "Error"],
    ["needs_login", "Sign-in needed"],
  ] as const)("labels a %s account without a sign-in action", (status, label) => {
    renderApp(<ConnectionCard connection={{ ...person, status }} />);
    renderApp(popoverRow({ ...person, status }));
    expect(screen.getAllByText(label)).toHaveLength(2);
    expect(screen.queryByRole("button", { name: /^Sign in/ })).toBeNull();
  });

  it("offers banked resets on the card and in the popover", () => {
    const banked = {
      ...person,
      identity: undefined,
      resetCredits: [{ id: "credit-one" }],
    };
    renderApp(<ConnectionCard connection={banked} onUseReset={vi.fn()} />);
    renderApp(popoverRow(banked));
    expect(screen.getAllByRole("button", { name: "1 reset available" })).toHaveLength(2);
    // Without an identity the discovered label names the account.
    expect(screen.getAllByText(/Personal/)).toHaveLength(2);
  });

  it("marks the pinned quota in the popover and reports a new pin", async () => {
    const user = userEvent.setup();
    const onPin = vi.fn();
    renderApp(
      <PopoverRow
        connection={{ ...person, windows: [quota(), quota({ key: "weekly", label: "Weekly" })] }}
        onOverlayChange={vi.fn()}
        onPin={onPin}
        onUseReset={vi.fn()}
        pinnedKey="session"
      />,
    );
    expect(screen.getByRole("button", { name: "Pinned to menu bar" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Pin to menu bar" }));
    expect(onPin).toHaveBeenCalledExactlyOnceWith("weekly");
  });
});

describe("a new reading for an account already on screen", () => {
  const actions = {
    onRefresh: vi.fn(),
    onRename: vi.fn(),
    onBars: vi.fn(),
    onAlerts: vi.fn(),
    onAutoPing: vi.fn(),
    onEnabledChange: vi.fn(),
    onRemove: vi.fn(),
    onSignIn: vi.fn(),
    onUseReset: vi.fn(),
  };
  const before: ProviderConnection = {
    ...person,
    provider: "codex",
    status: "stale",
    lastUpdatedAt: "2026-10-27T11:15:00Z",
    resetCredits: [{ id: "credit-one" }],
    windows: [
      quota({ resetsAt: "2026-10-27T16:13:00Z" }),
      quota({ key: "weekly", label: "Weekly" }),
    ],
  };
  const after: ProviderConnection = {
    ...before,
    status: "needs_login",
    lastUpdatedAt: "2026-10-27T11:55:00Z",
    windows: [quota({ usedPercent: 76, resetsAt: "2026-10-27T16:13:00Z" })],
  };

  it("updates the card in place", () => {
    const card = (connection: ProviderConnection, busy = false) => (
      <ConnectionCard busy={busy} connection={connection} {...actions} />
    );
    const view = renderApp(card(before));
    expect(screen.getByRole("meter", { name: "Session" }).getAttribute("aria-valuetext")).toBe(
      "60% left, resets in 4h 13m",
    );
    // The app republishes its state on every refresh, changed or not.
    view.rerender(card(before));
    expect(screen.getAllByRole("meter")).toHaveLength(2);
    view.rerender(card(after, true));
    expect(screen.getByRole("meter", { name: "Session" }).getAttribute("aria-valuetext")).toBe(
      "24% left, resets in 4h 13m",
    );
    expect(screen.getAllByRole("meter")).toHaveLength(1);
    expect(screen.getByText("Last read 5 minutes ago")).toBeTruthy();
    expect(
      (screen.getByRole("button", { name: /^Actions for/ }) as HTMLButtonElement).disabled,
    ).toBe(true);
    view.rerender(card({ ...after, windows: [], lastError: "The provider is down." }));
    expect(screen.getByText("The provider is down.")).toBeTruthy();
  });

  it("updates the popover row in place", () => {
    const handlers = { onOverlayChange: vi.fn(), onPin: vi.fn(), onUseReset: vi.fn() };
    const row = (connection: ProviderConnection, pinnedKey?: string) => (
      <PopoverRow connection={connection} pinnedKey={pinnedKey} {...handlers} />
    );
    const view = renderApp(row(before));
    expect(screen.getAllByRole("meter")).toHaveLength(2);
    view.rerender(row(before));
    expect(screen.getByRole("button", { name: "1 reset available" })).toBeTruthy();
    view.rerender(row(after, "session"));
    expect(screen.getByRole("meter", { name: "Session" }).getAttribute("aria-valuetext")).toBe(
      "24% left, resets in 4h 13m",
    );
    expect(screen.getByRole("button", { name: "Pinned to menu bar" })).toBeTruthy();
    expect(screen.getByText("Last read 5 minutes ago")).toBeTruthy();
    view.rerender(row({ ...after, windows: [], lastError: "The provider is down." }));
    expect(screen.getByText("The provider is down.")).toBeTruthy();
    view.rerender(row({ ...after, windows: [], lastError: undefined }));
    expect(screen.getByText("No quota data")).toBeTruthy();
  });
});

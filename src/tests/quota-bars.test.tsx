import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vite-plus/test";
import { createInstance } from "i18next";
import QuotaBars, {
  quotaLevel,
  quotaStatusText,
  quotaValueText,
  resetColumnWidth,
  untilText,
} from "@/features/connections/QuotaBars";
import german from "@/i18n/messages/de-DE.json";
import japanese from "@/i18n/messages/ja-JP.json";
import { quota, renderApp, testI18n } from "./helpers";

const NOON = Date.parse("2026-10-27T12:00:00Z");

test.each([
  [0, "danger"],
  [24.99, "danger"],
  [25, "warning"],
  [49.99, "warning"],
  [50, "ok"],
  [100, "ok"],
] as const)("%s%% remaining has level %s", (left, expected) => {
  expect(quotaLevel(left)).toBe(expected);
});

test.each([
  [-1, "now"],
  [0, "now"],
  [1, "1m"],
  [59, "59m"],
  [60, "1h 0m"],
  [253, "4h 13m"],
  [1440, "1d 0h"],
  [8880, "6d 4h"],
])("reset countdown at %s minutes", (minutes, expected) => {
  vi.spyOn(Date, "now").mockReturnValue(Date.parse("2026-10-27T12:00:00Z"));
  expect(untilText(testI18n.t, new Date(Date.now() + Number(minutes) * 60_000).toISOString())).toBe(
    expected,
  );
  expect(untilText(testI18n.t)).toBeUndefined();
});

test("limited allowances display remaining quota and pin the selected key", () => {
  const onPin = vi.fn();
  renderApp(<QuotaBars windows={[quota({ usedPercent: 76 })]} pinnedKey="session" onPin={onPin} />);
  expect(screen.getByText("24%")).toBeTruthy();
  const button = screen.getByRole("button", { name: "Pinned to menu bar" });
  expect(button.getAttribute("aria-pressed")).toBe("true");
  fireEvent.click(button);
  expect(onPin).toHaveBeenCalledExactlyOnceWith("session");
});

test("a different quota can be pinned", () => {
  const onPin = vi.fn();
  renderApp(<QuotaBars windows={[quota()]} onPin={onPin} />);
  const button = screen.getByRole("button", { name: "Pin to menu bar" });
  expect(button.getAttribute("aria-pressed")).toBe("false");
  fireEvent.click(button);
  expect(onPin).toHaveBeenCalledWith("session");
});

test("spent allowances clamp to zero remaining rather than a negative percent", () => {
  renderApp(<QuotaBars windows={[quota({ usedPercent: 125 })]} size="sm" />);
  expect(screen.getByText("0%")).toBeTruthy();
  expect(screen.queryByRole("button")).toBeNull();
});

test.each([
  [0, "Available"],
  [100, "Limit reached"],
])("availability-only credits (%s) never display a percentage or pin", (usedPercent, status) => {
  renderApp(
    <QuotaBars
      windows={[quota({ key: "credits", paid: true, usedPercent: Number(usedPercent) })]}
      onPin={vi.fn()}
    />,
  );
  expect(screen.getByText(status)).toBeTruthy();
  expect(screen.queryByText(/%/)).toBeNull();
  expect(screen.queryByRole("button")).toBeNull();
});

test("unlimited quotas show spent currency rather than an artificial percentage", () => {
  renderApp(
    <QuotaBars
      windows={[quota({ unlimited: true, amount: { used: 3, total: 0, unit: "USD" } })]}
    />,
  );
  expect(screen.getByText("Unlimited", { exact: false })).toBeTruthy();
  expect(screen.getByText("$3.00 spent")).toBeTruthy();
  expect(screen.queryByText(/%/)).toBeNull();
});

test.each([
  [{ total: 12.5, unit: "USD" }, "$12.50 left"],
  [{ total: 12, unit: "credits" }, "12 credits left"],
  [{ total: 12 }, "12 left"],
  [{ used: 677, total: 1500, unit: "credits" }, "677 / 1,500 credits"],
  [{ used: 600.34, total: 600, unit: "USD" }, "$600.34 / $600.00"],
  [{ used: 2, total: 10 }, "2 / 10"],
])("renders an absolute allowance %j", (amount, text) => {
  renderApp(<QuotaBars windows={[quota({ amount })]} />);
  expect(screen.getByText(text)).toBeTruthy();
  if (!("used" in amount)) expect(screen.queryByText(/%/)).toBeNull();
});

test("Copilot credit overages include their USD equivalent", () => {
  renderApp(
    <QuotaBars
      windows={[quota({ amount: { used: 1500, total: 1500, unit: "credits", overage: 12 } })]}
    />,
  );
  expect(screen.getByText(/\+12 over \(\$0.12\)/)).toBeTruthy();
});

test("currency overages do not receive a second conversion", () => {
  renderApp(
    <QuotaBars windows={[quota({ amount: { used: 15, total: 10, unit: "USD", overage: 5 } })]} />,
  );
  expect(screen.getByText(/\+\$5.00 over/)).toBeTruthy();
});

test("status helper leaves measurable windows alone", () => {
  expect(quotaStatusText(testI18n.t, quota())).toBeUndefined();
  expect(quotaStatusText(testI18n.t, quota({ unlimited: true }))).toBe("Unlimited");
});

test("a reset countdown exposes the full localized date on hover", async () => {
  vi.spyOn(Date, "now").mockReturnValue(Date.parse("2026-10-27T12:00:00Z"));
  const user = userEvent.setup();
  renderApp(<QuotaBars windows={[quota({ resetsAt: "2026-10-27T13:00:00Z" })]} />);
  await user.hover(screen.getByText("1h 0m"));
  expect(await screen.findByText("Resets on October 27, 2026 1:00 PM")).toBeTruthy();
});

test("an unreadable reset time shows no countdown instead of a broken one", () => {
  expect(untilText(testI18n.t, "soon")).toBeUndefined();
  expect(untilText(testI18n.t, "")).toBeUndefined();
  renderApp(<QuotaBars windows={[quota({ resetsAt: "soon" })]} />);
  expect(screen.queryByText(/NaN/)).toBeNull();
  expect(screen.getByRole("meter", { name: "Session" }).getAttribute("aria-valuetext")).toBe(
    "60% left",
  );
});

test("each bar is a meter named by its label, in one list item per quota", () => {
  vi.spyOn(Date, "now").mockReturnValue(NOON);
  renderApp(
    <QuotaBars
      windows={[
        quota({ usedPercent: 76, resetsAt: "2026-10-27T16:13:00Z" }),
        quota({ key: "weekly", label: "Weekly", usedPercent: 28 }),
      ]}
    />,
  );
  const rows = within(screen.getByRole("list")).getAllByRole("listitem");
  expect(rows).toHaveLength(2);
  const session = within(rows[0]).getByRole("meter", { name: "Session" });
  expect(session.getAttribute("aria-valuemin")).toBe("0");
  expect(session.getAttribute("aria-valuemax")).toBe("100");
  expect(session.getAttribute("aria-valuenow")).toBe("24");
  expect(session.getAttribute("aria-valuetext")).toBe("24% left, resets in 4h 13m");
  expect(
    within(rows[1]).getByRole("meter", { name: "Weekly" }).getAttribute("aria-valuetext"),
  ).toBe("72% left");
  // The printed percent and countdown repeat the meter, so a reader skips them.
  expect(screen.getByText("24%").closest("[aria-hidden='true']")).not.toBeNull();
  expect(screen.getByText("4h 13m").closest("[aria-hidden='true']")).not.toBeNull();
});

test("a quota without a percent is read as text, with its reset spelled out", () => {
  vi.spyOn(Date, "now").mockReturnValue(NOON);
  renderApp(
    <QuotaBars
      windows={[
        quota({ label: "Pool", unlimited: true, resetsAt: "2026-10-27T13:00:00Z" }),
        quota({
          key: "balance",
          label: "Balance",
          amount: { total: 12, unit: "credits" },
          resetsAt: "2026-10-27T14:00:00Z",
        }),
      ]}
    />,
  );
  expect(screen.queryByRole("meter")).toBeNull();
  const [pool, balance] = screen.getAllByRole("listitem");
  expect(within(pool).getByText("Pool")).toBeTruthy();
  expect(within(pool).getByText("Unlimited")).toBeTruthy();
  expect(within(pool).getByText("resets in 1h 0m")).toBeTruthy();
  expect(within(balance).getByText("12 credits left")).toBeTruthy();
  expect(within(balance).getByText("resets in 2h 0m")).toBeTruthy();
});

test("a window past its reset hides the percent, bar, and amount saved before it", async () => {
  vi.spyOn(Date, "now").mockReturnValue(NOON);
  const user = userEvent.setup();
  renderApp(
    <QuotaBars
      windows={[
        quota({
          usedPercent: 82,
          resetsAt: "2026-10-27T11:00:00Z",
          amount: { used: 82, total: 100, unit: "credits" },
        }),
        quota({
          key: "weekly",
          label: "Weekly",
          usedPercent: 41,
          resetsAt: "2026-10-30T12:00:00Z",
        }),
      ]}
    />,
  );
  const [session, weekly] = screen.getAllByRole("listitem");
  expect(within(session).queryByText(/%/)).toBeNull();
  expect(within(session).queryByText(/82/)).toBeNull();
  expect(within(session).queryByRole("meter")).toBeNull();
  expect(within(session).getByText("now")).toBeTruthy();
  const sentence = "Reset on October 27, 2026 11:00 AM. Waiting for a new reading.";
  expect(within(session).getByText(sentence)).toBeTruthy();
  // The other window of the same account is still a reading.
  expect(within(weekly).getByText("59%")).toBeTruthy();
  expect(within(weekly).getByRole("meter", { name: "Weekly" })).toBeTruthy();
  await user.hover(within(session).getByText("now"));
  // The tooltip says it too: "Resets on" would be wrong for a past date.
  await waitFor(() => expect(screen.getAllByText(sentence)).toHaveLength(2));
  expect(screen.queryByText(/Resets on/)).toBeNull();
});

test.each([
  [29, "now", null],
  [31, "1m", "0%"],
])("the percent goes when the countdown reaches now (%ss left)", (seconds, countdown, percent) => {
  vi.spyOn(Date, "now").mockReturnValue(NOON);
  renderApp(
    <QuotaBars
      windows={[
        quota({
          usedPercent: 100,
          resetsAt: new Date(NOON + Number(seconds) * 1000).toISOString(),
        }),
      ]}
    />,
  );
  expect(screen.getByText(countdown)).toBeTruthy();
  expect(screen.queryByText(/%/)?.textContent ?? null).toBe(percent);
});

test("a status row keeps its text past the reset time", () => {
  vi.spyOn(Date, "now").mockReturnValue(NOON);
  renderApp(<QuotaBars windows={[quota({ unlimited: true, resetsAt: "2026-10-27T11:00:00Z" })]} />);
  expect(screen.getByText("Unlimited")).toBeTruthy();
  expect(screen.getByText("now")).toBeTruthy();
  expect(
    screen.getByText("Reset on October 27, 2026 11:00 AM. Waiting for a new reading."),
  ).toBeTruthy();
  expect(screen.queryByText(/resets in/)).toBeNull();
});

test("the spoken value joins the percent left and the countdown", () => {
  vi.spyOn(Date, "now").mockReturnValue(NOON);
  expect(quotaValueText(testI18n.t, quota({ usedPercent: 125 }))).toBe("0% left");
  expect(quotaValueText(testI18n.t, quota({ resetsAt: "2026-11-02T16:00:00Z" }))).toBe(
    "60% left, resets in 6d 4h",
  );
});

test("every account reserves the same countdown and pin columns", () => {
  vi.spyOn(Date, "now").mockReturnValue(NOON);
  const short = renderApp(
    <QuotaBars onPin={vi.fn()} windows={[quota({ resetsAt: "2026-10-27T12:05:00Z" })]} />,
  );
  const long = renderApp(
    <QuotaBars
      onPin={vi.fn()}
      // Availability-only credits have no pin button; the column stays.
      windows={[quota({ key: "credits", paid: true, resetsAt: "2026-11-20T11:00:00Z" })]}
    />,
  );
  const plain = renderApp(<QuotaBars windows={[quota()]} />);
  const column = (view: typeof short) =>
    (view.container.querySelector("[role='list']") as HTMLElement).style.getPropertyValue(
      "--quota-reset-width",
    );
  const pinnable = (view: typeof short) =>
    view.container.querySelector("[role='list']")?.hasAttribute("data-pinnable");
  expect(column(short)).toBe("7ch");
  expect(column(long)).toBe("7ch");
  expect(column(plain)).toBe("7ch");
  expect([pinnable(short), pinnable(long), pinnable(plain)]).toEqual([true, true, false]);
  expect(within(long.container).queryByRole("button")).toBeNull();
});

test("the countdown column fits the longest countdown of each language", async () => {
  expect(resetColumnWidth(testI18n.t)).toBe(7);
  for (const [locale, messages, width] of [
    ["de-DE", german, 13],
    // Full-width characters take two columns each.
    ["ja-JP", japanese, 11],
  ] as const) {
    const i18n = createInstance();
    await i18n.init({
      lng: locale,
      resources: { [locale]: { translation: messages } },
      interpolation: { escapeValue: false },
    });
    expect(resetColumnWidth(i18n.t)).toBe(width);
  }
});

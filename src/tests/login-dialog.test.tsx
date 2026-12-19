import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vite-plus/test";
import LoginDialog from "@/features/connections/LoginDialog";
import type { DashboardState, LoginStart } from "@/features/desktop/contracts";
import { previewState } from "@/features/desktop/fixtures";
import { account, deferred, renderApp } from "./helpers";

const native = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: native.invoke }));

const started: LoginStart = {
  sessionId: "session",
  provider: "claude",
  url: "https://example.com/login",
  acceptsManualCode: true,
};
beforeEach(() => {
  window.__TAURI_INTERNALS__ = {};
  native.invoke.mockReset();
});

it("submits a manual code to the existing waiter and completes once", async () => {
  const user = userEvent.setup();
  const finished = deferred<DashboardState>();
  native.invoke.mockImplementation((command: string) =>
    command === "start_login"
      ? Promise.resolve(started)
      : command === "finish_login"
        ? finished.promise
        : Promise.resolve(),
  );
  const connected = vi.fn();
  const close = vi.fn();
  renderApp(
    <LoginDialog
      provider="claude"
      open
      onOpenChange={close}
      onConnected={connected}
      renew={account()}
    />,
  );
  const input = await screen.findByRole("textbox");
  await user.type(input, " code#state ");
  await user.click(screen.getByRole("button", { name: "Use code" }));
  expect(native.invoke).toHaveBeenCalledWith("submit_login_code", {
    sessionId: "session",
    code: "code#state",
  });
  expect(native.invoke.mock.calls.filter(([command]) => command === "finish_login")).toHaveLength(
    1,
  );
  expect(connected).not.toHaveBeenCalled();
  vi.useFakeTimers();
  await act(async () => finished.resolve(previewState));
  expect(connected).toHaveBeenCalledExactlyOnceWith(previewState);
  await act(async () => vi.advanceTimersByTime(900));
  expect(close).toHaveBeenCalledWith(false);
});

it("cancels an active login and ignores its late completion", async () => {
  const finished = deferred<DashboardState>();
  native.invoke.mockImplementation((command: string) =>
    command === "start_login"
      ? Promise.resolve(started)
      : command === "finish_login"
        ? finished.promise
        : Promise.resolve(),
  );
  const connected = vi.fn();
  const view = renderApp(
    <LoginDialog provider="claude" open onOpenChange={vi.fn()} onConnected={connected} />,
  );
  await screen.findByRole("textbox");
  view.unmount();
  await waitFor(() =>
    expect(native.invoke).toHaveBeenCalledWith("cancel_login", { sessionId: "session" }),
  );
  await act(async () => finished.resolve(previewState));
  expect(connected).not.toHaveBeenCalled();
});

it("cancels a login that finishes starting after the dialog closed", async () => {
  const start = deferred<LoginStart>();
  native.invoke.mockImplementation((command: string) =>
    command === "start_login" ? start.promise : Promise.resolve(),
  );
  const view = renderApp(
    <LoginDialog provider="claude" open onOpenChange={vi.fn()} onConnected={vi.fn()} />,
  );
  await waitFor(() =>
    expect(native.invoke).toHaveBeenCalledWith("start_login", { provider: "claude" }),
  );
  view.unmount();
  await act(async () => start.resolve(started));
  expect(native.invoke).toHaveBeenCalledWith("cancel_login", { sessionId: "session" });
  expect(native.invoke.mock.calls.some(([command]) => command === "finish_login")).toBe(false);
});

it("shows setup failures and lets the user retry or close", async () => {
  const user = userEvent.setup();
  native.invoke.mockRejectedValue(new Error("Callback unavailable"));
  const close = vi.fn();
  renderApp(<LoginDialog provider="claude" open onOpenChange={close} onConnected={vi.fn()} />);
  expect(await screen.findByText("Callback unavailable")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Close" }));
  expect(close).toHaveBeenCalledWith(false);
});

it("keeps manual submission errors visible and cancels the waiter on dismissal", async () => {
  const user = userEvent.setup();
  const finished = deferred<DashboardState>();
  native.invoke.mockImplementation((command: string) => {
    if (command === "start_login") return Promise.resolve(started);
    if (command === "finish_login") return finished.promise;
    if (command === "submit_login_code") return Promise.reject("Code rejected");
    return Promise.resolve();
  });
  const view = renderApp(
    <LoginDialog provider="claude" open onOpenChange={vi.fn()} onConnected={vi.fn()} />,
  );
  await user.type(await screen.findByRole("textbox"), "code");
  await user.click(screen.getByRole("button", { name: "Use code" }));
  expect(await screen.findByText("Code rejected")).toBeTruthy();
  view.unmount();
  await act(async () => finished.reject("Cancelled"));
  expect(native.invoke).toHaveBeenCalledWith("cancel_login", { sessionId: "session" });
});

it("displays and copies a device code without offering manual OAuth entry", async () => {
  const user = userEvent.setup();
  const finished = deferred<DashboardState>();
  native.invoke.mockImplementation((command: string) =>
    command === "start_login"
      ? Promise.resolve({
          ...started,
          provider: "copilot",
          userCode: "ABCD-1234",
          acceptsManualCode: false,
        })
      : finished.promise,
  );
  renderApp(<LoginDialog provider="copilot" open onOpenChange={vi.fn()} onConnected={vi.fn()} />);
  await user.click(await screen.findByRole("button", { name: "ABCD-1234" }));
  expect(await navigator.clipboard.readText()).toBe("ABCD-1234");
  expect(screen.queryByRole("textbox")).toBeNull();
});

it("offers the code page next to the browser redirect", async () => {
  native.invoke.mockImplementation((command: string) =>
    command === "start_login"
      ? Promise.resolve({ ...started, manualUrl: "https://example.com/code" })
      : new Promise(() => {}),
  );
  renderApp(<LoginDialog provider="claude" open onOpenChange={vi.fn()} onConnected={vi.fn()} />);
  const link = await screen.findByRole("link", { name: "Show a code to paste instead" });
  expect(link.getAttribute("href")).toBe("https://example.com/code");
  expect(screen.getByText(/The app receives the result on this Mac/)).toBeTruthy();
});

it("asks for a pasted code when the callback port is busy", async () => {
  native.invoke.mockImplementation((command: string) =>
    command === "start_login"
      ? Promise.resolve({
          ...started,
          url: "https://example.com/code",
          manualUrl: "https://example.com/code",
        })
      : new Promise(() => {}),
  );
  renderApp(<LoginDialog provider="claude" open onOpenChange={vi.fn()} onConnected={vi.fn()} />);
  expect(await screen.findByText(/Another app is using the sign-in port/)).toBeTruthy();
  expect(screen.getByRole("textbox", { name: "Paste the code from the page" })).toBeTruthy();
  expect(screen.queryByRole("link", { name: "Show a code to paste instead" })).toBeNull();
});

it("does not start a closed dialog", () => {
  renderApp(
    <LoginDialog provider="claude" open={false} onOpenChange={vi.fn()} onConnected={vi.fn()} />,
  );
  expect(native.invoke).not.toHaveBeenCalled();
});

const cliAccount = account({
  provider: "antigravity",
  sourceLocator: "cli/antigravity/person@example.test",
  status: "needs_login",
});

function commandsCalled(): string[] {
  return native.invoke.mock.calls.map(([command]) => command as string);
}

it("offers the signed-in Antigravity CLI account and adds it without a browser sign-in", async () => {
  const user = userEvent.setup();
  const connecting = deferred<DashboardState>();
  native.invoke.mockImplementation((command: string) => {
    if (command === "antigravity_cli_status") {
      return Promise.resolve({ installed: true, signedIn: true, account: "person@example.test" });
    }
    if (command === "connect_antigravity_cli") return connecting.promise;
    return Promise.reject(new Error(`unexpected ${command}`));
  });
  const connected = vi.fn();
  const close = vi.fn();
  renderApp(
    <LoginDialog provider="antigravity" open onOpenChange={close} onConnected={connected} />,
  );
  expect(await screen.findByText(/Antigravity CLI is already signed in/)).toBeTruthy();
  expect(screen.getByText("person@example.test")).toBeTruthy();
  expect(commandsCalled()).toEqual(["antigravity_cli_status"]);
  await user.click(screen.getByRole("button", { name: "Use the CLI account" }));
  expect(await screen.findByText("Waiting for Antigravity…")).toBeTruthy();
  expect(commandsCalled()).toEqual(["antigravity_cli_status", "connect_antigravity_cli"]);
  vi.useFakeTimers();
  await act(async () => connecting.resolve(previewState));
  expect(connected).toHaveBeenCalledExactlyOnceWith(previewState);
  expect(screen.getByText("Connected")).toBeTruthy();
  await act(async () => vi.advanceTimersByTime(900));
  expect(close).toHaveBeenCalledWith(false);
  expect(commandsCalled()).not.toContain("start_login");
});

it("still signs in with the browser when the user prefers it to the CLI account", async () => {
  const user = userEvent.setup();
  native.invoke.mockImplementation((command: string) => {
    if (command === "antigravity_cli_status") {
      return Promise.resolve({ installed: true, signedIn: true });
    }
    if (command === "start_login") return Promise.resolve({ ...started, provider: "antigravity" });
    return new Promise(() => {});
  });
  renderApp(
    <LoginDialog provider="antigravity" open onOpenChange={vi.fn()} onConnected={vi.fn()} />,
  );
  await user.click(await screen.findByRole("button", { name: "Sign in with the browser" }));
  expect(await screen.findByText("Waiting for Antigravity…")).toBeTruthy();
  expect(screen.getByText(/Sign in with Google in the browser/)).toBeTruthy();
  expect(native.invoke).toHaveBeenCalledWith("start_login", { provider: "antigravity" });
  expect(commandsCalled()).not.toContain("connect_antigravity_cli");
});

it.each([
  ["is signed out", () => Promise.resolve({ installed: true, signedIn: false })],
  ["is not installed", () => Promise.resolve({ installed: false, signedIn: false })],
  ["cannot be asked", () => Promise.reject(new Error("spawn failed"))],
])("opens the browser sign-in right away when the CLI %s", async (_, status) => {
  native.invoke.mockImplementation((command: string) => {
    if (command === "antigravity_cli_status") return status();
    if (command === "start_login") return Promise.resolve({ ...started, provider: "antigravity" });
    return new Promise(() => {});
  });
  renderApp(
    <LoginDialog provider="antigravity" open onOpenChange={vi.fn()} onConnected={vi.fn()} />,
  );
  expect(await screen.findByText(/Sign in with Google in the browser/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Use the CLI account" })).toBeNull();
  expect(screen.queryByText("spawn failed")).toBeNull();
});

it("renews a CLI account through the CLI and shows why it failed", async () => {
  const user = userEvent.setup();
  native.invoke.mockImplementation((command: string) =>
    command === "connect_antigravity_cli"
      ? Promise.reject("The Antigravity CLI is signed out. Run `agy login` in a terminal.")
      : Promise.reject(new Error(`unexpected ${command}`)),
  );
  const close = vi.fn();
  renderApp(
    <LoginDialog
      provider="antigravity"
      open
      onOpenChange={close}
      onConnected={vi.fn()}
      renew={cliAccount}
    />,
  );
  expect(await screen.findByText(/Run `agy login` in a terminal/)).toBeTruthy();
  // No browser page opens for a login the app does not hold.
  expect(commandsCalled()).toEqual(["connect_antigravity_cli"]);
  await user.click(screen.getByRole("button", { name: "Close" }));
  expect(close).toHaveBeenCalledWith(false);
});

it("asks about the CLI again each time the dialog opens", async () => {
  const user = userEvent.setup();
  native.invoke.mockImplementation((command: string) => {
    if (command === "antigravity_cli_status") {
      return Promise.resolve({ installed: true, signedIn: true });
    }
    if (command === "start_login") return Promise.resolve({ ...started, provider: "antigravity" });
    return new Promise(() => {});
  });
  const dialog = (open: boolean) => (
    <LoginDialog provider="antigravity" open={open} onOpenChange={vi.fn()} onConnected={vi.fn()} />
  );
  const view = renderApp(dialog(true));
  await user.click(await screen.findByRole("button", { name: "Sign in with the browser" }));
  await screen.findByText("Waiting for Antigravity…");
  view.rerender(dialog(false));
  await waitFor(() =>
    expect(native.invoke).toHaveBeenCalledWith("cancel_login", { sessionId: "session" }),
  );
  view.rerender(dialog(true));
  expect(await screen.findByRole("button", { name: "Use the CLI account" })).toBeTruthy();
  expect(commandsCalled().filter((command) => command === "start_login")).toHaveLength(1);
});

it("does not start anything when the dialog closes during the CLI check", async () => {
  const status = deferred<{ installed: boolean; signedIn: boolean }>();
  native.invoke.mockImplementation((command: string) =>
    command === "antigravity_cli_status" ? status.promise : Promise.resolve(started),
  );
  const view = renderApp(
    <LoginDialog provider="antigravity" open onOpenChange={vi.fn()} onConnected={vi.fn()} />,
  );
  await waitFor(() => expect(commandsCalled()).toEqual(["antigravity_cli_status"]));
  view.unmount();
  await act(async () => status.resolve({ installed: true, signedIn: false }));
  expect(commandsCalled()).toEqual(["antigravity_cli_status"]);
});

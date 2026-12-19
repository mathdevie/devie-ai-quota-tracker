"use client";

import { Check, Copy, ExternalLink, LoaderCircle } from "lucide-react";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type {
  AntigravityCliStatus,
  DashboardState,
  LoginStart,
  Provider,
  ProviderConnection,
} from "@/features/desktop/contracts";
import {
  antigravityCliStatus,
  cancelLogin,
  connectAntigravityCli,
  finishLogin,
  startLogin,
  submitLoginCode,
} from "@/features/desktop/desktop";
import { accountLabel, isCliAccount, PROVIDER_NAMES } from "./labels";
import Button from "@/ui/Button";
import Dialog from "@/ui/Dialog";
import Field from "@/ui/Field";
import Input from "@/ui/Input";
import InputGroup from "@/ui/InputGroup";
import styles from "./LoginDialog.module.scss";
import ProviderIcon from "@/features/app-shell/ProviderIcon";

/**
 * `checking` looks for a signed-in Antigravity CLI and `choosing` offers its
 * account; `connecting` reads the quota through it. The others are the
 * browser sign-in.
 */
type Phase = "checking" | "choosing" | "connecting" | "starting" | "waiting" | "done" | "error";
/** How the account is added: a browser sign-in, or the Antigravity CLI's own login. */
type Method = "browser" | "cli";

function errorMessage(reason: unknown): string {
  return reason instanceof Error ? reason.message : String(reason);
}

export default function LoginDialog({
  provider,
  open,
  renew,
  onOpenChange,
  onConnected,
}: {
  provider: Provider;
  open: boolean;
  /** The account to renew: the title and a hint ask for the same account. */
  renew?: ProviderConnection;
  onOpenChange: (open: boolean) => void;
  onConnected: (state: DashboardState) => void;
}) {
  const { t } = useTranslation();
  const [phase, setPhase] = useState<Phase>("starting");
  // Absent until the user picks, or when there is nothing to pick.
  const [method, setMethod] = useState<Method>();
  const [cli, setCli] = useState<AntigravityCliStatus>();
  const [start, setStart] = useState<LoginStart>();
  const [error, setError] = useState<string>();
  const [code, setCode] = useState("");
  const [copied, setCopied] = useState(false);
  const sessionRef = useRef<string>(undefined);
  // Refs, so new callbacks on each render do not restart the sign-in.
  const onConnectedRef = useRef(onConnected);
  const onOpenChangeRef = useRef(onOpenChange);
  useEffect(() => {
    onConnectedRef.current = onConnected;
    onOpenChangeRef.current = onOpenChange;
  });

  // A closed dialog forgets the choice: the next opening asks again.
  const [wasOpen, setWasOpen] = useState(open);
  if (wasOpen !== open) {
    setWasOpen(open);
    if (!open) setMethod(undefined);
  }

  // A CLI account is renewed through the CLI: the app holds no login to renew.
  const renewsCli = renew !== undefined && isCliAccount(renew);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    let closeTimer: number | undefined;
    const chosen = method ?? (renewsCli ? "cli" : undefined);
    const mayOfferCli = chosen === undefined && provider === "antigravity";
    setPhase(mayOfferCli ? "checking" : chosen === "cli" ? "connecting" : "starting");
    setStart(undefined);
    setError(undefined);
    setCode("");
    setCopied(false);

    const connected = (state: DashboardState) => {
      setPhase("done");
      onConnectedRef.current(state);
      closeTimer = window.setTimeout(() => onOpenChangeRef.current(false), 900);
    };

    void (async () => {
      try {
        if (mayOfferCli) {
          // A CLI that cannot be asked is the same as no CLI: sign in with the browser.
          const status = await antigravityCliStatus().catch(() => undefined);
          if (cancelled) return;
          if (status?.signedIn) {
            setCli(status);
            setPhase("choosing");
            return;
          }
          setPhase("starting");
        }
        if (chosen === "cli") {
          const state = await connectAntigravityCli();
          if (cancelled) return;
          connected(state);
          return;
        }
        const started = await startLogin(provider);
        if (cancelled) {
          void cancelLogin(started.sessionId);
          return;
        }
        sessionRef.current = started.sessionId;
        setStart(started);
        setPhase("waiting");
        const state = await finishLogin(started.sessionId);
        if (cancelled) return;
        sessionRef.current = undefined;
        connected(state);
      } catch (reason) {
        if (cancelled) return;
        sessionRef.current = undefined;
        setError(errorMessage(reason));
        setPhase("error");
      }
    })();

    return () => {
      cancelled = true;
      if (closeTimer !== undefined) window.clearTimeout(closeTimer);
      const session = sessionRef.current;
      sessionRef.current = undefined;
      if (session) void cancelLogin(session);
    };
  }, [open, provider, method, renewsCli]);

  async function handleManualCode(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const session = sessionRef.current;
    if (!session || !code.trim()) return;
    setPhase("starting");
    try {
      await submitLoginCode(session, code.trim());
      // The original finishLogin waiter owns completion and cancellation.
    } catch (reason) {
      if (sessionRef.current !== session) return;
      setError(errorMessage(reason));
      setPhase("error");
    }
  }

  async function copyUserCode() {
    if (!start?.userCode) return;
    try {
      await navigator.clipboard.writeText(start.userCode);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // Clipboard unavailable
    }
  }

  const name = PROVIDER_NAMES[provider];
  // The callback port was busy: only a pasted code can finish this sign-in.
  const manualOnly = start?.manualUrl !== undefined && start.manualUrl === start.url;

  return (
    <Dialog.Root onOpenChange={onOpenChange} open={open} size="sm">
      <Dialog.Portal>
        <Dialog.Backdrop />
        <Dialog.Popup data-app-dialog>
          <Dialog.Header>
            <Dialog.Title>
              <span className={styles.title}>
                <ProviderIcon provider={provider} size={18} />
                {renew ? t("Login.RenewTitle", { name }) : t("Login.Title", { name })}
              </span>
            </Dialog.Title>
          </Dialog.Header>
          <Dialog.Body data-app-dialog-body>
            <div className={styles.body}>
              {phase === "checking" && (
                <p className={styles.status}>
                  <LoaderCircle className={styles.spinning} size={16} />
                </p>
              )}

              {phase === "choosing" && (
                <>
                  <p className={styles.hint}>{t("Login.Cli.Hint")}</p>
                  {cli?.account && <p className={styles.account}>{cli.account}</p>}
                  <div className={styles.choices}>
                    <Button onClick={() => setMethod("cli")} size="sm">
                      {t("Login.Cli.Use")}
                    </Button>
                    <Button onClick={() => setMethod("browser")} size="sm" variant="secondary">
                      {t("Login.Cli.Browser")}
                    </Button>
                  </div>
                </>
              )}

              {phase === "connecting" && (
                <p className={styles.status}>
                  <LoaderCircle className={styles.spinning} size={16} />
                  {t("Login.WaitingFor", { name })}
                </p>
              )}

              {phase === "starting" && (
                <p className={styles.status}>
                  <LoaderCircle className={styles.spinning} size={16} />
                  {t("Login.OpeningBrowser")}
                </p>
              )}

              {phase === "waiting" && start && (
                <>
                  {renew && (
                    <p className={styles.hint}>
                      {t("Login.RenewHint", { account: accountLabel(renew) })}
                    </p>
                  )}
                  <p className={styles.hint}>
                    {manualOnly ? t("Login.ManualOnlyHint") : t(`Login.Hint.${provider}`)}
                  </p>
                  {start.userCode && (
                    <button
                      className={styles.userCode}
                      onClick={() => void copyUserCode()}
                      type="button"
                    >
                      <span>{start.userCode}</span>
                      {copied ? <Check size={14} /> : <Copy size={14} />}
                    </button>
                  )}
                  <p className={styles.status}>
                    <LoaderCircle className={styles.spinning} size={16} />
                    {t("Login.WaitingFor", { name })}
                  </p>
                  <a className={styles.link} href={start.url} rel="noreferrer" target="_blank">
                    <ExternalLink size={13} />
                    {t("Login.OpenPageAgain")}
                  </a>
                  {start.acceptsManualCode && (
                    <form className={styles.manual} onSubmit={handleManualCode}>
                      <Field.Root>
                        <Field.Label>
                          {manualOnly ? t("Login.PasteCodeOnly") : t("Login.PasteCode")}
                        </Field.Label>
                        <InputGroup.Root>
                          <Input
                            autoComplete="off"
                            onChange={(event) => setCode(event.target.value)}
                            placeholder={t("Login.CodePlaceholder")}
                            spellCheck={false}
                            value={code}
                          />
                          <Button
                            disabled={!code.trim()}
                            size="sm"
                            type="submit"
                            variant="secondary"
                          >
                            {t("Login.UseCode")}
                          </Button>
                        </InputGroup.Root>
                      </Field.Root>
                      {start.manualUrl && !manualOnly && (
                        <a
                          className={styles.link}
                          href={start.manualUrl}
                          rel="noreferrer"
                          target="_blank"
                        >
                          <ExternalLink size={13} />
                          {t("Login.OpenCodePage")}
                        </a>
                      )}
                    </form>
                  )}
                </>
              )}

              {phase === "done" && (
                <p className={styles.success}>
                  <Check size={16} />
                  {t("Login.Connected")}
                </p>
              )}

              {phase === "error" && <p className={styles.error}>{error}</p>}
            </div>
          </Dialog.Body>
          <Dialog.Footer>
            {phase === "error" ? (
              <>
                <Button onClick={() => onOpenChange(false)} size="sm" variant="naked">
                  {t("Common.Close")}
                </Button>
                <Button
                  onClick={() => {
                    onOpenChange(false);
                    window.setTimeout(() => onOpenChange(true), 50);
                  }}
                  size="sm"
                >
                  {t("Common.TryAgain")}
                </Button>
              </>
            ) : (
              <Button
                disabled={phase === "done"}
                onClick={() => onOpenChange(false)}
                size="sm"
                variant="naked"
              >
                {t("Common.Cancel")}
              </Button>
            )}
          </Dialog.Footer>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

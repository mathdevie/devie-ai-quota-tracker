import {
  BellRing,
  Ellipsis,
  LogIn,
  Pencil,
  Power,
  RefreshCw,
  SlidersHorizontal,
  Trash2,
  Zap,
} from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { ProviderConnection } from "@/features/desktop/contracts";
import { formatAgo, formatDateTime } from "@/helpers/date";
import { PROVIDER_NAMES, summaryLabel, summaryName, visibleWindows } from "./labels";
import Badge from "@/ui/Badge";
import Button from "@/ui/Button";
import Menu from "@/ui/Menu";
import CodexResetsNews from "./CodexResetsNews";
import styles from "./ConnectionCard.module.scss";
import IconTip from "@/features/app-shell/IconTip";
import ProviderIcon from "@/features/app-shell/ProviderIcon";
import QuotaBars from "./QuotaBars";
import ResetCredits from "./ResetCredits";

/** Mounts when the tooltip opens, so "ago" counts from that moment. */
function StaleTip({ updatedAt }: { updatedAt: string }) {
  const { t, i18n } = useTranslation();
  const [now] = useState(() => Date.now());
  return t("Connection.StaleTip", {
    ago: formatAgo(updatedAt, i18n.language, now),
  });
}

/** The "Stale" badge; its tooltip says when the bars were last updated. */
export function StaleBadge({ connection }: { connection: ProviderConnection }) {
  const { t } = useTranslation();
  const label = t("Connection.Status.Stale");
  if (!connection.lastUpdatedAt) return <Badge variant="warning">{label}</Badge>;
  return (
    <IconTip label={<StaleTip updatedAt={connection.lastUpdatedAt} />}>
      <Badge tabIndex={0} variant="warning">
        {label}
      </Badge>
    </IconTip>
  );
}

/**
 * "Last read 3 hours ago", above the saved bars of a signed-out account: the
 * numbers stay on screen, so the reader must know how old they are.
 */
export function LastRead({
  connection,
  className,
}: {
  connection: ProviderConnection;
  className?: string;
}) {
  const { t, i18n } = useTranslation();
  if (connection.status !== "needs_login" || !connection.lastUpdatedAt) return null;
  return (
    <p className={className} title={formatDateTime(connection.lastUpdatedAt, i18n.language)}>
      {t("Connection.LastRead", { ago: formatAgo(connection.lastUpdatedAt, i18n.language) })}
    </p>
  );
}

/** Renews an account whose saved login stopped working. The tooltip gives the reason. */
export function SignInButton({
  connection,
  onSignIn,
}: {
  connection: ProviderConnection;
  onSignIn: (connection: ProviderConnection) => void;
}) {
  const { t } = useTranslation();
  return (
    <IconTip label={connection.lastError ?? t("Connection.SignInNeededTip")} side="top">
      <Button
        aria-label={t("Connection.SignInTo", { name: summaryName(connection) })}
        onClick={() => onSignIn(connection)}
        size="sm"
        variant="secondary"
      >
        <LogIn size={13} />
        {t("Connection.SignIn")}
      </Button>
    </IconTip>
  );
}

/** The status of an account that is not ready. With `onSignIn`, a needed sign-in is a button. */
export function StatusBadge({
  connection,
  onSignIn,
}: {
  connection: ProviderConnection;
  onSignIn?: (connection: ProviderConnection) => void;
}) {
  const { t } = useTranslation();
  if (connection.status === "ready") return null;
  if (connection.status === "stale") {
    return <StaleBadge connection={connection} />;
  }
  if (connection.status === "needs_login") {
    if (onSignIn) {
      return <SignInButton connection={connection} onSignIn={onSignIn} />;
    }
    return <Badge variant="warning">{t("Connection.Status.SignInNeeded")}</Badge>;
  }
  return <Badge variant="danger">{t("Connection.Status.Error")}</Badge>;
}

export interface ConnectionActions {
  onRefresh?: (id: string) => void;
  /** Opens the sign-in flow that renews the saved login of the account. */
  onSignIn?: (connection: ProviderConnection) => void;
  onRename?: (connection: ProviderConnection) => void;
  /** Opens the dialog that shows or hides the quota bars of the card. */
  onBars?: (connection: ProviderConnection) => void;
  onAlerts?: (connection: ProviderConnection) => void;
  onAutoPing?: (connection: ProviderConnection) => void;
  onEnabledChange?: (id: string, enabled: boolean) => void;
  onRemove?: (id: string) => void;
  /** Codex only: spends one reset credit. Resolves to true on success. */
  onUseReset?: (id: string, creditId: string) => Promise<boolean>;
}

/** "On" or "Off" at the end of a menu item. */
function MenuState({ on }: { on: boolean }) {
  const { t } = useTranslation();
  return (
    <span className={styles.menuState} data-on={on || undefined}>
      {on ? t("Connection.Menu.On") : t("Connection.Menu.Off")}
    </span>
  );
}

/** True when at least one alert is on. */
function alertsOn(connection: ProviderConnection): boolean {
  return Object.values(connection.alerts).some(Boolean);
}

/** Alert and Quota Optimizer shortcuts: an active one always shows, an inactive one on hover. */
function FeatureFlags({
  connection,
  onAlerts,
  onAutoPing,
}: {
  connection: ProviderConnection;
  onAlerts?: (connection: ProviderConnection) => void;
  onAutoPing?: (connection: ProviderConnection) => void;
}) {
  const { t } = useTranslation();
  const alerts = alertsOn(connection);
  const optimizer = connection.autoPing.enabled;
  return (
    <div className={styles.flags}>
      {onAlerts && (
        <IconTip label={t("Connection.Menu.Alerts")}>
          <button
            aria-label={t("Connection.Menu.Alerts")}
            aria-pressed={alerts}
            className={styles.flag}
            data-active={alerts || undefined}
            onClick={() => onAlerts(connection)}
            type="button"
          >
            <BellRing size={13} />
          </button>
        </IconTip>
      )}
      {onAutoPing && (
        <IconTip label={t("Connection.Menu.AutoPing")}>
          <button
            aria-label={t("Connection.Menu.AutoPing")}
            aria-pressed={optimizer}
            className={styles.flag}
            data-active={optimizer || undefined}
            onClick={() => onAutoPing(connection)}
            type="button"
          >
            <Zap size={13} />
          </button>
        </IconTip>
      )}
    </div>
  );
}

/** The "three dots" menu with every action for one account. */
export function ConnectionMenu({
  connection,
  busy = false,
  onRefresh,
  onRename,
  onBars,
  onAlerts,
  onAutoPing,
  onEnabledChange,
  onRemove,
}: { connection: ProviderConnection; busy?: boolean } & ConnectionActions) {
  const { t } = useTranslation();
  const name = summaryName(connection);
  return (
    <Menu.Root>
      <IconTip label={t("Connection.MoreActions")}>
        <Menu.Trigger
          render={
            <Button
              aria-label={t("Connection.ActionsFor", { name })}
              disabled={busy}
              size="sm"
              variant="icon-naked"
            />
          }
        >
          <Ellipsis size={15} />
        </Menu.Trigger>
      </IconTip>
      <Menu.Portal>
        <Menu.Positioner align="end" sideOffset={4}>
          <Menu.Popup className={styles.menu}>
            {onRename && (
              <Menu.Item onClick={() => onRename(connection)}>
                <Pencil size={14} />
                {t("Connection.Menu.Rename")}
              </Menu.Item>
            )}
            {onBars && connection.windows.length > 0 && (
              <Menu.Item onClick={() => onBars(connection)}>
                <SlidersHorizontal size={14} />
                {t("Connection.Menu.Bars")}
              </Menu.Item>
            )}
            {onAlerts && (
              <Menu.Item onClick={() => onAlerts(connection)}>
                <BellRing size={14} />
                {t("Connection.Menu.Alerts")}
                <MenuState on={alertsOn(connection)} />
              </Menu.Item>
            )}
            {onAutoPing && (
              <Menu.Item onClick={() => onAutoPing(connection)}>
                <Zap size={14} />
                {t("Connection.Menu.AutoPing")}
                <MenuState on={connection.autoPing.enabled} />
              </Menu.Item>
            )}
            {onRefresh && (
              <Menu.Item onClick={() => onRefresh(connection.id)}>
                <RefreshCw size={14} />
                {t("Connection.Menu.Refresh")}
              </Menu.Item>
            )}
            {onEnabledChange && (
              <Menu.Item onClick={() => onEnabledChange(connection.id, !connection.enabled)}>
                <Power size={14} />
                {connection.enabled ? t("Connection.Menu.Disable") : t("Connection.Menu.Enable")}
              </Menu.Item>
            )}
            {onRemove && (
              <>
                <Menu.Separator />
                <Menu.Item className={styles.dangerItem} onClick={() => onRemove(connection.id)}>
                  <Trash2 size={14} />
                  {t("Connection.Menu.Remove")}
                </Menu.Item>
              </>
            )}
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

/** One account on the Quota page. The menu bar popover uses `PopoverRow`. */
export default function ConnectionCard({
  connection,
  busy = false,
  ...actions
}: {
  connection: ProviderConnection;
  busy?: boolean;
} & ConnectionActions) {
  const { t } = useTranslation();
  const hasActions = Object.values(actions).some(Boolean);
  const plan = connection.identity?.plan;
  const windows = visibleWindows(connection);

  return (
    <article className={styles.card}>
      <header className={styles.header}>
        <ProviderIcon provider={connection.provider} size={24} />
        <div className={styles.identity}>
          <h2>{PROVIDER_NAMES[connection.provider]}</h2>
          <p>
            {summaryLabel(connection)}
            {plan && <span className={styles.plan}> ({plan})</span>}
          </p>
        </div>
        <StatusBadge connection={connection} onSignIn={actions.onSignIn} />
        {busy && <RefreshCw className={styles.spinning} size={13} />}
        <FeatureFlags
          connection={connection}
          onAlerts={actions.onAlerts}
          onAutoPing={actions.onAutoPing}
        />
        {hasActions && <ConnectionMenu busy={busy} connection={connection} {...actions} />}
      </header>

      {connection.provider === "codex" && <CodexResetsNews className={styles.news} />}
      {actions.onUseReset && (connection.resetCredits?.length ?? 0) > 0 && (
        <div className={styles.credits}>
          <ResetCredits connection={connection} onUseReset={actions.onUseReset} />
        </div>
      )}
      <div className={styles.body}>
        {windows.length > 0 ? (
          <>
            <LastRead className={styles.lastRead} connection={connection} />
            <QuotaBars windows={windows} />
          </>
        ) : (
          <p className={styles.empty}>
            {connection.windows.length > 0
              ? t("Connection.AllBarsHidden")
              : (connection.lastError ?? t("Connection.NoQuotaData"))}
          </p>
        )}
      </div>
    </article>
  );
}

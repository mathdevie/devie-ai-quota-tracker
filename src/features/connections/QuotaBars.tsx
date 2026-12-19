import type { TFunction } from "i18next";
import { Pin } from "lucide-react";
import { type CSSProperties, useId } from "react";
import { useTranslation } from "react-i18next";
import type { QuotaAmount, QuotaWindow } from "@/features/desktop/contracts";
import { formatDateTime } from "@/helpers/date";
import { hasReset, isCreditStatus } from "./labels";
import Tooltip from "@/ui/Tooltip";
import IconTip from "@/features/app-shell/IconTip";
import styles from "./QuotaBars.module.scss";

/**
 * The reset countdown; the full date shows on hover. `spoken` adds "resets in"
 * for a screen reader. Without it the countdown is visual only, and the meter
 * or the reset sentence beside it says the same.
 */
function ResetTime({ value, spoken = false }: { value?: string; spoken?: boolean }) {
  const { t, i18n } = useTranslation();
  const text = untilText(t, value);
  if (!value || !text) return <span aria-hidden className={styles.reset} />;
  const date = formatDateTime(value, i18n.language);
  const passed = hasReset({ resetsAt: value });
  return (
    <Tooltip.Root>
      <Tooltip.Trigger
        render={<span aria-hidden={!spoken || undefined} className={styles.reset} />}
      >
        {spoken && (
          <span className={styles.srOnly}>
            {passed ? t("Quota.Reset.Passed", { date }) : t("Bars.Resets", { time: text })}
          </span>
        )}
        <span aria-hidden={spoken || undefined}>{text}</span>
      </Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Positioner className={styles.resetTooltip} side="top" sideOffset={6}>
          <Tooltip.Popup>
            {passed ? t("Quota.Reset.Passed", { date }) : t("Quota.Reset.On", { date })}
          </Tooltip.Popup>
        </Tooltip.Positioner>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

/** "4h 13m", "6d 4h", or "now" for a past reset. Nothing for a missing or unreadable time. */
export function untilText(t: TFunction, value?: string): string | undefined {
  if (!value) return undefined;
  const time = Date.parse(value);
  if (Number.isNaN(time)) return undefined;
  const minutes = Math.round((time - Date.now()) / 60000);
  if (minutes <= 0) return t("Quota.Reset.Now");
  const days = Math.floor(minutes / 1440);
  const hours = Math.floor((minutes % 1440) / 60);
  const rest = minutes % 60;
  if (days > 0) return t("Quota.Reset.InDaysHours", { days, hours });
  if (hours > 0) return t("Quota.Reset.InHoursMinutes", { hours, minutes: rest });
  return t("Quota.Reset.InMinutes", { minutes: rest });
}

/** How wide a text renders, in `ch`: a full-width character takes two. */
function textWidth(text: string): number {
  let width = 0;
  for (const character of text) width += (character.codePointAt(0) ?? 0) > 0x2e7f ? 2 : 1;
  return width;
}

/**
 * The room the longest countdown of the language needs, in `ch`. Every
 * account reserves the same column, so the bars and percents of neighbors
 * end at the same place whatever each countdown says.
 */
export function resetColumnWidth(t: TFunction): number {
  return Math.max(
    textWidth(t("Quota.Reset.Now")),
    textWidth(t("Quota.Reset.InDaysHours", { days: 30, hours: 23 })),
    textWidth(t("Quota.Reset.InHoursMinutes", { hours: 23, minutes: 59 })),
    textWidth(t("Quota.Reset.InMinutes", { minutes: 59 })),
  );
}

/** One GitHub AI Credit is one US cent. */
const CENTS_PER_CREDIT = 0.01;

/** "677 / 1,500 credits · +12 over ($0.12)", "$600.34 / $600.00", "$12.50 left", "12 credits left", or "$3.00 spent" without a cap. */
function Amount({ amount, unlimited }: { amount?: QuotaAmount; unlimited?: boolean }) {
  const { t, i18n } = useTranslation();
  const currency = /^[A-Z]{3}$/.test(amount?.unit ?? "") ? amount?.unit : undefined;
  const format = (value: number, code = currency) =>
    new Intl.NumberFormat(
      i18n.language,
      code ? { style: "currency", currency: code } : { maximumFractionDigits: 0 },
    ).format(value);
  const overage = amount?.overage ?? 0;
  return (
    <span className={unlimited ? styles.spent : styles.amount}>
      {amount &&
        (unlimited && amount.used !== undefined
          ? t("Quota.Spent", { used: format(amount.used) })
          : amount.used === undefined
            ? t("Quota.Balance", {
                balance: currency
                  ? format(amount.total)
                  : `${format(amount.total)} ${amount.unit ?? ""}`.trim(),
              })
            : t("Quota.Amount", {
                used: format(amount.used),
                total: format(amount.total),
                unit: currency ? "" : (amount.unit ?? ""),
              }).trim())}
      {overage > 0 && (
        <span className={styles.overage}>
          {" · "}
          {t("Quota.Overage", { overage: format(overage) })}
          {amount?.unit === "credits" && ` (${format(overage * CENTS_PER_CREDIT, "USD")})`}
        </span>
      )}
    </span>
  );
}

export type QuotaLevel = "ok" | "warning" | "danger";

/** A known status without a measurable allowance must not show a percent. */
export function quotaStatusText(t: TFunction, window: QuotaWindow): string | undefined {
  if (window.unlimited) return t("Quota.Unlimited");
  if (isCreditStatus(window)) {
    return window.usedPercent >= 100 ? t("Quota.LimitReached") : t("Quota.Available");
  }
  return undefined;
}

/** Bars turn orange under 50% left and red under 25% left. */
export function quotaLevel(leftPercent: number): QuotaLevel {
  if (leftPercent < 25) return "danger";
  if (leftPercent < 50) return "warning";
  return "ok";
}

/** "24% left, resets in 4h 13m": what a screen reader says for one bar. */
export function quotaValueText(t: TFunction, window: QuotaWindow): string {
  const left = Math.max(0, Math.round(100 - window.usedPercent));
  const reset = untilText(t, window.resetsAt);
  const parts = [t("Bars.Left", { percent: left })];
  if (reset) parts.push(t("Bars.Resets", { time: reset }));
  return parts.join(", ");
}

/**
 * One line per quota window. The bar gives way first; the reset time is never
 * cut. Each line is a list item, and each bar a meter named by its label, so
 * a screen reader announces "Weekly, 72% left, resets in 4d 2h" as one value.
 */
export default function QuotaBars({
  windows,
  size = "md",
  pinnedKey,
  onPin,
}: {
  windows: QuotaWindow[];
  size?: "md" | "sm";
  /** The window the menu bar shows. Set `onPin` to let the user change it. */
  pinnedKey?: string;
  onPin?: (key: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const id = useId();
  const columns = { "--quota-reset-width": `${resetColumnWidth(t)}ch` } as CSSProperties;
  return (
    <div
      className={styles.bars}
      data-pinnable={onPin ? "" : undefined}
      data-size={size}
      role="list"
      style={columns}
    >
      {windows.map((window, index) => {
        const left = Math.max(0, Math.round(100 - window.usedPercent));
        const pinned = window.key === pinnedKey;
        const status = quotaStatusText(t, window);
        const pinLabel = pinned ? t("Quota.Pin.Shown") : t("Quota.Pin.Show");
        // A balance has no percent: the bar is decoration, the amount is the value.
        const balance = window.amount !== undefined && window.amount.used === undefined;
        // Past its reset, the saved percent is the one before the reset.
        const passed = !status && hasReset(window);
        const labelId = `${id}-${index}`;
        return (
          <div
            className={styles.window}
            data-level={passed ? "reset" : quotaLevel(left)}
            key={window.key}
            role="listitem"
          >
            <span aria-hidden className={styles.dot} />
            <span className={styles.label} id={labelId} title={window.label}>
              {window.label}
            </span>
            {status ? (
              <>
                <span className={styles.unlimited}>
                  {status}
                  {window.unlimited && window.amount?.used !== undefined && (
                    <Amount amount={window.amount} unlimited />
                  )}
                </span>
                <ResetTime spoken value={window.resetsAt} />
              </>
            ) : passed ? (
              <>
                <span aria-hidden className={styles.track} />
                <span className={styles.percent}>
                  <span className={styles.srOnly}>
                    {t("Quota.Reset.Passed", {
                      date: formatDateTime(window.resetsAt ?? "", i18n.language),
                    })}
                  </span>
                </span>
                <ResetTime value={window.resetsAt} />
              </>
            ) : (
              <>
                {balance ? (
                  <span aria-hidden className={styles.track}>
                    <span className={styles.fill} style={{ width: fillWidth(left) }} />
                  </span>
                ) : (
                  <span
                    aria-labelledby={labelId}
                    aria-valuemax={100}
                    aria-valuemin={0}
                    aria-valuenow={left}
                    aria-valuetext={quotaValueText(t, window)}
                    className={styles.track}
                    role="meter"
                  >
                    <span className={styles.fill} style={{ width: fillWidth(left) }} />
                  </span>
                )}
                <span aria-hidden className={styles.percent}>
                  {balance ? "" : `${left}%`}
                </span>
                <ResetTime spoken={balance} value={window.resetsAt} />
                {window.amount && <Amount amount={window.amount} />}
              </>
            )}
            {onPin && !isCreditStatus(window) && (
              <IconTip label={pinLabel}>
                <button
                  aria-label={pinLabel}
                  aria-pressed={pinned}
                  className={styles.pin}
                  onClick={() => onPin(window.key)}
                  type="button"
                >
                  <Pin fill={pinned ? "currentColor" : "none"} size={12} />
                </button>
              </IconTip>
            )}
          </div>
        );
      })}
    </div>
  );
}

/** A spent allowance keeps a short fill, so the red stays visible. */
function fillWidth(left: number): string {
  return left === 0 ? "8px" : `${Math.min(100, left)}%`;
}

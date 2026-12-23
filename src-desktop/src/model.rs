use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Claude,
    Codex,
    #[serde(rename = "gemini-cli")]
    Gemini,
    Antigravity,
    Copilot,
    Cursor,
}

impl Provider {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Gemini => "gemini-cli",
            Self::Antigravity => "antigravity",
            Self::Copilot => "copilot",
            Self::Cursor => "cursor",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            "gemini-cli" => Some(Self::Gemini),
            "antigravity" => Some(Self::Antigravity),
            "copilot" => Some(Self::Copilot),
            "cursor" => Some(Self::Cursor),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionStatus {
    Ready,
    Stale,
    NeedsLogin,
    Error,
}

impl ConnectionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Stale => "stale",
            Self::NeedsLogin => "needs_login",
            Self::Error => "error",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "ready" => Self::Ready,
            "stale" => Self::Stale,
            "needs_login" => Self::NeedsLogin,
            _ => Self::Error,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindow {
    pub key: String,
    pub label: String,
    pub used_percent: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<String>,
    /// True when the provider sets no cap on this window. `used_percent` is 0.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unlimited: bool,
    /// The absolute count behind the percent, when the provider gives one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<QuotaAmount>,
    /// True for a paid allowance past the plan (extra usage, credits). It
    /// never drives the menu bar, the sort, or the Quota Optimizer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paid: bool,
}

impl QuotaWindow {
    /// Credits with no visible balance report availability, not a percentage.
    /// `used_percent` is 0 while available, or 100 for an explicit spend block.
    pub fn is_credit_status(&self) -> bool {
        self.key == "credits" && self.paid && !self.unlimited && self.amount.is_none()
    }

    /// True once the reset time has passed: the saved percent describes the
    /// window before its reset, so it is no longer a reading to show. The
    /// interface says "now" from 30 seconds before, and so does this.
    pub fn has_reset(&self, now: chrono::DateTime<chrono::Utc>) -> bool {
        self.resets_at
            .as_deref()
            .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
            .is_some_and(|reset| reset.to_utc() - now < chrono::Duration::seconds(30))
    }
}

/// "677 of 1,500 credits, plus 12 over the cap".
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuotaAmount {
    /// Absent for a balance the provider only reports as "left". On an
    /// unlimited window, the spend so far.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<f64>,
    /// The cap. 0 and ignored on an unlimited window.
    pub total: f64,
    /// A short unit name ("credits", "requests") or an ISO currency ("USD").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Usage past the cap, billed extra. Absent when the provider allows none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overage: Option<f64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteIdentity {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_user_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConnection {
    pub id: String,
    pub provider: Provider,
    pub label: String,
    /// `oauth/<provider>/<account>` for an app sign-in, `cli/<provider>/<account>` for a CLI's.
    pub source_locator: String,
    pub enabled: bool,
    pub status: ConnectionStatus,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_updated_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// A name the user typed for this account. Shown instead of the identity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity: Option<RemoteIdentity>,
    pub alerts: ConnectionAlerts,
    pub auto_ping: AutoPingState,
    pub windows: Vec<QuotaWindow>,
    /// Keys of the quota windows the user hid on this account's card.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_windows: Vec<String>,
    /// Codex only: banked rate-limit reset credits the user can spend.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reset_credits: Vec<ResetCredit>,
}

/// One Codex reset credit. Spending it resets every window of the account.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResetCredit {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub granted_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionAlerts {
    pub low_quota: bool,
    pub reset_soon: bool,
    pub reset_happened: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AutoPingState {
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_ping_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(skip)]
    pub last_reset_key: Option<String>,
    #[serde(skip)]
    pub observed_reset_at: Option<String>,
    #[serde(skip)]
    pub last_attempt_at: Option<String>,
}

/// The quota window the menu bar item shows: one provider logo and one percent.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TraySummary {
    pub connection_id: String,
    pub window_key: String,
}

/// The CrabNebula Cloud release channel updates come from.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Nightly,
}

impl UpdateChannel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Nightly => "nightly",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "nightly" => Self::Nightly,
            _ => Self::Stable,
        }
    }
}
/// User preferences stored in the database.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    /// Whether the macOS menu bar item is visible.
    pub show_menu_bar_item: bool,
    /// None: the menu bar shows the window with the least quota left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tray_summary: Option<TraySummary>,
    #[serde(default)]
    pub update_channel: UpdateChannel,
    /// Whether anonymous usage events and crash reports go to PostHog.
    #[serde(default = "default_true")]
    pub telemetry_enabled: bool,
}

fn default_true() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            show_menu_bar_item: true,
            tray_summary: None,
            update_channel: UpdateChannel::Stable,
            telemetry_enabled: true,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DashboardState {
    pub mode: String,
    pub connections: Vec<ProviderConnection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refreshed_at: Option<String>,
    pub settings: AppSettings,
}

#[derive(Clone, Debug)]
pub struct NewConnection {
    pub id: String,
    pub provider: Provider,
    pub label: String,
    pub source_locator: String,
    pub identity: Option<RemoteIdentity>,
}

#[derive(Clone, Debug, Default)]
pub struct QuotaReading {
    /// Time of the provider observation, preserved when a cache serves it again.
    pub observed_at: Option<String>,
    /// True when serving the last successful observation after a provider failure.
    pub stale: bool,
    pub source: String,
    pub identity: Option<RemoteIdentity>,
    pub windows: Vec<QuotaWindow>,
    /// Codex only. `None` keeps the stored credits; `Some` replaces them.
    pub reset_credits: Option<Vec<ResetCredit>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antigravity_round_trips_as_a_separate_provider() {
        assert_eq!(Provider::Antigravity.as_str(), "antigravity");
        assert_eq!(
            serde_json::to_string(&Provider::Antigravity).unwrap(),
            "\"antigravity\""
        );
        assert_eq!(
            serde_json::from_str::<Provider>("\"antigravity\"").unwrap(),
            Provider::Antigravity
        );
        assert_eq!(
            Provider::from_db("antigravity"),
            Some(Provider::Antigravity)
        );
    }

    #[test]
    fn a_window_has_reset_once_its_time_passes_and_never_without_a_real_time() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-10-27T12:00:00Z")
            .unwrap()
            .to_utc();
        let window = |resets_at: Option<&str>| QuotaWindow {
            resets_at: resets_at.map(str::to_string),
            ..Default::default()
        };
        for passed in [
            "2026-10-27T11:00:00Z",
            "2026-10-27T12:00:00Z",
            "2026-10-27T14:00:29+02:00",
        ] {
            assert!(window(Some(passed)).has_reset(now), "{passed}");
        }
        for pending in [
            Some("2026-10-27T12:00:30Z"),
            Some("2026-10-28T12:00:00Z"),
            Some("soon"),
            Some(""),
            None,
        ] {
            assert!(!window(pending).has_reset(now), "{pending:?}");
        }
    }

    #[test]
    fn gemini_uses_the_interface_provider_id() {
        assert_eq!(Provider::Gemini.as_str(), "gemini-cli");
        assert_eq!(
            serde_json::to_string(&Provider::Gemini).expect("serialize"),
            "\"gemini-cli\""
        );
        assert_eq!(Provider::from_db("gemini-cli"), Some(Provider::Gemini));
    }
}

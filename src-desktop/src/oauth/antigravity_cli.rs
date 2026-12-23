//! The Antigravity CLI (`agy`) as a quota source. The app runs `agy usage
//! --json` and reads the quota summary it prints, so the account already
//! signed in to the CLI needs no browser sign-in here. The CLI keeps its own
//! login: the app never reads, copies, or renews its tokens.

use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::Value;

use super::{antigravity, connection_id, ErrorKind, ProviderError};
use crate::model::{NewConnection, Provider, ProviderConnection, QuotaReading, RemoteIdentity};

/// `cli/antigravity/<account>`: a connection the CLI reads, with no saved login.
const LOCATOR_PREFIX: &str = "cli/antigravity/";
/// The locator account when the CLI does not say who is signed in.
const UNKNOWN_ACCOUNT: &str = "default";
const BINARY: &str = "agy";
/// `agy usage` answers in about two seconds; a hung CLI must not stall a refresh.
const TIMEOUT: Duration = Duration::from_secs(20);
/// The summary is about 2 kB. Anything past this is not a quota answer.
const OUTPUT_LIMIT: u64 = 1024 * 1024;

/// What the sign-in dialog needs to offer the CLI account.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliStatus {
    pub installed: bool,
    pub signed_in: bool,
    /// The account email, when `agy login --status` names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

/// True for a connection that reads its quota through the CLI.
pub fn is_cli(connection: &ProviderConnection) -> bool {
    connection.provider == Provider::Antigravity
        && connection.source_locator.starts_with(LOCATOR_PREFIX)
}

/// The account a CLI connection was created for, when it was known.
fn expected_account(connection: &ProviderConnection) -> Option<&str> {
    connection
        .source_locator
        .strip_prefix(LOCATOR_PREFIX)
        .filter(|account| *account != UNKNOWN_ACCOUNT)
}

/// The connection record for the account the CLI is signed in to.
pub fn connection_for(account: Option<&str>) -> NewConnection {
    let locator = format!("{LOCATOR_PREFIX}{}", account.unwrap_or(UNKNOWN_ACCOUNT));
    NewConnection {
        id: connection_id(Provider::Antigravity.as_str(), &locator),
        provider: Provider::Antigravity,
        label: format!("Antigravity · {}", account.unwrap_or("CLI")),
        source_locator: locator,
        identity: account.map(|account| RemoteIdentity {
            provider_user_id: None,
            display_name: Some(account.to_string()),
            plan: None,
        }),
    }
}

/// Finds `agy`. A menu bar app starts without the shell's `PATH`, so the
/// usual install folders are checked too.
pub fn find_binary() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut folders: Vec<PathBuf> = std::env::split_paths(&path).collect();
    if let Some(home) = &home {
        folders.push(home.join(".local/bin"));
        folders.push(home.join("bin"));
    }
    folders.push(PathBuf::from("/opt/homebrew/bin"));
    folders.push(PathBuf::from("/usr/local/bin"));
    find_in(&folders)
}

fn find_in(folders: &[PathBuf]) -> Option<PathBuf> {
    folders
        .iter()
        .map(|folder| folder.join(BINARY))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

struct Output {
    success: bool,
    stdout: String,
    stderr: String,
}

fn unavailable() -> ProviderError {
    ProviderError::new(
        ErrorKind::Other,
        "The Antigravity CLI did not answer. Try again later.",
    )
}

/// Runs the CLI and waits for it, up to `timeout`. The output stays in memory
/// and never reaches an error message: it can name the account.
fn run(binary: &Path, arguments: &[&str], timeout: Duration) -> Result<Output, ProviderError> {
    let mut child = Command::new(binary)
        .args(arguments)
        // Not a project folder: the CLI must not treat the app's as a workspace.
        .current_dir(std::env::temp_dir())
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| {
            ProviderError::new(
                ErrorKind::Other,
                "The Antigravity CLI could not start. Check that agy is installed.",
            )
        })?;
    // Drain both pipes on their own threads, so a chatty CLI cannot block.
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(pipe) = pipe {
                let _ = pipe.take(OUTPUT_LIMIT).read_to_string(&mut text);
            }
            text
        })
    };
    let stdout = drain(
        child
            .stdout
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    );
    let stderr = drain(
        child
            .stderr
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    );
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(unavailable());
            }
        }
    };
    Ok(Output {
        success: status.success(),
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

/// The email in "Signed in as person@example.com (Google OAuth).".
fn account_in(text: &str) -> Option<String> {
    text.split_whitespace()
        .map(|word| {
            word.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .find(|word| {
            word.split_once('@').is_some_and(|(name, host)| {
                !name.is_empty() && host.contains('.') && !host.contains('@')
            })
        })
}

fn status_with(binary: Option<&Path>, timeout: Duration) -> CliStatus {
    let Some(binary) = binary else {
        return CliStatus::default();
    };
    // `agy login --status` exits 0 when signed in and 1 otherwise.
    match run(binary, &["login", "--status"], timeout) {
        Ok(output) => CliStatus {
            installed: true,
            signed_in: output.success,
            account: output
                .success
                .then(|| account_in(&output.stdout).or_else(|| account_in(&output.stderr)))
                .flatten(),
        },
        Err(_) => CliStatus {
            installed: true,
            ..CliStatus::default()
        },
    }
}

fn not_installed() -> ProviderError {
    ProviderError::new(
        ErrorKind::Other,
        "The Antigravity CLI (agy) was not found on this Mac.",
    )
}

fn signed_out() -> ProviderError {
    ProviderError::needs_login(
        "The Antigravity CLI is signed out. Run `agy login` in a terminal, then try again.",
    )
}

/// Reads the quota of the account the CLI is signed in to. With `expected`,
/// another account in the CLI is a needed sign-in, never a silent swap.
fn usage_with(
    binary: Option<&Path>,
    expected: Option<&str>,
    timeout: Duration,
) -> Result<QuotaReading, ProviderError> {
    let binary = binary.ok_or_else(not_installed)?;
    let status = status_with(Some(binary), timeout);
    if !status.signed_in {
        return Err(signed_out());
    }
    if let (Some(expected), Some(current)) = (expected, status.account.as_deref()) {
        if !expected.eq_ignore_ascii_case(current) {
            return Err(ProviderError::needs_login(
                "The Antigravity CLI is signed in to another account. Run `agy login` with this account, or add the other one.",
            ));
        }
    }
    let output = run(binary, &["usage", "--json"], timeout)?;
    let json: Value = serde_json::from_str(output.stdout.trim()).map_err(|_| {
        if output.success {
            ProviderError::invalid("The Antigravity CLI returned invalid quota data.")
        } else {
            unavailable()
        }
    })?;
    let failed = json
        .get("status")
        .and_then(Value::as_str)
        .is_some_and(|status| !status.eq_ignore_ascii_case("success"));
    if failed || !output.success {
        return Err(unavailable());
    }
    let mut reading = antigravity::parse_summary(&json).map_err(|_| {
        ProviderError::invalid("The Antigravity CLI returned no usable quota limits.")
    })?;
    reading.source = "Antigravity CLI".to_string();
    reading.identity = status.account.map(|account| RemoteIdentity {
        provider_user_id: None,
        display_name: Some(account),
        plan: None,
    });
    Ok(reading)
}

/// Whether the CLI is installed and signed in, for the sign-in dialog.
pub async fn status() -> CliStatus {
    tauri::async_runtime::spawn_blocking(|| status_with(find_binary().as_deref(), TIMEOUT))
        .await
        .unwrap_or_default()
}

/// The quota of a CLI connection.
pub async fn usage(connection: &ProviderConnection) -> Result<QuotaReading, ProviderError> {
    let expected = expected_account(connection).map(str::to_string);
    tauri::async_runtime::spawn_blocking(move || {
        usage_with(find_binary().as_deref(), expected.as_deref(), TIMEOUT)
    })
    .await
    .map_err(|_| unavailable())?
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::model::{AutoPingState, ConnectionAlerts, ConnectionStatus};

    const WAIT: Duration = Duration::from_secs(10);

    /// A shell script standing in for `agy`: `login --status` runs `login`,
    /// anything else runs `usage`. Synthetic data only.
    fn fake_cli(folder: &Path, login: &str, usage: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = folder.join(BINARY);
        std::fs::write(
            &path,
            format!("#!/bin/sh\nif [ \"$1\" = \"login\" ]; then\n{login}\nfi\n{usage}\n"),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    const SIGNED_IN: &str = "echo 'Signed in as Person@Example.test (Google OAuth).'; exit 0";
    const SIGNED_OUT: &str = "echo 'Not signed in.'; exit 1";

    /// The shape `agy` 1.6.1 prints for `usage --json`, with synthetic values.
    fn usage_script(reset_time: &str) -> String {
        format!(
            r#"cat <<'JSON'
{{"conversation_id":"","status":"SUCCESS","response":"text","command":{{"name":"usage","data":{{
  "description":"Within each group, models share a weekly limit and a 5-hour limit.",
  "groups":[
    {{"name":"Gemini Models","description":"Models within this group","buckets":[
      {{"id":"gemini-weekly","name":"Weekly Limit Remaining","window":"weekly",
        "remaining_fraction":0.68,"reset_time":"{reset_time}"}},
      {{"id":"gemini-5h","name":"Five Hour Limit Remaining","window":"5h",
        "remaining_fraction":0.25,"reset_time":"{reset_time}"}}]}},
    {{"name":"Claude and GPT models","buckets":[
      {{"id":"3p-weekly","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":1}},
      {{"id":"3p-5h","name":"Five Hour Limit Remaining","window":"5h","remaining_fraction":1}}]}}
  ]}}}}}}
JSON"#
        )
    }

    fn cli_connection(account: Option<&str>) -> ProviderConnection {
        let new = connection_for(account);
        ProviderConnection {
            id: new.id,
            provider: new.provider,
            label: new.label,
            source_locator: new.source_locator,
            enabled: true,
            status: ConnectionStatus::Ready,
            source: "test".into(),
            last_updated_at: None,
            last_error: None,
            custom_label: None,
            identity: new.identity,
            alerts: ConnectionAlerts::default(),
            auto_ping: AutoPingState::default(),
            windows: Vec::new(),
            hidden_windows: Vec::new(),
            reset_credits: Vec::new(),
        }
    }

    #[test]
    fn reads_the_signed_in_account_quota_from_the_cli() {
        let folder = tempfile::tempdir().unwrap();
        let reset = (chrono::Utc::now() + chrono::Duration::hours(3)).to_rfc3339();
        let binary = fake_cli(folder.path(), SIGNED_IN, &usage_script(&reset));
        let reading =
            usage_with(Some(&binary), Some("person@example.test"), WAIT).expect("a reading");
        assert_eq!(reading.source, "Antigravity CLI");
        assert_eq!(
            reading.identity.and_then(|identity| identity.display_name),
            Some("person@example.test".into())
        );
        let rows: Vec<(&str, &str, f64, Option<&str>)> = reading
            .windows
            .iter()
            .map(|w| {
                (
                    w.key.as_str(),
                    w.label.as_str(),
                    w.used_percent.round(),
                    w.resets_at.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            vec![
                ("gemini-5h", "Gemini (5h)", 75.0, Some(reset.as_str())),
                (
                    "gemini-weekly",
                    "Gemini (Weekly)",
                    32.0,
                    Some(reset.as_str())
                ),
                ("3p-5h", "Other (5h)", 0.0, None),
                ("3p-weekly", "Other (Weekly)", 0.0, None),
            ]
        );
    }

    #[test]
    fn a_placeholder_reset_time_from_the_cli_shows_no_countdown() {
        let folder = tempfile::tempdir().unwrap();
        let binary = fake_cli(
            folder.path(),
            SIGNED_IN,
            &usage_script("1970-01-01T00:00:00Z"),
        );
        let reading = usage_with(Some(&binary), None, WAIT).expect("a reading");
        assert!(reading.windows.iter().all(|w| w.resets_at.is_none()));
        assert_eq!(reading.windows[0].used_percent.round(), 75.0);
    }

    #[test]
    fn a_signed_out_or_switched_cli_needs_a_sign_in_and_never_swaps_accounts() {
        let folder = tempfile::tempdir().unwrap();
        let reset = (chrono::Utc::now() + chrono::Duration::hours(3)).to_rfc3339();
        let signed_out = fake_cli(folder.path(), SIGNED_OUT, &usage_script(&reset));
        let error = usage_with(Some(&signed_out), None, WAIT).unwrap_err();
        assert_eq!(error.kind, ErrorKind::NeedsLogin);
        assert!(error.message.contains("agy login"));

        let other = fake_cli(folder.path(), SIGNED_IN, &usage_script(&reset));
        let error = usage_with(Some(&other), Some("someone-else@example.test"), WAIT).unwrap_err();
        assert_eq!(error.kind, ErrorKind::NeedsLogin);
        assert!(error.message.contains("another account"));
        // The account never appears in a message that telemetry may classify.
        assert!(!error.message.contains("example.test"));
        // Same account, different letter case: still the same account.
        assert!(usage_with(Some(&other), Some("PERSON@example.test"), WAIT).is_ok());
    }

    #[test]
    fn a_missing_failing_or_garbled_cli_reports_an_error_without_its_output() {
        let error = usage_with(None, None, WAIT).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Other);
        assert!(error.message.contains("not found"));

        let folder = tempfile::tempdir().unwrap();
        for (usage, kind) in [
            (
                "echo 'secret-token person@example.test'; exit 0",
                ErrorKind::InvalidResponse,
            ),
            ("echo 'secret-token boom' >&2; exit 3", ErrorKind::Other),
            (
                r#"echo '{"status":"ERROR","response":"secret-token"}'; exit 0"#,
                ErrorKind::Other,
            ),
            (
                r#"echo '{"status":"SUCCESS","command":{"data":{"groups":[]}}}'; exit 0"#,
                ErrorKind::InvalidResponse,
            ),
        ] {
            let binary = fake_cli(folder.path(), SIGNED_IN, usage);
            let error = usage_with(Some(&binary), None, WAIT).unwrap_err();
            assert_eq!(error.kind, kind, "{usage}");
            assert!(!error.message.contains("secret-token"), "{usage}");
            assert!(!error.message.contains("example.test"), "{usage}");
        }
    }

    #[test]
    fn a_hung_cli_is_stopped_at_the_timeout() {
        let folder = tempfile::tempdir().unwrap();
        let binary = fake_cli(folder.path(), "sleep 30", "sleep 30");
        let started = Instant::now();
        let status = status_with(Some(&binary), Duration::from_millis(200));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(
            status,
            CliStatus {
                installed: true,
                signed_in: false,
                account: None
            }
        );
    }

    #[test]
    fn status_reports_install_sign_in_and_account() {
        assert_eq!(status_with(None, WAIT), CliStatus::default());
        let folder = tempfile::tempdir().unwrap();
        let binary = fake_cli(folder.path(), SIGNED_IN, "exit 0");
        assert_eq!(
            status_with(Some(&binary), WAIT),
            CliStatus {
                installed: true,
                signed_in: true,
                account: Some("person@example.test".into()),
            }
        );
        let binary = fake_cli(folder.path(), SIGNED_OUT, "exit 0");
        assert_eq!(
            status_with(Some(&binary), WAIT),
            CliStatus {
                installed: true,
                signed_in: false,
                account: None
            }
        );
        // Signed in, but the sentence changed: still usable, account unknown.
        let binary = fake_cli(folder.path(), "echo 'Authenticated.'; exit 0", "exit 0");
        let status = status_with(Some(&binary), WAIT);
        assert!(status.signed_in && status.account.is_none());
    }

    #[test]
    fn finds_an_executable_agy_and_skips_folders_and_plain_files() {
        use std::os::unix::fs::PermissionsExt;
        let empty = tempfile::tempdir().unwrap();
        let plain = tempfile::tempdir().unwrap();
        std::fs::write(plain.path().join(BINARY), "not a program").unwrap();
        std::fs::set_permissions(
            plain.path().join(BINARY),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join(BINARY)).unwrap();
        let real = tempfile::tempdir().unwrap();
        let binary = fake_cli(real.path(), SIGNED_IN, "exit 0");
        let search = [
            empty.path().to_path_buf(),
            plain.path().to_path_buf(),
            folder.path().to_path_buf(),
        ];
        assert_eq!(find_in(&search), None);
        let mut search = search.to_vec();
        search.push(real.path().to_path_buf());
        assert_eq!(find_in(&search), Some(binary));
    }

    #[test]
    fn cli_connections_are_keyed_by_account_and_told_apart_from_sign_ins() {
        let named = cli_connection(Some("person@example.test"));
        assert_eq!(named.source_locator, "cli/antigravity/person@example.test");
        assert_eq!(expected_account(&named), Some("person@example.test"));
        assert!(is_cli(&named));
        assert_eq!(
            named.identity.as_ref().unwrap().display_name.as_deref(),
            Some("person@example.test")
        );
        let unnamed = cli_connection(None);
        assert_eq!(unnamed.label, "Antigravity · CLI");
        assert_eq!(expected_account(&unnamed), None);
        assert!(is_cli(&unnamed) && unnamed.identity.is_none());
        assert_ne!(named.id, unnamed.id);
        assert_eq!(named.id, cli_connection(Some("person@example.test")).id);

        let mut browser = cli_connection(None);
        browser.source_locator = "oauth/antigravity/google-1".into();
        assert!(!is_cli(&browser));
        let mut gemini = cli_connection(None);
        gemini.provider = Provider::Gemini;
        assert!(!is_cli(&gemini));
    }

    #[test]
    fn reads_the_account_from_the_status_sentence() {
        assert_eq!(
            account_in("Signed in as Person@Example.test (Google OAuth).").as_deref(),
            Some("person@example.test")
        );
        assert_eq!(
            account_in("<person@example.test>").as_deref(),
            Some("person@example.test")
        );
        for text in ["", "Signed in.", "a@b", "@example.test", "x@@example.test"] {
            assert_eq!(account_in(text), None, "{text}");
        }
    }
}

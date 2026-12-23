//! Small JSON helpers shared by the provider quota parsers.

use serde_json::Value;

pub fn number(value: Option<&Value>) -> Option<f64> {
    match value {
        Some(Value::Number(value)) => value.as_f64(),
        Some(Value::String(value)) => value.parse().ok(),
        _ => None,
    }
}

/// Accepts RFC 3339 text, or a Unix timestamp in seconds or milliseconds.
pub fn reset_time(value: Option<&Value>) -> Option<String> {
    let value = value?;
    if let Some(text) = value.as_str() {
        if chrono::DateTime::parse_from_rfc3339(text).is_ok() {
            return Some(text.to_string());
        }
        if let Ok(timestamp) = text.parse::<f64>() {
            return timestamp_string(timestamp);
        }
        return Some(text.to_string());
    }
    value.as_f64().and_then(timestamp_string)
}

/// A reset that can drive a countdown: a real timestamp in a believable
/// range. Providers send placeholders for an idle window, such as the Unix
/// epoch, year 1, year 9999, or free text; those are no reset time at all.
pub fn strict_reset_time(value: Option<&Value>) -> Option<String> {
    let time = reset_time(value)?;
    let parsed = chrono::DateTime::parse_from_rfc3339(&time).ok()?;
    // No tracked quota window predates 2020 or runs longer than a year.
    let earliest = chrono::DateTime::from_timestamp(1_577_836_800, 0)?;
    let latest = chrono::Utc::now() + chrono::Duration::days(366);
    (parsed >= earliest && parsed <= latest).then_some(time)
}

/// A reset given as seconds from now, as an absolute time. Zero, negative, and
/// invalid values carry no countdown.
pub fn relative_reset_time(value: Option<&Value>) -> Option<String> {
    let seconds = number(value)
        .filter(|seconds| seconds.is_finite() && *seconds >= 1.0 && *seconds <= 366.0 * 86_400.0)?;
    Some((chrono::Utc::now() + chrono::Duration::seconds(seconds as i64)).to_rfc3339())
}

fn timestamp_string(timestamp: f64) -> Option<String> {
    let seconds = if timestamp > 1_000_000_000_000.0 {
        timestamp / 1000.0
    } else {
        timestamp
    };
    chrono::DateTime::from_timestamp(seconds as i64, 0).map(|date| date.to_rfc3339())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strict_reset_times_keep_real_timestamps_in_any_accepted_form() {
        assert_eq!(
            strict_reset_time(Some(&json!("2026-09-06T12:00:00Z"))).as_deref(),
            Some("2026-09-06T12:00:00Z")
        );
        for value in [
            json!(1788802743),
            json!("1788802743"),
            json!(1788802743000_i64),
        ] {
            assert_eq!(
                strict_reset_time(Some(&value)).as_deref(),
                Some("2026-09-07T17:39:03+00:00"),
                "{value}"
            );
        }
    }

    #[test]
    fn strict_reset_times_reject_placeholders_and_keep_recent_past_resets() {
        let far = (chrono::Utc::now() + chrono::Duration::days(800)).to_rfc3339();
        for value in [
            Value::Null,
            json!(0),
            json!(-1),
            json!("0"),
            json!(""),
            json!("soon"),
            json!(true),
            json!("1970-01-01T00:00:00Z"),
            json!("0001-01-01T00:00:00Z"),
            json!("2019-12-31T23:59:59Z"),
            json!("9999-12-31T23:59:59Z"),
            json!(far),
        ] {
            assert_eq!(strict_reset_time(Some(&value)), None, "{value}");
        }
        assert_eq!(strict_reset_time(None), None);
        // A reading served after its reset passed is still a real time.
        let passed = (chrono::Utc::now() - chrono::Duration::hours(2)).to_rfc3339();
        assert_eq!(
            strict_reset_time(Some(&json!(passed))).as_deref(),
            Some(passed.as_str())
        );
    }

    #[test]
    fn relative_resets_count_from_now_and_ignore_empty_durations() {
        let reset = relative_reset_time(Some(&json!("90"))).expect("a countdown");
        let seconds = (chrono::DateTime::parse_from_rfc3339(&reset)
            .unwrap()
            .to_utc()
            - chrono::Utc::now())
        .num_seconds();
        assert!((85..=90).contains(&seconds));
        for value in [
            Value::Null,
            json!(0),
            json!(0.4),
            json!(-30),
            json!("NaN"),
            json!("inf"),
            json!(1.0e12),
            json!("later"),
        ] {
            assert_eq!(relative_reset_time(Some(&value)), None, "{value}");
        }
        assert_eq!(relative_reset_time(None), None);
    }

    #[test]
    fn lenient_reset_times_still_pass_provider_text_through() {
        assert_eq!(
            reset_time(Some(&json!("2026-09-01"))).as_deref(),
            Some("2026-09-01")
        );
    }
}

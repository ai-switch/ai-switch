//! Read-only traffic replay cursor. Never sends upstream requests and never
//! changes balances; it only reconstructs recorded charge events.

use crate::error::AppError;
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrafficReplayCursor {
    #[serde(alias = "occurred_at")]
    pub created_at: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrafficReplayEvent {
    pub id: String,
    pub created_at: String,
    pub platform: String,
    pub client_key: Option<String>,
    pub account_id: Option<String>,
    pub account_name: Option<String>,
    pub success: Option<i64>,
    pub attempt: Option<i64>,
    pub duration_ms: Option<i64>,
    pub requested_model: Option<String>,
    pub upstream_model: Option<String>,
    pub price_usd_micros: Option<i64>,
    pub price_cny_micros: Option<i64>,
    pub price_currency: Option<String>,
    pub price_source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrafficReplayPage {
    pub events: Vec<TrafficReplayEvent>,
    pub next_cursor: Option<TrafficReplayCursor>,
    pub has_more: bool,
}

const DEFAULT_LIMIT: i64 = 100;
const MAX_LIMIT: i64 = 500;

fn normalize_limit(limit: Option<i64>) -> i64 {
    limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
}

fn parse_utc(value: &str, key: &str) -> Result<chrono::DateTime<chrono::Utc>, AppError> {
    chrono::DateTime::parse_from_rfc3339(value)
        .map(|parsed| parsed.with_timezone(&chrono::Utc))
        .map_err(|_| AppError::Validation {
            code: "validation.traffic_replay_timestamp",
            message: format!("`{key}` must be RFC 3339"),
            details: None,
            recoverable: true,
        })
}

/// Validate in UTC before building exact whole-second/fraction query keys.
fn validate_window(
    since: &str,
    until: &str,
) -> Result<(chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>), AppError> {
    let start = parse_utc(since, "since")?;
    let end = parse_utc(until, "until")?;
    if end <= start {
        return Err(AppError::Validation {
            code: "validation.traffic_replay_window",
            message: "`until` must be later than `since`".to_string(),
            details: None,
            recoverable: true,
        });
    }
    Ok((start, end))
}

pub async fn get_traffic_replay_events_core(
    pool: &SqlitePool,
    since: String,
    until: String,
    cursor: Option<TrafficReplayCursor>,
    limit: Option<i64>,
) -> Result<TrafficReplayPage, AppError> {
    let (since, until) = validate_window(&since, &until)?;
    let limit = normalize_limit(limit);
    let cursor_time = cursor
        .as_ref()
        .map(|cursor| parse_utc(&cursor.created_at, "cursor.created_at"))
        .transpose()?;
    // Do not combine fractional time with a large Julian day: SQLite rounds
    // date fractions to milliseconds and f64 Julian days lose further precision.
    // Separate exact UTC whole seconds from a small fractional value. A leading
    // decimal cast consumes only RFC3339 fraction digits, not the Z/offset suffix.
    let mut sql = String::from(
        "WITH replay_rows AS (
            SELECT ue.id, ue.created_at,
                   COALESCE(json_extract(ue.metadata_json, '$.platform'), '') AS platform,
                   json_extract(ue.metadata_json, '$.client_key') AS client_key,
                   ue.route_credential_id AS account_id,
                   json_extract(ue.metadata_json, '$.route_credential_name') AS account_name,
                   ue.success,
                   json_extract(ue.metadata_json, '$.attempt') AS attempt,
                   ue.duration_ms,
                   json_extract(ue.metadata_json, '$.requested_model') AS requested_model,
                   json_extract(ue.metadata_json, '$.upstream_model') AS upstream_model,
                   ue.price_usd_micros, ue.price_cny_micros, ue.price_currency, ue.price_source,
                   CAST(strftime('%s', substr(ue.created_at, 1, 19) ||
                        CASE WHEN substr(ue.created_at, -6, 1) IN ('+', '-')
                             THEN substr(ue.created_at, -6) ELSE 'Z' END) AS INTEGER) AS utc_second,
                   CASE WHEN substr(ue.created_at, 20, 1) = '.'
                        THEN CAST(substr(ue.created_at, 20) AS REAL) ELSE 0.0 END AS fraction
            FROM usage_events ue
            WHERE ue.metric_type = 'request'
         )
         SELECT id, created_at, platform, client_key, account_id, account_name, success,
                attempt, duration_ms, requested_model, upstream_model, price_usd_micros,
                price_cny_micros, price_currency, price_source
         FROM replay_rows
         WHERE (utc_second, fraction) >= (?, ?) AND (utc_second, fraction) < (?, ?)",
    );
    if cursor.is_some() {
        sql.push_str(" AND (utc_second, fraction, id) > (?, ?, ?)");
    }
    sql.push_str(" ORDER BY utc_second ASC, fraction ASC, id ASC LIMIT ?");
    let mut query = sqlx::query(&sql)
        .bind(since.timestamp())
        .bind(since.timestamp_subsec_nanos() as f64 / 1_000_000_000.0)
        .bind(until.timestamp())
        .bind(until.timestamp_subsec_nanos() as f64 / 1_000_000_000.0);
    if let (Some(cursor), Some(time)) = (&cursor, cursor_time) {
        query = query
            .bind(time.timestamp())
            .bind(time.timestamp_subsec_nanos() as f64 / 1_000_000_000.0)
            .bind(&cursor.id);
    }
    let rows = query
        .bind(limit + 1)
        .fetch_all(pool)
        .await
        .map_err(|error| AppError::Database {
            code: "database.traffic_replay",
            message: "Could not read replay events".to_string(),
            details: Some(error.to_string()),
            recoverable: true,
        })?;
    let has_more = rows.len() as i64 > limit;
    let page: Vec<TrafficReplayEvent> = rows
        .into_iter()
        .take(limit as usize)
        .map(|row| TrafficReplayEvent {
            id: row.get("id"),
            created_at: row.get("created_at"),
            platform: row.get("platform"),
            client_key: row.get("client_key"),
            account_id: row.get("account_id"),
            account_name: row.get("account_name"),
            success: row.get("success"),
            attempt: row.get("attempt"),
            duration_ms: row.get("duration_ms"),
            requested_model: row.get("requested_model"),
            upstream_model: row.get("upstream_model"),
            price_usd_micros: row.get("price_usd_micros"),
            price_cny_micros: row.get("price_cny_micros"),
            price_currency: row.get("price_currency"),
            price_source: row.get("price_source"),
        })
        .collect();
    let next_cursor = if has_more {
        page.last().map(|event| TrafficReplayCursor {
            created_at: event.created_at.clone(),
            id: event.id.clone(),
        })
    } else {
        None
    };
    Ok(TrafficReplayPage {
        events: page,
        next_cursor,
        has_more,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn fixture() -> sqlx::SqlitePool {
        let pool = crate::database::create_memory_pool().await.unwrap();
        crate::database::run_migrations(&pool).await.unwrap();
        for index in 0..5 {
            sqlx::query(
                "INSERT INTO usage_events (id, source_label, metric_type, amount, unit, metadata_json, created_at, price_usd_micros)
                 VALUES (?, 'proxy', 'request', 1, 'count', ?, '2026-11-01T00:00:00Z', 1000)",
            )
            .bind(format!("event-{index}"))
            .bind(r#"{"upstream_model":"m"}"#)
            .execute(&pool)
            .await
            .unwrap();
        }
        pool
    }

    #[tokio::test]
    async fn traffic_replay_stable_cursor_for_equal_timestamps() {
        let pool = fixture().await;
        let first = get_traffic_replay_events_core(
            &pool,
            "2026-10-01T00:00:00Z".into(),
            "2026-12-01T00:00:00Z".into(),
            None,
            Some(2),
        )
        .await
        .unwrap();
        assert_eq!(first.events.len(), 2);
        assert!(first.events.iter().all(|event| event.price_usd_micros == Some(1000)));
        assert!(first.has_more);
        let cursor = first.next_cursor.clone().unwrap();
        let second = get_traffic_replay_events_core(
            &pool,
            "2026-10-01T00:00:00Z".into(),
            "2026-12-01T00:00:00Z".into(),
            Some(cursor.clone()),
            Some(2),
        )
        .await
        .unwrap();
        let mut ids: Vec<String> = first.events.iter().map(|event| event.id.clone()).collect();
        ids.extend(second.events.iter().map(|event| event.id.clone()));
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 4);
        assert_eq!(cursor.created_at, "2026-11-01T00:00:00Z");
    }

    #[tokio::test]
    async fn traffic_replay_projects_recorded_plugin_fields_and_cny_price() {
        let pool = fixture().await;
        sqlx::query(
            "UPDATE usage_events SET metadata_json = ?, success = 1, duration_ms = 1500,
             price_usd_micros = NULL, price_cny_micros = 2500, price_currency = 'cny',
             price_source = 'upstream' WHERE id = 'event-0'",
        )
        .bind(r#"{"platform":"claude","client_key":"claude_code","route_credential_name":"Archived account","attempt":2,"requested_model":"requested-model","upstream_model":"upstream-model"}"#)
        .execute(&pool)
        .await
        .unwrap();
        let page = get_traffic_replay_events_core(
            &pool,
            "2026-10-01T00:00:00Z".into(),
            "2026-12-01T00:00:00Z".into(),
            None,
            Some(10),
        )
        .await
        .unwrap();
        let event = page.events.iter().find(|event| event.id == "event-0").unwrap();
        let value = serde_json::to_value(event).unwrap();
        assert_eq!(value["created_at"], "2026-11-01T00:00:00Z");
        assert_eq!(value["platform"], "claude");
        assert_eq!(value["client_key"], "claude_code");
        assert_eq!(value["account_name"], "Archived account");
        assert_eq!(value["success"], 1);
        assert_eq!(value["attempt"], 2);
        assert_eq!(value["duration_ms"], 1500);
        assert_eq!(value["requested_model"], "requested-model");
        assert_eq!(value["upstream_model"], "upstream-model");
        assert_eq!(value["price_cny_micros"], 2500);
        assert_eq!(value["price_currency"], "cny");
        assert_eq!(value["price_source"], "upstream");
    }

    #[tokio::test]
    async fn traffic_replay_uses_archived_metadata_instead_of_current_account_directory() {
        let pool = fixture().await;
        sqlx::query(
            "INSERT INTO route_credentials (id, platform, kind, display_name, created_at, updated_at)
             VALUES ('historical-account', 'gemini', 'api', 'Current account name', '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE usage_events SET route_credential_id = 'historical-account', metadata_json = ? WHERE id = 'event-0'",
        )
        .bind(r#"{"platform":"claude","route_credential_name":"Archived account","client_key":"claude_code"}"#)
        .execute(&pool)
        .await
        .unwrap();

        let page = get_traffic_replay_events_core(
            &pool,
            "2026-10-01T00:00:00Z".into(),
            "2026-12-01T00:00:00Z".into(),
            None,
            Some(10),
        )
        .await
        .unwrap();
        let event = page.events.iter().find(|event| event.id == "event-0").unwrap();
        assert_eq!(event.platform, "claude");
        assert_eq!(event.account_name.as_deref(), Some("Archived account"));
    }

    #[tokio::test]
    async fn traffic_replay_limit_and_time_validation() {
        let pool = fixture().await;
        assert!(get_traffic_replay_events_core(
            &pool,
            "bad".into(),
            "2026-12-01T00:00:00Z".into(),
            None,
            None
        )
        .await
        .is_err());
        assert!(get_traffic_replay_events_core(
            &pool,
            "2026-12-02T00:00:00Z".into(),
            "2026-12-01T00:00:00Z".into(),
            None,
            None
        )
        .await
        .is_err());
        let page = get_traffic_replay_events_core(
            &pool,
            "2026-10-01T00:00:00Z".into(),
            "2026-12-01T00:00:00Z".into(),
            None,
            Some(9999),
        )
        .await
        .unwrap();
        assert_eq!(page.events.len(), 5);
        assert_eq!(normalize_limit(Some(9999)), MAX_LIMIT);
        let offset = get_traffic_replay_events_core(
            &pool,
            "2026-10-01T08:00:00+08:00".into(),
            "2026-12-01T08:00:00+08:00".into(),
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(offset.events.len(), 5);
    }

    #[tokio::test]
    async fn traffic_replay_does_not_mutate_balance() {
        let pool = fixture().await;
        let before: i64 =
            sqlx::query_scalar("SELECT COALESCE(SUM(price_usd_micros), 0) FROM usage_events")
                .fetch_one(&pool)
                .await
                .unwrap();
        get_traffic_replay_events_core(
            &pool,
            "2026-10-01T00:00:00Z".into(),
            "2026-12-01T00:00:00Z".into(),
            None,
            None,
        )
        .await
        .unwrap();
        let after: i64 =
            sqlx::query_scalar("SELECT COALESCE(SUM(price_usd_micros), 0) FROM usage_events")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(before, after);
    }
    #[tokio::test]
    async fn traffic_replay_cursor_time_is_validated_and_offsets_are_equivalent() {
        let pool = fixture().await;
        let first = get_traffic_replay_events_core(
            &pool,
            "2026-10-01T00:00:00Z".into(),
            "2026-12-01T00:00:00Z".into(),
            None,
            Some(2),
        )
        .await
        .unwrap();
        let cursor = first.next_cursor.unwrap();
        let normal = get_traffic_replay_events_core(
            &pool,
            "2026-10-01T00:00:00Z".into(),
            "2026-12-01T00:00:00Z".into(),
            Some(cursor.clone()),
            Some(2),
        )
        .await
        .unwrap();
        let offset = get_traffic_replay_events_core(
            &pool,
            "2026-10-01T08:00:00+08:00".into(),
            "2026-12-01T08:00:00+08:00".into(),
            Some(TrafficReplayCursor {
                created_at: "2026-11-01T08:00:00+08:00".into(),
                id: cursor.id,
            }),
            Some(2),
        )
        .await
        .unwrap();
        assert_eq!(normal, offset);
        assert!(get_traffic_replay_events_core(
            &pool,
            "2026-10-01T00:00:00Z".into(),
            "2026-12-01T00:00:00Z".into(),
            Some(TrafficReplayCursor {
                created_at: "not-a-time".into(),
                id: "x".into()
            }),
            None
        )
        .await
        .is_err());
    }
    #[tokio::test]
    async fn traffic_replay_window_is_half_open_for_equivalent_timestamp_forms() {
        let pool = fixture().await;
        sqlx::query(
            "UPDATE usage_events SET created_at='2026-11-01T00:00:00+00:00' WHERE id='event-0'",
        )
        .execute(&pool)
        .await
        .unwrap();
        let page = get_traffic_replay_events_core(
            &pool,
            "2026-11-01T00:00:00Z".into(),
            "2026-11-01T00:00:01Z".into(),
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(page.events.len(), 5);
        let empty = get_traffic_replay_events_core(
            &pool,
            "2026-10-01T00:00:00Z".into(),
            "2026-11-01T00:00:00Z".into(),
            None,
            None,
        )
        .await
        .unwrap();
        assert!(empty.events.is_empty());
        assert_eq!(normalize_limit(Some(-20)), 1);
        assert_eq!(normalize_limit(None), 100);
    }
    #[tokio::test]
    async fn traffic_replay_walks_all_pages_once_in_stable_order() {
        let pool = fixture().await;
        let mut cursor = None;
        let mut ids = Vec::new();
        loop {
            let page = get_traffic_replay_events_core(
                &pool,
                "2026-10-01T00:00:00Z".into(),
                "2026-12-01T00:00:00Z".into(),
                cursor,
                Some(2),
            )
            .await
            .unwrap();
            ids.extend(page.events.iter().map(|e| e.id.clone()));
            cursor = page.next_cursor;
            if !page.has_more {
                assert!(cursor.is_none());
                break;
            }
        }
        assert_eq!(
            ids,
            vec!["event-0", "event-1", "event-2", "event-3", "event-4"]
        );
    }

    #[tokio::test]
    async fn traffic_replay_preserves_submillisecond_window_and_order_across_offsets() {
        let pool = fixture().await;
        sqlx::query("DELETE FROM usage_events")
            .execute(&pool)
            .await
            .unwrap();
        for (id, time) in [
            ("z-earlier", "2026-11-01T00:00:00.000100Z"),
            ("a-later", "2026-11-01T08:00:00.000200+08:00"),
            ("upper-bound", "2026-11-01T00:00:00.000250Z"),
        ] {
            sqlx::query("INSERT INTO usage_events (id, source_label, metric_type, amount, unit, metadata_json, created_at) VALUES (?, 'proxy', 'request', 1, 'count', '{}', ?)")
                .bind(id).bind(time).execute(&pool).await.unwrap();
        }
        let page = get_traffic_replay_events_core(
            &pool,
            "2026-11-01T00:00:00.000150Z".into(),
            "2026-11-01T00:00:00.000250Z".into(),
            None,
            Some(10),
        )
        .await
        .unwrap();
        assert_eq!(
            page.events
                .iter()
                .map(|row| row.id.as_str())
                .collect::<Vec<_>>(),
            ["a-later"],
            "half-open boundaries must not be rounded to milliseconds"
        );
        for (id, time) in [
            ("fraction-tail", "2026-11-01T00:00:00.999999999Z"),
            ("next-second", "2026-11-01T00:00:01Z"),
        ] {
            sqlx::query("INSERT INTO usage_events (id, source_label, metric_type, amount, unit, metadata_json, created_at) VALUES (?, 'proxy', 'request', 1, 'count', '{}', ?)")
                .bind(id).bind(time).execute(&pool).await.unwrap();
        }
        let tail = get_traffic_replay_events_core(
            &pool,
            "2026-11-01T00:00:00.999999998Z".into(),
            "2026-11-01T00:00:01Z".into(),
            None,
            Some(10),
        )
        .await
        .unwrap();
        assert_eq!(
            tail.events
                .iter()
                .map(|row| row.id.as_str())
                .collect::<Vec<_>>(),
            ["fraction-tail"]
        );
        let mut cursor = None;
        let mut ids = Vec::new();
        loop {
            let page = get_traffic_replay_events_core(
                &pool,
                "2026-11-01T00:00:00Z".into(),
                "2026-11-01T00:00:01Z".into(),
                cursor,
                Some(1),
            )
            .await
            .unwrap();
            ids.extend(page.events.iter().map(|row| row.id.clone()));
            cursor = page.next_cursor;
            if cursor.is_none() {
                break;
            }
        }
        assert_eq!(
            ids,
            ["z-earlier", "a-later", "upper-bound", "fraction-tail"]
        );
    }
}

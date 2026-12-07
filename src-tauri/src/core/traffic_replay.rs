//! Read-only traffic replay cursor. Never sends upstream requests and never
//! changes balances; it only reconstructs recorded charge events.

use crate::error::AppError;
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrafficReplayCursor {
    pub occurred_at: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrafficReplayEvent {
    pub id: String,
    pub occurred_at: String,
    pub credential_id: Option<String>,
    pub model: String,
    pub amount_micros: i64,
    pub currency: String,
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
        .map(|cursor| parse_utc(&cursor.occurred_at, "cursor.occurred_at"))
        .transpose()?;
    // Do not combine fractional time with a large Julian day: SQLite rounds
    // date fractions to milliseconds and f64 Julian days lose further precision.
    // Separate exact UTC whole seconds from a small fractional value. A leading
    // decimal cast consumes only RFC3339 fraction digits, not the Z/offset suffix.
    let mut sql = String::from(
        "WITH replay_rows AS (
            SELECT ue.id, ue.created_at, ue.route_credential_id,
                   COALESCE(json_extract(ue.metadata_json, '$.upstream_model'), '') AS model,
                   COALESCE(ue.price_usd_micros, 0) AS amount_micros,
                   ue.price_source,
                   CAST(strftime('%s', substr(ue.created_at, 1, 19) ||
                        CASE WHEN substr(ue.created_at, -6, 1) IN ('+', '-')
                             THEN substr(ue.created_at, -6) ELSE 'Z' END) AS INTEGER) AS utc_second,
                   CASE WHEN substr(ue.created_at, 20, 1) = '.'
                        THEN CAST(substr(ue.created_at, 20) AS REAL) ELSE 0.0 END AS fraction
            FROM usage_events ue WHERE ue.metric_type = 'request'
         )
         SELECT id, created_at, route_credential_id, model, amount_micros, price_source
         FROM replay_rows
         WHERE (utc_second, fraction) >= (?, ?) AND (utc_second, fraction) < (?, ?)",
    );
    if cursor.is_some() {
        sql.push_str(" AND (utc_second, fraction, id) < (?, ?, ?)");
    }
    sql.push_str(" ORDER BY utc_second DESC, fraction DESC, id DESC LIMIT ?");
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
            occurred_at: row.get("created_at"),
            credential_id: row.get("route_credential_id"),
            model: row.get("model"),
            amount_micros: row.get("amount_micros"),
            currency: "usd".into(),
            price_source: row.get("price_source"),
        })
        .collect();
    let next_cursor = if has_more {
        page.last().map(|event| TrafficReplayCursor {
            occurred_at: event.occurred_at.clone(),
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
        assert!(first.events.iter().all(|event| event.currency == "usd"));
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
        assert_eq!(cursor.occurred_at, "2026-11-01T00:00:00Z");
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
                occurred_at: "2026-11-01T08:00:00+08:00".into(),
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
                occurred_at: "not-a-time".into(),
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
            vec!["event-4", "event-3", "event-2", "event-1", "event-0"]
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
            ["fraction-tail", "upper-bound", "a-later", "z-earlier"]
        );
    }
}

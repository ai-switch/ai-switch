use super::route_credential_repository::database_error;
use crate::error::AppError;
use chrono::Utc;
use sqlx::{QueryBuilder, Sqlite, SqliteConnection, SqlitePool};
use std::collections::HashSet;

pub(super) const CREATE_LEDGER: &str =
    "CREATE TABLE IF NOT EXISTS route_pool_group_migrations(version INTEGER PRIMARY KEY)";
const HAS_LEGACY_GROUPS: &str =
    "SELECT EXISTS(SELECT 1 FROM route_pool_groups WHERE legacy_group = 1)";
const NEEDS_DEFAULT_REPAIR: &str =
    "SELECT NOT EXISTS(SELECT 1 FROM route_pool_group_migrations WHERE version = 2)";
const OTHER_LEGACY_SEEDS: &str = "legacy_group = 1 AND platform = 'codex'
    AND agent IN ('claude', 'gemini', 'grok', 'opencode', 'openclaw', 'hermes')
    AND id IN (agent || '-default', agent || '-out', agent || '-archived')
    AND id <> 'claude-default'";

fn migration_error(error: sqlx::Error) -> AppError {
    database_error(
        "database.legacy_pool_converge",
        "Could not converge legacy route groups",
        error,
    )
}

pub(super) async fn converge(pool: &SqlitePool) -> Result<(), AppError> {
    let ledger_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'route_pool_group_migrations')",
    )
    .fetch_one(pool)
    .await
    .map_err(migration_error)?;
    if ledger_exists {
        let pending: bool = sqlx::query_scalar(HAS_LEGACY_GROUPS)
            .fetch_one(pool)
            .await
            .map_err(migration_error)?;
        let retire_duplicate: bool = sqlx::query_scalar(NEEDS_DEFAULT_REPAIR)
            .fetch_one(pool)
            .await
            .map_err(migration_error)?;
        if !pending && !retire_duplicate {
            return Ok(());
        }
    }

    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(migration_error)?;
    sqlx::query(CREATE_LEDGER)
        .execute(&mut *tx)
        .await
        .map_err(migration_error)?;
    let pending: bool = sqlx::query_scalar(HAS_LEGACY_GROUPS)
        .fetch_one(&mut *tx)
        .await
        .map_err(migration_error)?;
    let retire_duplicate: bool = sqlx::query_scalar(NEEDS_DEFAULT_REPAIR)
        .fetch_one(&mut *tx)
        .await
        .map_err(migration_error)?;
    if pending || retire_duplicate {
        let referenced = referenced_groups(&mut tx).await?;
        if pending {
            converge_other_groups(&mut tx, &referenced).await?;
        }
        if retire_duplicate {
            if !referenced.contains("claude-default") {
                remove_empty_claude_default(&mut tx).await?;
            }
            // A group preserved at upgrade must not become eligible for deletion later.
            sqlx::query("INSERT INTO route_pool_group_migrations(version) VALUES(2)")
                .execute(&mut *tx)
                .await
                .map_err(migration_error)?;
        }
    }
    tx.commit().await.map_err(migration_error)
}

async fn referenced_groups(conn: &mut SqliteConnection) -> Result<HashSet<String>, AppError> {
    let mut referenced = HashSet::new();
    // Legacy databases may have only part of the SaaS schema, even in the plugin.
    for table in [
        "saas_api_keys",
        "saas_group_settings",
        "saas_group_models",
        "saas_group_model_sync",
        "saas_billing_reservations",
        "saas_usage_hourly",
    ] {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?)",
        )
        .bind(table)
        .fetch_one(&mut *conn)
        .await
        .map_err(migration_error)?;
        if exists {
            let groups: Vec<String> = sqlx::query_scalar(&format!(
                "SELECT DISTINCT refs.group_id FROM {table} refs
                 JOIN route_pool_groups g ON g.id = refs.group_id
                 WHERE g.legacy_group = 1 OR g.id = 'claude-default'"
            ))
            .fetch_all(&mut *conn)
            .await
            .map_err(migration_error)?;
            referenced.extend(groups);
        }
    }
    Ok(referenced)
}

async fn converge_other_groups(
    conn: &mut SqliteConnection,
    referenced: &HashSet<String>,
) -> Result<(), AppError> {
    // Leave the old Claude default group's members in place: moving them could
    // change the accounts available to existing keys on the destination group.
    let mut members = QueryBuilder::<Sqlite>::new(
        "UPDATE route_pool_members SET group_id = CASE
             WHEN group_id LIKE '%-out' THEN 'codex-out'
             WHEN group_id LIKE '%-archived' THEN 'codex-archived'
             ELSE 'codex-default' END, updated_at = ",
    );
    members
        .push_bind(Utc::now().timestamp())
        .push(" WHERE group_id IN (SELECT id FROM route_pool_groups WHERE ")
        .push(OTHER_LEGACY_SEEDS)
        .push(")");
    let mut groups = QueryBuilder::<Sqlite>::new("DELETE FROM route_pool_groups WHERE ");
    groups.push(OTHER_LEGACY_SEEDS);
    if !referenced.is_empty() {
        for (query, column) in [(&mut members, "group_id"), (&mut groups, "id")] {
            query.push(" AND ").push(column).push(" NOT IN (");
            let mut exclusions = query.separated(", ");
            for id in referenced {
                exclusions.push_bind(id);
            }
            exclusions.push_unseparated(")");
        }
    }
    members
        .build()
        .execute(&mut *conn)
        .await
        .map_err(migration_error)?;
    groups
        .build()
        .execute(&mut *conn)
        .await
        .map_err(migration_error)?;
    sqlx::query("UPDATE route_pool_groups SET legacy_group = 0 WHERE legacy_group = 1")
        .execute(conn)
        .await
        .map_err(migration_error)?;
    Ok(())
}

async fn remove_empty_claude_default(conn: &mut SqliteConnection) -> Result<(), AppError> {
    // Match the original seed, not every group displayed as “默认组”.
    sqlx::query(
        "DELETE FROM route_pool_groups AS old
         WHERE old.id = 'claude-default' AND old.platform = 'codex' AND old.agent = 'claude'
           AND old.created_at = '2026-09-08T00:00:00Z' AND old.name = '默认组'
           AND old.sort_order = 0 AND old.is_internal = 0 AND old.deleted_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM route_pool_members WHERE group_id = old.id)
           AND EXISTS (
               SELECT 1 FROM route_pool_groups main_group
               WHERE main_group.id = 'codex-default' AND main_group.platform = old.platform
                 AND main_group.deleted_at IS NULL
                 AND (old.is_active = 0 OR (old.is_active = 1 AND main_group.is_active = 1))
           )",
    )
    .execute(conn)
    .await
    .map_err(migration_error)?;
    Ok(())
}

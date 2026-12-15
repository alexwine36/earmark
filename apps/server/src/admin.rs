//! The admin's routes (docs/auth.md, phase W): users and the audit log. Every handler
//! takes `Admin`.

use axum::{Json, extract::State};
use types::AuditEntry;

use crate::{ApiError, Shared, auth::Admin, db, internal};

/// The audit log, newest first.
pub async fn audit_log(
    _: Admin,
    State(s): State<Shared>,
) -> Result<Json<Vec<AuditEntry>>, ApiError> {
    db::audit_log(&s.db()).map(Json).map_err(internal)
}

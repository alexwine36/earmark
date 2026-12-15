//! The admin's routes (docs/auth.md, phase W): users and the audit log. Every handler
//! takes `Admin`, and every change is in the audit log with the admin who made it.

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::Response,
};
use types::{AdminUser, AuditEntry, NewPassword, NewUser, RedirectUris, Role, UserChange, Users};

use crate::{
    ApiError, Shared,
    auth::{self, Admin, ClientIp, failure, hash, hashing, server_error},
    db::{self, FIRST_ADMIN, Who},
    internal, now,
};

/// The audit log, newest first.
pub async fn audit_log(
    _: Admin,
    State(s): State<Shared>,
) -> Result<Json<Vec<AuditEntry>>, ApiError> {
    db::audit_log(&s.db()).map(Json).map_err(internal)
}

/// Every user, and the URIs to register at the provider when OIDC is on.
pub async fn users(_: Admin, State(s): State<Shared>) -> Result<Json<Users>, ApiError> {
    let users = db::users(&s.db()).map_err(internal)?;
    let oidc = s.auth.oidc.as_ref().map(|o| RedirectUris {
        redirect: o.config.redirect_uri(),
        after_logout: o.config.after_logout_uri(),
    });
    Ok(Json(Users { users, oidc }))
}

/// A new account; with no password, it signs in only through the provider.
pub async fn create_user(
    Admin(admin): Admin,
    State(s): State<Shared>,
    ip: ClientIp,
    Json(b): Json<NewUser>,
) -> Result<Json<AdminUser>, Response> {
    let name = auth::valid_username(&b.username)?;
    let hashed = match b.password {
        Some(p) => {
            auth::valid_password(&p)?;
            Some(hashing(move || hash(&p)).await?)
        }
        None => None,
    };
    let email = b.email.as_deref().map(str::trim).filter(|e| !e.is_empty());
    let conn = s.db();
    let id = db::create_user(&conn, &name, email, hashed.as_deref(), b.role, now())
        .map_err(server_error)?
        .ok_or_else(|| {
            failure(
                StatusCode::CONFLICT,
                "username_taken",
                "That username is taken.",
            )
        })?;
    let user = db::user(&conn, id).map_err(server_error)?;
    drop(conn);
    auth::audit(&s, ip, Who::Id(admin.id), "user_created", Some(&name));
    user.map(Json)
        .ok_or_else(|| server_error("the new user is gone"))
}

/// The account `id`, or `404`.
fn target(s: &Shared, id: i64) -> Result<AdminUser, Response> {
    db::user(&s.db(), id)
        .map_err(server_error)?
        .ok_or_else(|| failure(StatusCode::NOT_FOUND, "no_user", "There's no such user."))
}

fn last_admin() -> Response {
    failure(
        StatusCode::CONFLICT,
        "last_admin",
        "This is the last admin: make someone else an admin first.",
    )
}

/// Whether turning off or deleting `user` would leave no admin who can sign in.
fn is_last_admin(s: &Shared, user: &AdminUser, id: i64) -> Result<bool, Response> {
    Ok(user.role == Role::Admin && db::last_admin(&s.db(), id).map_err(server_error)?)
}

/// Changes a user's role or turns them off or on; never the last admin's.
pub async fn change_user(
    Admin(admin): Admin,
    State(s): State<Shared>,
    ip: ClientIp,
    UrlPath(id): UrlPath<i64>,
    Json(b): Json<UserChange>,
) -> Result<Json<AdminUser>, Response> {
    let user = target(&s, id)?;
    if b.disabled == Some(true) && is_last_admin(&s, &user, id)? {
        return Err(last_admin());
    }
    if let Some(role) = b.role {
        if !db::set_role(&s.db(), id, role).map_err(server_error)? {
            return Err(last_admin());
        }
        let detail = format!("{}: {}", user.username, db::role_str(role));
        auth::audit(&s, ip, Who::Id(admin.id), "role_changed", Some(&detail));
    }
    if let Some(disabled) = b.disabled {
        db::set_disabled(&mut s.db(), id, disabled).map_err(server_error)?;
        let event = if disabled {
            "user_disabled"
        } else {
            "user_enabled"
        };
        auth::audit(&s, ip, Who::Id(admin.id), event, Some(&user.username));
    }
    target(&s, id).map(Json)
}

/// Deletes a user, with their positions and keys; never the last admin, nor the first
/// admin (user 1), whose row the server needs (turn it off instead).
pub async fn delete_user(
    Admin(admin): Admin,
    State(s): State<Shared>,
    ip: ClientIp,
    UrlPath(id): UrlPath<i64>,
) -> Result<StatusCode, Response> {
    let user = target(&s, id)?;
    if id == FIRST_ADMIN {
        return Err(failure(
            StatusCode::CONFLICT,
            "first_admin",
            "The first admin can't be deleted. Turn the account off instead.",
        ));
    }
    if is_last_admin(&s, &user, id)? {
        return Err(last_admin());
    }
    db::delete_user(&s.db(), id).map_err(server_error)?;
    auth::audit(
        &s,
        ip,
        Who::Id(admin.id),
        "user_deleted",
        Some(&user.username),
    );
    Ok(StatusCode::NO_CONTENT)
}

/// Sets a user's local password and signs them out everywhere.
pub async fn set_password(
    Admin(admin): Admin,
    State(s): State<Shared>,
    ip: ClientIp,
    UrlPath(id): UrlPath<i64>,
    Json(b): Json<NewPassword>,
) -> Result<StatusCode, Response> {
    let user = target(&s, id)?;
    auth::valid_password(&b.password)?;
    let hashed = hashing(move || hash(&b.password)).await?;
    db::set_password(&mut s.db(), id, &hashed).map_err(server_error)?;
    auth::audit(
        &s,
        ip,
        Who::Id(admin.id),
        "password_reset",
        Some(&user.username),
    );
    Ok(StatusCode::NO_CONTENT)
}

/// Forgets a user's OIDC identity: the provider no longer signs in to the account.
pub async fn unlink_oidc(
    Admin(admin): Admin,
    State(s): State<Shared>,
    ip: ClientIp,
    UrlPath(id): UrlPath<i64>,
) -> Result<StatusCode, Response> {
    let user = target(&s, id)?;
    db::unlink_oidc(&s.db(), id).map_err(server_error)?;
    auth::audit(
        &s,
        ip,
        Who::Id(admin.id),
        "oidc_unlinked",
        Some(&user.username),
    );
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::auth::tests::{call, on, server, set_up};

    /// An admin adds, changes, resets and deletes users through the API; a reader can't.
    #[tokio::test]
    async fn an_admin_manages_users_and_a_reader_cannot() {
        let (s, app) = server(on());
        let ada = set_up(&s, &app).await;
        let admin = |method: &'static str, uri: String, body: Option<Value>| {
            let (app, ada) = (app.clone(), ada.clone());
            async move { call(&app, method, &uri, Some(&ada), body).await }
        };
        let made = admin(
            "POST",
            "/api/admin/users".into(),
            Some(json!({ "username": " bob ", "email": " ", "password": "bobs password", "role": "user" })),
        )
        .await;
        assert_eq!(made.status, StatusCode::OK, "{:?}", made.body);
        assert_eq!(
            (
                &made.body["username"],
                &made.body["email"],
                &made.body["hasPassword"]
            ),
            (&json!("bob"), &Value::Null, &json!(true))
        );
        let bob_id = made.body["id"].as_str().unwrap().to_owned();
        let taken = admin(
            "POST",
            "/api/admin/users".into(),
            Some(json!({ "username": "BOB", "email": null, "password": null, "role": "user" })),
        )
        .await;
        assert_eq!(taken.code(), "username_taken");
        let oidc_only = admin(
            "POST",
            "/api/admin/users".into(),
            Some(json!({ "username": "cy", "email": "cy@example.com", "password": null, "role": "admin" })),
        )
        .await;
        assert_eq!(oidc_only.body["hasPassword"], false);

        let sign_in = |password: &'static str| {
            let app = app.clone();
            async move {
                let body = json!({ "username": "bob", "password": password });
                call(&app, "POST", "/api/auth/sign-in", None, Some(body)).await
            }
        };
        let bob = sign_in("bobs password").await.cookie();
        for (method, uri) in [
            ("GET", "/api/admin/users"),
            ("POST", "/api/admin/users"),
            ("PATCH", "/api/admin/users/1"),
            ("DELETE", "/api/admin/users/1"),
            ("PUT", "/api/admin/users/1/password"),
            ("DELETE", "/api/admin/users/1/oidc"),
            ("GET", "/api/admin/audit"),
        ] {
            let a = call(&app, method, uri, Some(&bob), Some(json!({}))).await;
            assert_eq!(
                (a.status, a.code()),
                (StatusCode::FORBIDDEN, "admin_only"),
                "{method} {uri}"
            );
        }

        // A reset signs bob out; the new password works.
        let reset = admin(
            "PUT",
            format!("/api/admin/users/{bob_id}/password"),
            Some(json!({ "password": "new password" })),
        )
        .await;
        assert_eq!(reset.status, StatusCode::NO_CONTENT);
        let library = call(&app, "GET", "/api/library", Some(&bob), None).await;
        assert_eq!(library.status, StatusCode::UNAUTHORIZED);
        let bob = sign_in("new password").await.cookie();

        // Turned off: signed out, and can't sign in.
        let off = admin(
            "PATCH",
            format!("/api/admin/users/{bob_id}"),
            Some(json!({ "role": null, "disabled": true })),
        )
        .await;
        assert_eq!(off.body["disabled"], true);
        let library = call(&app, "GET", "/api/library", Some(&bob), None).await;
        assert_eq!(library.status, StatusCode::UNAUTHORIZED);
        assert_eq!(sign_in("new password").await.code(), "disabled");

        let listed = admin("GET", "/api/admin/users".into(), None).await.body;
        let names: Vec<_> = listed["users"]
            .as_array()
            .unwrap()
            .iter()
            .map(|u| u["username"].clone())
            .collect();
        assert_eq!(names, [json!("Ada"), json!("bob"), json!("cy")]);
        assert!(listed["users"][0]["lastLoginAt"].is_u64());
        assert_eq!(listed["oidc"], Value::Null);

        let cy = oidc_only.body["id"].as_str().unwrap().to_owned();
        db::link_oidc(
            &s.db(),
            cy.parse().unwrap(),
            ("https://auth.example.com", "cy"),
        )
        .unwrap();
        let unlinked = admin("DELETE", format!("/api/admin/users/{cy}/oidc"), None).await;
        assert_eq!(unlinked.status, StatusCode::NO_CONTENT);
        let cy = db::user(&s.db(), cy.parse().unwrap()).unwrap().unwrap();
        assert!(!cy.oidc_linked);

        let deleted = admin("DELETE", format!("/api/admin/users/{bob_id}"), None).await;
        assert_eq!(deleted.status, StatusCode::NO_CONTENT);
        let gone = admin("DELETE", format!("/api/admin/users/{bob_id}"), None).await;
        assert_eq!(gone.code(), "no_user");

        let log: Vec<_> = db::audit_log(&s.db())
            .unwrap()
            .into_iter()
            .rev()
            .filter(|e| e.username.as_deref() == Some("Ada") && e.event != "sign_in")
            .map(|e| format!("{} {}", e.event, e.detail.unwrap_or_default()))
            .collect();
        assert_eq!(
            log,
            [
                "user_created bob",
                "user_created cy",
                "password_reset bob",
                "user_disabled bob",
                "oidc_unlinked cy",
                "user_deleted bob",
            ]
        );
    }

    /// The last admin who can sign in can't be demoted, turned off or deleted; user 1 can't
    /// be deleted at all.
    #[tokio::test]
    async fn the_last_admin_stays() {
        let (s, app) = server(on());
        let ada = set_up(&s, &app).await;
        let change = |id: i64, body: Value| {
            let (app, ada) = (app.clone(), ada.clone());
            async move {
                let uri = format!("/api/admin/users/{id}");
                call(&app, "PATCH", &uri, Some(&ada), Some(body)).await
            }
        };
        let demote = json!({ "role": "user", "disabled": null });
        let disable = json!({ "role": null, "disabled": true });
        for body in [&demote, &disable] {
            let a = change(FIRST_ADMIN, body.clone()).await;
            assert_eq!(
                (a.status, a.code()),
                (StatusCode::CONFLICT, "last_admin"),
                "{body}"
            );
        }
        let cy = db::test_user(&s.db(), "cy");
        let a = call(
            &app,
            "DELETE",
            &format!("/api/admin/users/{cy}"),
            Some(&ada),
            None,
        )
        .await;
        assert_eq!(a.status, StatusCode::NO_CONTENT);
        let first = call(&app, "DELETE", "/api/admin/users/1", Some(&ada), None).await;
        assert_eq!(first.code(), "first_admin");

        // With a second admin, the first can be demoted; then the second is the last.
        let bea = db::test_user(&s.db(), "bea");
        let promote = json!({ "role": "admin", "disabled": null });
        assert_eq!(change(bea, promote).await.body["role"], "admin");
        assert_eq!(
            change(FIRST_ADMIN, demote.clone()).await.body["role"],
            "user"
        );
        assert_eq!(
            db::user(&s.db(), FIRST_ADMIN).unwrap().unwrap().role,
            Role::User
        );
        db::set_role(&s.db(), FIRST_ADMIN, Role::Admin).unwrap();
        db::set_role(&s.db(), bea, Role::Admin).unwrap();
        // ada turns herself off with bea there; bea is then the last.
        assert_eq!(
            change(FIRST_ADMIN, disable.clone()).await.status,
            StatusCode::OK
        );
        let bea_last = db::last_admin(&s.db(), bea).unwrap();
        assert!(bea_last);
    }
}

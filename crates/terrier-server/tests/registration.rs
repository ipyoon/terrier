#![expect(
    clippy::tests_outside_test_module,
    reason = "Cargo compiles this integration test target only as a test"
)]

#[cfg(test)]
mod common;

use std::collections::BTreeSet;

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode},
};
use common::{TestApp, TestSession};
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use serde_json::{Value, json};
use terrier_server::{audit::Scope, error::ApiError};
use uuid::Uuid;

/// Writes fixture rows through an automatic audited transaction, as the triggers require.
async fn fixture(app: &TestApp, scope: Scope, sql: String) -> anyhow::Result<()> {
    terrier_server::audit::automatic(&app.db, scope, "Integration test fixture", |tx| {
        Box::pin(async move {
            tx.execute_unprepared(&sql)
                .await
                .map_err(|error| ApiError::Internal(error.into()))?;
            Ok(())
        })
    })
    .await
    .map_err(|error| anyhow::anyhow!("{error:?}"))
}

/// The fixture form: one optional text question, `school`.
const FORM: &str = r#"{"sections":[{"title":"Application","rows":[[{"id":"school","label":"School","type":"text","required":false}]]}]}"#;

/// Creates an active hackathon whose application deadline is `deadline` from now.
async fn hackathon(app: &TestApp, slug: &str, deadline: &str) -> anyhow::Result<Uuid> {
    let id = Uuid::new_v4();
    fixture(app, Scope::Global, format!(
        "INSERT INTO hackathon(id,slug,name,description,is_active,max_team_size,max_participants,location,contact_email,application_schema,data,directory_fields,application_deadline,team_formation_deadline,submission_deadline)
            VALUES('{id}','{slug}','Fixture','Fixture',true,4,100,'Campus','fixture@example.com','{FORM}','{{}}','[\"school\"]',clock_timestamp()+interval '{deadline}',clock_timestamp()+interval '2 days',clock_timestamp()+interval '3 days')"
    )).await?;
    Ok(id)
}

async fn organizer(
    app: &TestApp,
    hackathon: Uuid,
    user: Uuid,
    capabilities: &str,
) -> anyhow::Result<()> {
    fixture(app, Scope::HackathonExclusive(hackathon), format!(
        "INSERT INTO user_hackathon_role(user_id,hackathon_id,role) VALUES('{user}','{hackathon}','organizer');
         INSERT INTO organizer(user_id,hackathon_id,capabilities) VALUES('{user}','{hackathon}',ARRAY[{capabilities}]::capability[])"
    )).await
}

/// Adds a hacker whose application has been accepted and confirmed.
async fn attendee(
    app: &TestApp,
    hackathon: Uuid,
    user: Uuid,
    opt_in: bool,
    profile: Value,
) -> anyhow::Result<()> {
    fixture(app, Scope::HackathonExclusive(hackathon), format!(
        "INSERT INTO user_hackathon_role(user_id,hackathon_id,role,directory_opt_in,profile_data) VALUES('{user}','{hackathon}','hacker',{opt_in},'{profile}')"
    )).await?;
    fixture(app, Scope::Hackathon(hackathon), format!(
        "INSERT INTO application(id,user_id,hackathon_id,status,data,submitted_at,decision_released_at,attendance_status)
            VALUES(gen_random_uuid(),'{user}','{hackathon}','accepted','{{\"school\":\"CMU\"}}',clock_timestamp(),clock_timestamp(),'confirmed')"
    )).await
}

async fn send(
    app: &TestApp,
    session: Option<&TestSession>,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> anyhow::Result<(StatusCode, Value)> {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(session) = session {
        request = session.authorize(request);
    }
    let request = match body {
        Some(body) => request
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))?,
        None => request.body(Body::empty())?,
    };
    let response = app.send(request).await?;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await?;
    Ok((status, serde_json::from_slice(&bytes)?))
}

async fn put(
    app: &TestApp,
    session: &TestSession,
    path: &str,
    body: Value,
) -> anyhow::Result<(StatusCode, Value)> {
    send(app, Some(session), Method::PUT, path, Some(body)).await
}

async fn get(
    app: &TestApp,
    session: Option<&TestSession>,
    path: &str,
) -> anyhow::Result<(StatusCode, Value)> {
    send(app, session, Method::GET, path, None).await
}

fn user_ids(body: &Value) -> BTreeSet<String> {
    body["applications"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|application| application["user_id"].as_str().map(str::to_owned))
        .collect()
}

fn ids<const N: usize>(users: [Uuid; N]) -> BTreeSet<String> {
    users.iter().map(Uuid::to_string).collect()
}

async fn scalar(app: &TestApp, sql: &str) -> anyhow::Result<i64> {
    Ok(app
        .db
        .query_one_raw(Statement::from_string(DbBackend::Postgres, sql))
        .await?
        .ok_or_else(|| anyhow::anyhow!("missing scalar"))?
        .try_get("", "value")?)
}

#[tokio::test]
async fn applicant_saves_a_draft_then_submits_once() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let hacker = app.login("hacker").await?;
    hackathon(&app, "tartanhacks", "1 day").await?;
    let path = format!(
        "/api/hackathons/tartanhacks/applications/{}",
        hacker.user_id
    );

    let (status, _) = get(&app, Some(&hacker), &path).await?;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, draft) = put(&app, &hacker, &path, json!({"data": {"school": "CM"}})).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(draft["status"], Value::Null);
    assert_eq!(draft["draft_data"], json!({"school": "CM"}));
    assert_eq!(draft["data"], json!({}));
    assert_eq!(draft["submitted_at"], Value::Null);
    let role = scalar(&app, &format!(
        "SELECT count(*) AS value FROM user_hackathon_role WHERE user_id='{}' AND role='hacker' AND is_active",
        hacker.user_id
    )).await?;
    assert_eq!(role, 1);

    let (status, submitted) = put(
        &app,
        &hacker,
        &path,
        json!({"data": {"school": "CMU"}, "submit": true, "version": draft["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(submitted["status"], "pending");
    assert_eq!(submitted["data"], json!({"school": "CMU"}));
    assert_eq!(submitted["draft_data"], json!({"school": "CMU"}));
    assert!(submitted["submitted_at"].is_string());

    let revisions = "SELECT count(*) AS value FROM audit_event WHERE resource_type='application'";
    let before = scalar(&app, revisions).await?;
    let (status, retried) = put(
        &app,
        &hacker,
        &path,
        json!({"data": {"school": "CMU"}, "submit": true, "version": draft["version"]}),
    )
    .await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "a retry with the old version changes nothing"
    );
    assert_eq!(retried["submitted_at"], submitted["submitted_at"]);
    assert_eq!(retried["version"], submitted["version"]);
    assert_eq!(scalar(&app, revisions).await?, before);

    let (status, autosaved) = put(
        &app,
        &hacker,
        &path,
        json!({"data": {"school": "Carnegie Mellon"}, "version": submitted["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(autosaved["data"], json!({"school": "CMU"}));
    assert_eq!(
        autosaved["draft_data"],
        json!({"school": "Carnegie Mellon"})
    );
    assert_eq!(autosaved["submitted_at"], submitted["submitted_at"]);

    let (status, read) = get(&app, Some(&hacker), &path).await?;
    assert_eq!(status, StatusCode::OK);
    let mut expected = autosaved;
    expected["submitted_form_schema"] = serde_json::from_str(FORM)?;
    expected["can_manage"] = json!(false);
    assert_eq!(read, expected);
    app.close().await
}

#[tokio::test]
async fn application_writes_enforce_ownership_and_input() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let hacker = app.login("hacker").await?;
    let other = app.login("other").await?;
    hackathon(&app, "open", "1 day").await?;
    hackathon(&app, "closed", "-1 minute").await?;
    let own = format!("/api/hackathons/open/applications/{}", hacker.user_id);
    let body = json!({"data": {"school": "CMU"}, "submit": true});

    for (session, path, body, expected, code) in [
        (
            Some(&hacker),
            format!("/api/hackathons/open/applications/{}", other.user_id),
            body.clone(),
            StatusCode::FORBIDDEN,
            "forbidden",
        ),
        (
            None,
            own.clone(),
            body.clone(),
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
        ),
        (
            Some(&hacker),
            "/api/hackathons/open/applications/not-a-uuid".into(),
            body.clone(),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            Some(&hacker),
            format!("/api/hackathons/missing/applications/{}", hacker.user_id),
            body.clone(),
            StatusCode::NOT_FOUND,
            "not_found",
        ),
        (
            Some(&hacker),
            format!("/api/hackathons/closed/applications/{}", hacker.user_id),
            body.clone(),
            StatusCode::CONFLICT,
            "conflict",
        ),
        (
            Some(&hacker),
            own.clone(),
            json!({"data": ["school"]}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_failed",
        ),
        (
            Some(&hacker),
            own.clone(),
            json!({"data": {}, "status": "accepted"}),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
    ] {
        let (status, error) = send(&app, session, Method::PUT, &path, Some(body.clone())).await?;
        assert_eq!(status, expected, "{path} {body}");
        assert_eq!(error["code"], code, "{path} {body}");
    }
    assert_eq!(
        scalar(&app, "SELECT count(*) AS value FROM application").await?,
        0
    );

    app.close().await
}

#[tokio::test]
async fn decided_applications_are_read_only() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let hacker = app.login("hacker").await?;
    let id = hackathon(&app, "decided", "1 day").await?;
    let path = format!("/api/hackathons/decided/applications/{}", hacker.user_id);
    put(
        &app,
        &hacker,
        &path,
        json!({"data": {"school": "CMU"}, "submit": true}),
    )
    .await?;
    fixture(
        &app,
        Scope::Hackathon(id),
        format!(
            "UPDATE application SET status='rejected', decision_released_at=clock_timestamp() WHERE user_id='{}'",
            hacker.user_id
        ),
    )
    .await?;
    let (status, error) = put(&app, &hacker, &path, json!({"data": {"school": "Changed"}})).await?;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["code"], "conflict");
    let (_, read) = get(&app, Some(&hacker), &path).await?;
    assert_eq!(read["status"], "rejected");
    assert_eq!(read["draft_data"], json!({"school": "CMU"}));
    app.close().await
}

#[tokio::test]
async fn reviewers_see_applications_by_capability() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let staff = app.login("staff").await?;
    let drafter = app.login("drafter").await?;
    let pending = app.login("pending").await?;
    let confirmed = app.login("confirmed").await?;
    let id = hackathon(&app, "review", "1 day").await?;
    let elsewhere = hackathon(&app, "elsewhere", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    organizer(&app, id, staff.user_id, "").await?;
    organizer(&app, elsewhere, drafter.user_id, "'hackathon_admin'").await?;
    attendee(&app, id, confirmed.user_id, false, json!({})).await?;
    for (session, submit) in [(&drafter, false), (&pending, true)] {
        let path = format!("/api/hackathons/review/applications/{}", session.user_id);
        let (status, _) = put(
            &app,
            session,
            &path,
            json!({"data": {"school": "CMU"}, "submit": submit}),
        )
        .await?;
        assert_eq!(status, StatusCode::OK);
    }

    let list = "/api/hackathons/review/applications";
    let (status, body) = get(&app, Some(&manager), list).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(user_ids(&body), ids([pending.user_id, confirmed.user_id]));
    assert_eq!(body["can_manage"], true);
    assert!(body["applications"][0].get("draft_data").is_none());

    let (_, body) = get(&app, Some(&manager), &format!("{list}?status=pending")).await?;
    assert_eq!(user_ids(&body), ids([pending.user_id]));

    let (status, body) = get(&app, Some(&staff), list).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(user_ids(&body), ids([confirmed.user_id]));
    assert_eq!(body["can_manage"], false);
    let (_, detail) = get(&app, Some(&staff), &format!("{list}/{}", confirmed.user_id)).await?;
    assert_eq!(detail["can_manage"], false);

    for (path, expected) in [
        (format!("{list}/{}", pending.user_id), StatusCode::OK),
        (format!("{list}/{}", drafter.user_id), StatusCode::NOT_FOUND),
    ] {
        let (status, _) = get(&app, Some(&manager), &path).await?;
        assert_eq!(status, expected, "{path}");
    }
    for (path, expected) in [
        (format!("{list}/{}", confirmed.user_id), StatusCode::OK),
        (format!("{list}/{}", pending.user_id), StatusCode::NOT_FOUND),
    ] {
        let (status, _) = get(&app, Some(&staff), &path).await?;
        assert_eq!(status, expected, "{path}");
    }

    for (session, path, expected) in [
        (&pending, list.to_owned(), StatusCode::FORBIDDEN),
        (
            &pending,
            format!("{list}/{}", confirmed.user_id),
            StatusCode::FORBIDDEN,
        ),
        (&drafter, list.to_owned(), StatusCode::FORBIDDEN),
        (
            &manager,
            format!("{list}?status=maybe"),
            StatusCode::BAD_REQUEST,
        ),
        (
            &manager,
            "/api/hackathons/elsewhere/applications".to_owned(),
            StatusCode::FORBIDDEN,
        ),
    ] {
        let (status, _) = get(&app, Some(session), &path).await?;
        assert_eq!(status, expected, "{path}");
    }
    app.close().await
}

#[tokio::test]
async fn directory_shows_opted_in_participants_to_attendees() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let visible = app.login("visible").await?;
    let hidden = app.login("hidden").await?;
    let applicant = app.login("applicant").await?;
    let staff = app.login("staff").await?;
    let id = hackathon(&app, "directory", "1 day").await?;
    attendee(
        &app,
        id,
        visible.user_id,
        true,
        json!({"school": "CMU", "phone": "555-0100"}),
    )
    .await?;
    attendee(&app, id, hidden.user_id, false, json!({"school": "Pitt"})).await?;
    organizer(&app, id, staff.user_id, "").await?;
    put(
        &app,
        &applicant,
        &format!(
            "/api/hackathons/directory/applications/{}",
            applicant.user_id
        ),
        json!({"data": {}, "submit": true}),
    )
    .await?;

    let path = "/api/hackathons/directory/users";
    let expected = json!({"users": [
        {"user_id": visible.user_id, "display_name": "visible", "profile": {"school": "CMU"}}
    ]});
    for session in [&hidden, &staff] {
        let (status, body) = get(&app, Some(session), path).await?;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, expected);
    }
    for (session, path, expected) in [
        (Some(&applicant), path, StatusCode::FORBIDDEN),
        (None, path, StatusCode::UNAUTHORIZED),
        (
            Some(&visible),
            "/api/hackathons/missing/users",
            StatusCode::NOT_FOUND,
        ),
    ] {
        let (status, _) = get(&app, session, path).await?;
        assert_eq!(status, expected, "{path}");
    }
    app.close().await
}

#[tokio::test]
async fn existing_applicant_can_review_without_losing_membership() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let id = hackathon(&app, "registration", "1 day").await?;
    let admin = app.login("admin").await?;
    let applicant = app.login("applicant").await?;
    organizer(&app, id, admin.user_id, "'hackathon_admin'").await?;
    let application = format!(
        "/api/hackathons/registration/applications/{}",
        applicant.user_id
    );
    let (status, _) = put(
        &app,
        &applicant,
        &application,
        json!({"data": {}, "submit": true}),
    )
    .await?;
    assert!(status.is_success());

    let organizers = "/api/hackathons/registration/organizers";
    let response = app
        .send(
            admin
                .authorize(Request::post(organizers))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "user_id": applicant.user_id,
                        "capabilities": ["application_management"]
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(response.status(), StatusCode::CREATED);
    let listing = "/api/hackathons/registration/applications";
    assert_eq!(
        get(&app, Some(&applicant), listing).await?.0,
        StatusCode::OK
    );

    let response = app
        .send(
            admin
                .authorize(Request::patch(format!(
                    "{organizers}/{}",
                    applicant.user_id
                )))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"is_active":false}"#))?,
        )
        .await?;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        get(&app, Some(&applicant), listing).await?.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        get(&app, Some(&applicant), &application).await?.0,
        StatusCode::OK
    );
    app.close().await
}

/// Replaces the hackathon's application form.
async fn set_form(app: &TestApp, hackathon: Uuid, form: Value) -> anyhow::Result<()> {
    fixture(
        app,
        Scope::HackathonExclusive(hackathon),
        format!("UPDATE hackathon SET application_schema='{form}' WHERE id='{hackathon}'"),
    )
    .await
}

#[tokio::test]
async fn reviewer_gets_the_submitted_form_after_edits() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let hacker = app.login("hacker").await?;
    let reviewer = app.login("reviewer").await?;
    let id = hackathon(&app, "tartanhacks", "1 day").await?;
    organizer(&app, id, reviewer.user_id, "'application_management'").await?;
    let path = format!(
        "/api/hackathons/tartanhacks/applications/{}",
        hacker.user_id
    );

    let original = json!({"sections": [{"title": "Application", "rows": [[
        {"id": "school", "label": "School", "type": "single_choice", "required": true,
         "options": [{"id": "other", "label": "Other College/University"}]}
    ], [
        {"id": "other_school", "label": "College/University", "type": "text", "required": true,
         "show_when": {"field_id": "school", "value": "other", "inline": true}}
    ]]}]});
    set_form(&app, id, original.clone()).await?;
    let answers = json!({"school": "other", "other_school": "Example University"});
    let (status, draft) = put(&app, &hacker, &path, json!({"data": answers})).await?;
    assert_eq!(status, StatusCode::OK, "{draft}");
    let (status, detail) = get(&app, Some(&hacker), &path).await?;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail.get("submitted_form_schema"), Some(&Value::Null));

    let (status, submitted) = put(
        &app,
        &hacker,
        &path,
        json!({"data": answers, "submit": true, "version": draft["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    set_form(&app, id, serde_json::from_str(FORM)?).await?;

    let (status, detail) = get(&app, Some(&reviewer), &path).await?;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["data"], answers);
    assert_eq!(detail["submitted_form_schema"], original);
    assert_eq!(detail["can_manage"], true);
    let (status, list) = get(
        &app,
        Some(&reviewer),
        "/api/hackathons/tartanhacks/applications",
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        list["applications"][0]["submitted_choice_labels"],
        json!({"school": {"other": "Other College/University"}})
    );
    assert_eq!(
        list["applications"][0]["submitted_inline_answers"],
        json!({"school": {"other": "Example University"}})
    );
    assert!(detail.get("draft_data").is_none());

    app.close().await
}

fn error_fields(error: &Value) -> BTreeSet<String> {
    error["fields"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, _)| key.clone())
        .collect()
}

#[tokio::test]
async fn answers_are_checked_against_the_form() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let hacker = app.login("hacker").await?;
    let id = hackathon(&app, "tartanhacks", "1 day").await?;
    set_form(
        &app,
        id,
        json!({"sections": [{"title": "Application", "rows": [[
            {"id": "school", "label": "School", "type": "text", "required": true},
            {"id": "year", "label": "Graduation year", "type": "number", "required": true},
            {"id": "shirt", "label": "Shirt size", "type": "single_choice", "required": false,
             "options": [{"id": "s", "label": "Small"}, {"id": "m", "label": "Medium"}]},
            {"id": "conduct", "label": "I agree to the code of conduct", "type": "checkbox",
             "required": true}
        ]]}]}),
    )
    .await?;
    let path = format!(
        "/api/hackathons/tartanhacks/applications/{}",
        hacker.user_id
    );

    let (status, error) = put(
        &app,
        &hacker,
        &path,
        json!({"data": {"school": 1, "shirt": "xl", "github": "ada"}}),
    )
    .await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "validation_failed");
    assert_eq!(
        error_fields(&error),
        ["data.github", "data.school", "data.shirt"]
            .map(str::to_owned)
            .into()
    );
    assert_eq!(
        scalar(
            &app,
            "SELECT (SELECT count(*) FROM application) + (SELECT count(*) FROM user_hackathon_role) AS value"
        )
        .await?,
        0,
        "a rejected first save creates neither the application nor the membership"
    );

    let (status, draft) = put(&app, &hacker, &path, json!({"data": {"school": "CMU"}})).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "drafts may leave required questions blank"
    );
    assert_eq!(draft["draft_data"], json!({"school": "CMU"}));

    let (status, error) = put(
        &app,
        &hacker,
        &path,
        json!({"data": {"school": "CMU", "conduct": false}, "submit": true,
            "version": draft["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        error_fields(&error),
        ["data.conduct", "data.year"].map(str::to_owned).into()
    );
    let (_, unchanged) = get(&app, Some(&hacker), &path).await?;
    assert_eq!(
        unchanged["status"],
        Value::Null,
        "a rejected submission stays a draft"
    );
    assert_eq!(unchanged["draft_data"], json!({"school": "CMU"}));

    let answers = json!({"school": "CMU", "year": 2027, "shirt": "m", "conduct": true});
    let (status, submitted) = put(
        &app,
        &hacker,
        &path,
        json!({"data": answers, "submit": true, "version": draft["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    assert_eq!(submitted["status"], "pending");
    assert_eq!(submitted["data"], answers);

    app.close().await
}

#[tokio::test]
async fn conditional_answers_stay_in_the_draft_when_hidden() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let hacker = app.login("hacker").await?;
    let reviewer = app.login("reviewer").await?;
    let id = hackathon(&app, "tartanhacks", "1 day").await?;
    organizer(&app, id, reviewer.user_id, "'application_management'").await?;
    let form = json!({"sections": [
        {"title": "School", "rows": [[
            {"id": "school", "label": "School", "type": "single_choice", "required": true,
             "options": [{"id": "cmu", "label": "Carnegie Mellon University"},
                         {"id": "other", "label": "Other"}]}
        ]]},
        {"title": "College", "rows": [[
            {"id": "college", "label": "College", "type": "text", "required": true,
             "show_when": {"field_id": "school", "value": "cmu"}}
        ]]}
    ]});
    set_form(&app, id, form.clone()).await?;
    let path = format!(
        "/api/hackathons/tartanhacks/applications/{}",
        hacker.user_id
    );

    let (status, error) = put(
        &app,
        &hacker,
        &path,
        json!({"data": {"school": "cmu"}, "submit": true}),
    )
    .await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(
        error_fields(&error),
        BTreeSet::from(["data.college".into()])
    );

    let answers = json!({"school": "other", "college": "SCS"});
    let request = json!({"data": answers, "submit": true});
    let (status, submitted) = put(&app, &hacker, &path, request.clone()).await?;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    assert_eq!(submitted["draft_data"], answers);
    assert_eq!(submitted["data"], json!({"school": "other"}));

    let (status, retry) = put(&app, &hacker, &path, request).await?;
    assert_eq!(status, StatusCode::OK, "{retry}");
    assert_eq!(retry["version"], submitted["version"]);

    let (status, detail) = get(&app, Some(&reviewer), &path).await?;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["submitted_form_schema"], form);
    assert_eq!(detail["data"], json!({"school": "other"}));
    assert!(detail.get("draft_data").is_none());

    let (status, updated) = put(
        &app,
        &hacker,
        &path,
        json!({"data": {"school": "cmu", "college": "SCS"}, "submit": true,
               "version": submitted["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["data"], json!({"school": "cmu", "college": "SCS"}));

    app.close().await
}

#[tokio::test]
async fn read_only_applications_report_conflicts_before_answer_errors() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let hacker = app.login("hacker").await?;
    let id = hackathon(&app, "tartanhacks", "1 day").await?;
    let path = format!(
        "/api/hackathons/tartanhacks/applications/{}",
        hacker.user_id
    );
    let (status, _) = put(
        &app,
        &hacker,
        &path,
        json!({"data": {"school": "CMU"}, "submit": true}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    fixture(
        &app,
        Scope::Hackathon(id),
        format!(
            "UPDATE application SET status='rejected', decision_released_at=clock_timestamp() WHERE user_id='{}'",
            hacker.user_id
        ),
    )
    .await?;

    let (status, error) = put(&app, &hacker, &path, json!({"data": {"unknown": true}})).await?;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        error["message"],
        "This application can no longer be edited."
    );

    app.close().await
}

#[tokio::test]
async fn an_invalid_stored_form_fails_loudly() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let hacker = app.login("hacker").await?;
    let id = hackathon(&app, "tartanhacks", "1 day").await?;
    let path = format!(
        "/api/hackathons/tartanhacks/applications/{}",
        hacker.user_id
    );
    for form in [
        json!({"sections": [{"title": "Application", "rows": [[{"id": "school", "type": "essay"}]]}]}),
        json!({"sections": [{"title": "Application", "rows": [[{"id": "portfolio", "label": "Portfolio", "type": "file", "required": false}]]}]}),
    ] {
        set_form(&app, id, form.clone()).await?;
        let (status, error) = put(&app, &hacker, &path, json!({"data": {}})).await?;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{form}");
        assert_eq!(error["code"], "internal_error");
        assert_eq!(
            scalar(&app, "SELECT count(*) AS value FROM application").await?,
            0
        );
    }

    app.close().await
}

#[tokio::test]
async fn saves_based_on_an_old_version_are_stale() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let hacker = app.login("hacker").await?;
    let other = app.login("other").await?;
    hackathon(&app, "tartanhacks", "1 day").await?;
    let path = format!(
        "/api/hackathons/tartanhacks/applications/{}",
        hacker.user_id
    );
    let (_, opened) = put(&app, &hacker, &path, json!({"data": {"school": "CMU"}})).await?;

    let first_tab = json!({"data": {"school": "Pitt"}, "version": opened["version"]});
    let (status, saved) = put(&app, &hacker, &path, first_tab).await?;
    assert_eq!(status, StatusCode::OK);
    assert_ne!(saved["version"], opened["version"]);

    for second_tab in [
        json!({"data": {"school": "CMU", "shirt": "m"}, "version": opened["version"]}),
        json!({"data": {"school": "CMU", "shirt": "m"}}),
        json!({"data": {"school": "CMU"}, "submit": true, "version": opened["version"]}),
    ] {
        let (status, error) = put(&app, &hacker, &path, second_tab.clone()).await?;
        assert_eq!(status, StatusCode::CONFLICT, "{second_tab}");
        assert_eq!(error["code"], "stale_revision");
    }
    let (_, read) = get(&app, Some(&hacker), &path).await?;
    assert_eq!(read["draft_data"], json!({"school": "Pitt"}));
    assert_eq!(read["status"], Value::Null);

    let new_path = format!("/api/hackathons/tartanhacks/applications/{}", other.user_id);
    let (status, error) = put(&app, &other, &new_path, json!({"data": {}, "version": 1})).await?;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "a new application has no version yet"
    );
    assert_eq!(error["code"], "stale_revision");
    app.close().await
}

#[tokio::test]
async fn form_edits_keep_saved_answers() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let hacker = app.login("hacker").await?;
    let id = hackathon(&app, "tartanhacks", "1 day").await?;
    let path = format!(
        "/api/hackathons/tartanhacks/applications/{}",
        hacker.user_id
    );
    set_form(
        &app,
        id,
        json!({"sections": [{"title": "Application", "rows": [[
            {"id": "school", "label": "School", "type": "text", "required": true},
            {"id": "github", "label": "GitHub", "type": "text", "required": false},
            {"id": "shirt", "label": "Shirt size", "type": "single_choice", "required": false,
             "options": [{"id": "s", "label": "Small"}, {"id": "xl", "label": "XL"}]}
        ]]}]}),
    )
    .await?;
    let answers = json!({"school": "CMU", "github": "ada", "shirt": "xl"});
    let (status, draft) = put(&app, &hacker, &path, json!({"data": answers})).await?;
    assert_eq!(status, StatusCode::OK);
    set_form(
        &app,
        id,
        json!({"sections": [{"title": "Application", "rows": [[
            {"id": "school", "label": "School", "type": "text", "required": true},
            {"id": "shirt", "label": "Shirt size", "type": "single_choice", "required": false,
             "options": [{"id": "s", "label": "Small"}]}
        ]]}]}),
    )
    .await?;

    let edited = json!({"school": "Pitt", "github": "ada", "shirt": "xl"});
    let (status, saved) = put(
        &app,
        &hacker,
        &path,
        json!({"data": edited, "version": draft["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["draft_data"], edited);

    let (status, error) = put(
        &app,
        &hacker,
        &path,
        json!({"data": edited, "submit": true, "version": saved["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        error_fields(&error),
        ["data.shirt"].map(str::to_owned).into()
    );

    let (status, error) = put(
        &app,
        &hacker,
        &path,
        json!({"data": {"school": "Pitt", "github": "ada-l"}, "version": saved["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        error_fields(&error),
        ["data.github"].map(str::to_owned).into()
    );

    let kept = json!({"school": "Pitt", "github": "ada"});
    let (status, submitted) = put(
        &app,
        &hacker,
        &path,
        json!({"data": kept, "submit": true, "version": saved["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    assert_eq!(submitted["data"], kept);
    app.close().await
}

#[tokio::test]
async fn applicant_can_withdraw_a_pending_application() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    hackathon(&app, "withdrawal", "1 day").await?;
    let owner = app.login("withdrawal-owner").await?;
    let other = app.login("withdrawal-other").await?;
    let path = format!("/api/hackathons/withdrawal/applications/{}", owner.user_id);
    let endpoint = format!("{path}/withdraw");

    let (status, submitted) = put(
        &app,
        &owner,
        &path,
        json!({"data": {"school": "CMU"}, "submit": true}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let body = json!({"version": submitted["version"]});
    let (status, _) = send(
        &app,
        Some(&other),
        Method::POST,
        &endpoint,
        Some(body.clone()),
    )
    .await?;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, withdrawn) = send(
        &app,
        Some(&owner),
        Method::POST,
        &endpoint,
        Some(body.clone()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(withdrawn["status"], "withdrawn");
    assert_eq!(withdrawn["data"], submitted["data"]);
    assert_eq!(withdrawn["submitted_at"], submitted["submitted_at"]);
    let (status, retry) = send(&app, Some(&owner), Method::POST, &endpoint, Some(body)).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(retry["version"], withdrawn["version"]);

    let (status, _) = put(
        &app,
        &owner,
        &path,
        json!({"data": {"school": "CMU"}, "submit": true, "version": withdrawn["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::CONFLICT);
    app.close().await
}

#[tokio::test]
async fn sign_in_values_replace_linked_answers() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let claims = json!({
        "given_name": "Ada", "family_name": "Lovelace",
        "school": "Carnegie Mellon University", "eduperson_scoped_affiliation": ["student@cmu.edu"]
    });
    let student = app
        .login_with_claims("student", claims.as_object().cloned().unwrap_or_default())
        .await?;
    let guest = app.login("guest").await?;
    let reviewer = app.login("reviewer").await?;
    let id = hackathon(&app, "tartanhacks", "1 day").await?;
    organizer(&app, id, reviewer.user_id, "'application_management'").await?;
    set_form(
        &app,
        id,
        json!({"sections": [{"title": "Application", "rows": [[
            {"id": "first", "label": "First name", "type": "text", "required": true,
             "identity": "given_name"},
            {"id": "email", "label": "Email", "type": "email", "required": true,
             "identity": "email"},
            {"id": "school", "label": "School", "type": "text", "required": true,
             "identity": "school"}
        ]]}]}),
    )
    .await?;

    let (status, profile) = get(&app, Some(&student), "/api/auth/status").await?;
    assert_eq!(status, StatusCode::OK, "{profile}");
    assert_eq!(profile["user"]["given_name"], "Ada");
    assert_eq!(profile["user"]["school"], "Carnegie Mellon University");

    let typed = json!({"first": "Mallory", "email": "mallory@example.com", "school": "Elsewhere"});
    let path = |session: &TestSession| {
        format!(
            "/api/hackathons/tartanhacks/applications/{}",
            session.user_id
        )
    };
    let (status, saved) = put(
        &app,
        &student,
        &path(&student),
        json!({"data": typed, "submit": true}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["data"],
        json!({"first": "Ada", "email": "student@example.com",
            "school": "Carnegie Mellon University"})
    );
    assert_eq!(
        saved["applicant"],
        json!({"email": "student@example.com", "display_name": "student",
            "given_name": "Ada", "family_name": "Lovelace"})
    );

    let (status, saved) = put(
        &app,
        &guest,
        &path(&guest),
        json!({"data": typed, "submit": true}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["data"],
        json!({"first": "Mallory", "email": "guest@example.com", "school": "Elsewhere"})
    );

    let (status, list) = get(
        &app,
        Some(&reviewer),
        "/api/hackathons/tartanhacks/applications",
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{list}");
    let emails: BTreeSet<&str> = list["applications"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|application| application["applicant"]["email"].as_str())
        .collect();
    assert_eq!(
        emails,
        BTreeSet::from(["guest@example.com", "student@example.com"])
    );
    app.close().await
}

/// Submits an application for `session` and returns its current version.
async fn submitted(app: &TestApp, session: &TestSession, slug: &str) -> anyhow::Result<Value> {
    let path = format!("/api/hackathons/{slug}/applications/{}", session.user_id);
    let (status, body) = put(
        app,
        session,
        &path,
        json!({"data": {"school": "CMU"}, "submit": true}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    Ok(body["version"].clone())
}

async fn decide(
    app: &TestApp,
    session: &TestSession,
    slug: &str,
    applicant: Uuid,
    body: Value,
) -> anyhow::Result<(StatusCode, Value)> {
    let path = format!("/api/hackathons/{slug}/applications/{applicant}/status");
    send(app, Some(session), Method::PATCH, &path, Some(body)).await
}

async fn release_targets(
    app: &TestApp,
    session: &TestSession,
    slug: &str,
) -> anyhow::Result<Vec<Value>> {
    let (_, list) = get(
        app,
        Some(session),
        &format!("/api/hackathons/{slug}/applications"),
    )
    .await?;
    Ok(list["applications"].as_array().cloned().unwrap_or_default())
}

async fn release(
    app: &TestApp,
    session: &TestSession,
    slug: &str,
    applicants: &[Uuid],
) -> anyhow::Result<(StatusCode, Value)> {
    let path = format!("/api/hackathons/{slug}/applications/release");
    let targets = release_targets(app, session, slug).await?;
    let applications = applicants
        .iter()
        .map(|id| {
            let user_id = id.to_string();
            let version = targets
                .iter()
                .find(|row| row["user_id"] == user_id)
                .and_then(|row| row["version"].as_i64())
                .unwrap_or(0);
            json!({"user_id": user_id, "version": version})
        })
        .collect::<Vec<_>>();
    send(
        app,
        Some(session),
        Method::POST,
        &path,
        Some(json!({"applications": applications})),
    )
    .await
}

async fn release_all(
    app: &TestApp,
    session: &TestSession,
    slug: &str,
) -> anyhow::Result<(StatusCode, Value)> {
    let path = format!("/api/hackathons/{slug}/applications/release-all");
    let applications = release_targets(app, session, slug)
        .await?
        .into_iter()
        .filter(|row| {
            row["published_status"].is_string()
                && matches!(
                    row["status"].as_str(),
                    Some("accepted" | "rejected" | "waitlisted")
                )
        })
        .map(|row| json!({"user_id": row["user_id"], "version": row["version"]}))
        .collect::<Vec<_>>();
    send(
        app,
        Some(session),
        Method::POST,
        &path,
        Some(json!({"applications": applications})),
    )
    .await
}

async fn decide_all(
    app: &TestApp,
    session: &TestSession,
    slug: &str,
    body: Value,
) -> anyhow::Result<(StatusCode, Value)> {
    let path = format!("/api/hackathons/{slug}/applications/decisions");
    send(app, Some(session), Method::POST, &path, Some(body)).await
}

#[tokio::test]
async fn managers_decide_and_explain_reversals() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let admin = app.login("admin").await?;
    let staff = app.login("staff").await?;
    let hacker = app.login("hacker").await?;
    let drafter = app.login("drafter").await?;
    let id = hackathon(&app, "decide", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    organizer(&app, id, admin.user_id, "'hackathon_admin'").await?;
    organizer(&app, id, staff.user_id, "").await?;
    let version = submitted(&app, &hacker, "decide").await?;
    let path = format!("/api/hackathons/decide/applications/{}", drafter.user_id);
    let (status, _) = put(&app, &drafter, &path, json!({"data": {}})).await?;
    assert_eq!(status, StatusCode::OK);

    let waitlist = json!({"status": "waitlisted", "version": version});
    for (session, applicant, body, expected) in [
        (
            &staff,
            hacker.user_id,
            waitlist.clone(),
            StatusCode::FORBIDDEN,
        ),
        (
            &hacker,
            hacker.user_id,
            waitlist.clone(),
            StatusCode::FORBIDDEN,
        ),
        (
            &manager,
            drafter.user_id,
            json!({"status": "accepted", "version": 1}),
            StatusCode::NOT_FOUND,
        ),
        (
            &manager,
            hacker.user_id,
            json!({"status": "pending", "version": version}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            &manager,
            hacker.user_id,
            json!({"status": "waitlisted", "version": 0}),
            StatusCode::CONFLICT,
        ),
    ] {
        let (status, _) = decide(&app, session, "decide", applicant, body.clone()).await?;
        assert_eq!(status, expected, "{body}");
    }

    let (status, waitlisted) = decide(&app, &manager, "decide", hacker.user_id, waitlist).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(waitlisted["status"], "waitlisted");
    assert_eq!(waitlisted["attendance_status"], Value::Null);
    assert_eq!(waitlisted["decision_released_at"], Value::Null);

    let (status, accepted) = decide(
        &app,
        &manager,
        "decide",
        hacker.user_id,
        json!({"status": "accepted", "version": waitlisted["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(accepted["attendance_status"], Value::Null);
    assert_eq!(accepted["decision_released_at"], Value::Null);

    let (status, released) = release(&app, &manager, "decide", &[hacker.user_id]).await?;
    assert_eq!(status, StatusCode::OK);
    let accepted = &released["applications"][0];
    assert_eq!(accepted["attendance_status"], "pending");
    assert_eq!(accepted["confirmation_deadline"], Value::Null);

    let reject = json!({"status": "rejected", "version": accepted["version"], "reason": "  "});
    let (status, error) = decide(&app, &manager, "decide", hacker.user_id, reject).await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(error["fields"].get("reason").is_some(), "{error}");
    let (status, rejected) = decide(
        &app,
        &manager,
        "decide",
        hacker.user_id,
        json!({"status": "rejected", "version": accepted["version"], "reason": "Duplicate account"}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rejected["attendance_status"], "pending");
    assert_eq!(rejected["published_status"], "accepted");
    let (_, published) = release(&app, &manager, "decide", &[hacker.user_id]).await?;
    let rejected = &published["applications"][0];
    assert_eq!(rejected["attendance_status"], Value::Null);
    let recorded = scalar(
        &app,
        &format!(
            "SELECT count(*) AS value FROM application WHERE user_id='{}'
                AND decided_by='{}' AND decision_reason='Duplicate account'
                AND reviewed_audit_id=submitted_audit_id",
            hacker.user_id, manager.user_id
        ),
    )
    .await?;
    assert_eq!(recorded, 1);

    let (status, reaccepted) = decide(
        &app,
        &admin,
        "decide",
        hacker.user_id,
        json!({"status": "accepted", "version": rejected["version"], "reason": "Appeal approved"}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reaccepted["status"], "accepted");
    assert_eq!(reaccepted["attendance_status"], Value::Null);
    assert_eq!(reaccepted["published_status"], "rejected");
    app.close().await
}

#[tokio::test]
async fn acceptance_sets_the_configured_confirmation_deadline() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let rolling = app.login("rolling").await?;
    let fixed = app.login("fixed").await?;
    let late = app.login("late").await?;
    let confirmed = app.login("confirmed").await?;
    let id = hackathon(&app, "confirm", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    attendee(&app, id, confirmed.user_id, false, json!({})).await?;
    let set = |sql: &str| {
        fixture(
            &app,
            Scope::HackathonExclusive(id),
            format!("UPDATE hackathon SET {sql} WHERE id='{id}'"),
        )
    };
    let accept = |version: &Value| json!({"status": "accepted", "version": version});

    set("confirmation_window_days=7, time_zone='America/Los_Angeles'").await?;
    let version = submitted(&app, &rolling, "confirm").await?;
    let (status, _) = decide(&app, &manager, "confirm", rolling.user_id, accept(&version)).await?;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = release(&app, &manager, "confirm", &[rolling.user_id]).await?;
    assert_eq!(status, StatusCode::OK);
    let in_window = scalar(
        &app,
        &format!(
            "SELECT count(*) AS value FROM application WHERE user_id='{}'
                AND confirmation_deadline AT TIME ZONE 'America/Los_Angeles' =
                    (decision_released_at AT TIME ZONE 'America/Los_Angeles')::date
                    + interval '8 days' - interval '1 microsecond'",
            rolling.user_id
        ),
    )
    .await?;
    assert_eq!(in_window, 1);

    set("confirmation_window_days=NULL, confirmation_deadline=clock_timestamp()+interval '2 days'")
        .await?;
    let version = submitted(&app, &fixed, "confirm").await?;
    let (status, _) = decide(&app, &manager, "confirm", fixed.user_id, accept(&version)).await?;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = release(&app, &manager, "confirm", &[fixed.user_id]).await?;
    assert_eq!(status, StatusCode::OK);
    let matches = scalar(
        &app,
        &format!(
            "SELECT count(*) AS value FROM application a JOIN hackathon h ON h.id=a.hackathon_id
                WHERE a.user_id='{}' AND a.confirmation_deadline=h.confirmation_deadline",
            fixed.user_id
        ),
    )
    .await?;
    assert_eq!(matches, 1);

    let version = submitted(&app, &late, "confirm").await?;
    set("confirmation_deadline=clock_timestamp()-interval '1 hour'").await?;
    let (status, _) = decide(&app, &manager, "confirm", late.user_id, accept(&version)).await?;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = release(&app, &manager, "confirm", &[late.user_id]).await?;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = release_all(&app, &manager, "confirm").await?;
    assert_eq!(status, StatusCode::CONFLICT);
    let unreleased = scalar(
        &app,
        &format!(
            "SELECT count(*) AS value FROM application WHERE user_id='{}'
                AND decision_released_at IS NULL AND attendance_status IS NULL",
            late.user_id
        ),
    )
    .await?;
    assert_eq!(unreleased, 1);

    let path = format!("/api/hackathons/confirm/applications/{}", confirmed.user_id);
    let (_, current) = get(&app, Some(&manager), &path).await?;
    let (status, _) = decide(
        &app,
        &manager,
        "confirm",
        confirmed.user_id,
        json!({"status": "rejected", "version": current["version"], "reason": "Capacity"}),
    )
    .await?;
    assert_eq!(status, StatusCode::CONFLICT);
    app.close().await
}

#[tokio::test]
async fn applicants_see_decisions_only_after_release() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let hacker = app.login("hacker").await?;
    let editor = app.login("editor").await?;
    let id = hackathon(&app, "release", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    fixture(
        &app,
        Scope::HackathonExclusive(id),
        format!("UPDATE hackathon SET confirmation_window_days=7 WHERE id='{id}'"),
    )
    .await?;
    let path = format!("/api/hackathons/release/applications/{}", hacker.user_id);
    let version = submitted(&app, &hacker, "release").await?;
    let (status, _) = decide(
        &app,
        &manager,
        "release",
        hacker.user_id,
        json!({"status": "accepted", "version": version}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);

    let (_, own) = get(&app, Some(&hacker), &path).await?;
    assert_eq!(own["status"], "pending");
    assert_eq!(own["attendance_status"], Value::Null);
    assert_eq!(own["confirmation_deadline"], Value::Null);
    assert_eq!(own["decision_released_at"], Value::Null);
    let (_, managed) = get(&app, Some(&manager), &path).await?;
    assert_eq!(managed["status"], "accepted");
    assert_eq!(managed["decision_released_at"], Value::Null);

    // A preliminary decision does not lock the application, since the applicant can't see it.
    let version = submitted(&app, &editor, "release").await?;
    let editor_path = format!("/api/hackathons/release/applications/{}", editor.user_id);
    let (status, _) = decide(
        &app,
        &manager,
        "release",
        editor.user_id,
        json!({"status": "rejected", "version": version}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let (_, current) = get(&app, Some(&editor), &editor_path).await?;
    let (status, edited) = put(
        &app,
        &editor,
        &editor_path,
        json!({"data": {"school": "Pitt"}, "submit": true, "version": current["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["status"], "pending");
    let (_, managed) = get(&app, Some(&manager), &editor_path).await?;
    assert_eq!(managed["status"], "pending");

    let (status, released) = release_all(&app, &manager, "release").await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(user_ids(&released), ids([hacker.user_id]));
    let (_, own) = get(&app, Some(&hacker), &path).await?;
    assert_eq!(own["status"], "accepted");
    assert_eq!(own["attendance_status"], "pending");
    assert_ne!(own["confirmation_deadline"], Value::Null);
    assert_ne!(own["decision_released_at"], Value::Null);
    let (status, _) = put(&app, &hacker, &path, json!({"data": {"school": "Pitt"}})).await?;
    assert_eq!(status, StatusCode::CONFLICT);

    let audited = scalar(
        &app,
        &format!(
            "SELECT count(*) AS value FROM audit_event WHERE resource_type='application'
                AND actor_user_id='{}' AND hackathon_id='{id}'
                AND before_data->>'decision_released_at' IS NULL
                AND after_data->>'decision_released_at' IS NOT NULL
                AND after_data->>'confirmation_deadline' IS NOT NULL",
            manager.user_id
        ),
    )
    .await?;
    assert_eq!(audited, 1);
    app.close().await
}

#[tokio::test]
async fn managers_release_selected_or_all_decisions() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let staff = app.login("staff").await?;
    let first = app.login("first").await?;
    let second = app.login("second").await?;
    let third = app.login("third").await?;
    let undecided = app.login("undecided").await?;
    let id = hackathon(&app, "batch", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    organizer(&app, id, staff.user_id, "").await?;
    let mut targets = Vec::new();
    for hacker in [&first, &second, &third] {
        let version = submitted(&app, hacker, "batch").await?;
        targets.push(json!({"user_id": hacker.user_id, "version": version}));
    }
    submitted(&app, &undecided, "batch").await?;
    let (status, accepted) = decide_all(
        &app,
        &manager,
        "batch",
        json!({"status": "accepted", "applications": targets[..2]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    assert_eq!(user_ids(&accepted), ids([first.user_id, second.user_id]));
    let (status, _) = decide_all(
        &app,
        &manager,
        "batch",
        json!({"status": "waitlisted", "applications": targets[2..]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);

    let unreleased = || {
        scalar(
            &app,
            "SELECT count(*) AS value FROM application
                WHERE preliminary_status IN ('accepted','waitlisted')",
        )
    };
    for (session, applicants, expected) in [
        (&staff, vec![first.user_id], StatusCode::FORBIDDEN),
        (&manager, vec![], StatusCode::UNPROCESSABLE_ENTITY),
        (
            &manager,
            vec![first.user_id, first.user_id],
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            &manager,
            vec![first.user_id, undecided.user_id],
            StatusCode::CONFLICT,
        ),
    ] {
        let (status, _) = release(&app, session, "batch", &applicants).await?;
        assert_eq!(status, expected, "{applicants:?}");
    }
    let (status, _) = release_all(&app, &staff, "batch").await?;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(unreleased().await?, 3);

    let snapshot = release_targets(&app, &manager, "batch").await?;
    let first_row = snapshot
        .iter()
        .find(|row| row["user_id"] == first.user_id.to_string())
        .unwrap();
    for (action, version) in [
        ("release", json!(0)),
        ("release-all", first_row["version"].clone()),
    ] {
        let (status, body) = send(
            &app,
            Some(&manager),
            Method::POST,
            &format!("/api/hackathons/batch/applications/{action}"),
            Some(json!({"applications": [{"user_id": first.user_id, "version": version}]})),
        )
        .await?;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["code"], "stale_revision");
        assert_eq!(unreleased().await?, 3);
    }

    let (status, released) = release(&app, &manager, "batch", &[first.user_id]).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(user_ids(&released), ids([first.user_id]));
    assert_eq!(released["applications"][0]["attendance_status"], "pending");
    assert_eq!(unreleased().await?, 2);
    let (_, own) = get(
        &app,
        Some(&second),
        &format!("/api/hackathons/batch/applications/{}", second.user_id),
    )
    .await?;
    assert_eq!(own["status"], "pending");

    let (status, again) = release(&app, &manager, "batch", &[first.user_id]).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(user_ids(&again), BTreeSet::new());

    let (status, rest) = release_all(&app, &manager, "batch").await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(user_ids(&rest), ids([second.user_id, third.user_id]));
    assert_eq!(unreleased().await?, 0);
    let (_, own) = get(
        &app,
        Some(&third),
        &format!("/api/hackathons/batch/applications/{}", third.user_id),
    )
    .await?;
    assert_eq!(own["status"], "waitlisted");
    assert_eq!(own["attendance_status"], Value::Null);
    let (status, none) = release_all(&app, &manager, "batch").await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(user_ids(&none), BTreeSet::new());
    app.close().await
}

#[tokio::test]
async fn bulk_decisions_change_all_or_nothing() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let first = app.login("first").await?;
    let second = app.login("second").await?;
    let id = hackathon(&app, "bulk", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    let first_version = submitted(&app, &first, "bulk").await?;
    let second_version = submitted(&app, &second, "bulk").await?;
    let both = json!([
        {"user_id": first.user_id, "version": first_version},
        {"user_id": second.user_id, "version": second_version},
    ]);

    for (body, expected) in [
        (
            json!({"status": "pending", "applications": both}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({"status": "accepted", "applications": []}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({"status": "accepted", "applications": [both[0], both[0]]}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({"status": "accepted", "applications": [
                {"user_id": manager.user_id, "version": 1}]}),
            StatusCode::FORBIDDEN,
        ),
    ] {
        let (status, _) = decide_all(&app, &manager, "bulk", body.clone()).await?;
        assert_eq!(status, expected, "{body}");
    }
    let (status, error) = decide_all(
        &app,
        &manager,
        "bulk",
        json!({"status": "accepted", "applications": [
            both[0], {"user_id": second.user_id, "version": 0}]}),
    )
    .await?;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.starts_with("second:")),
        "{error}"
    );
    let decided = scalar(
        &app,
        "SELECT count(*) AS value FROM application WHERE preliminary_status IS NOT NULL",
    )
    .await?;
    assert_eq!(decided, 0);

    let (status, accepted) = decide_all(
        &app,
        &manager,
        "bulk",
        json!({"status": "accepted", "applications": both}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let (status, released) = release_all(&app, &manager, "bulk").await?;
    assert_eq!(status, StatusCode::OK);
    let current: Vec<Value> = released["applications"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|application| json!({"user_id": application["user_id"], "version": application["version"]}))
        .collect();
    assert_eq!(current.len(), 2, "{accepted}");

    let (status, error) = decide_all(
        &app,
        &manager,
        "bulk",
        json!({"status": "rejected", "applications": current}),
    )
    .await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(error["fields"].get("reason").is_some(), "{error}");
    let (status, rejected) = decide_all(
        &app,
        &manager,
        "bulk",
        json!({"status": "rejected", "applications": current, "reason": "Capacity"}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    for application in rejected["applications"].as_array().into_iter().flatten() {
        assert_eq!(application["status"], "rejected");
        assert_eq!(application["published_status"], "accepted");
        assert_eq!(application["attendance_status"], "pending");
    }
    let (status, released) = release_all(&app, &manager, "bulk").await?;
    assert_eq!(status, StatusCode::OK);
    let released = released["applications"].as_array().unwrap();
    assert_eq!(released.len(), 2);
    for application in released {
        assert_eq!(application["status"], "rejected");
        assert_eq!(application["attendance_status"], Value::Null);
        assert_eq!(application["published_status"], Value::Null);
    }
    app.close().await
}

#[tokio::test]
async fn withdrawn_applications_cannot_be_decided() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let hacker = app.login("hacker").await?;
    let id = hackathon(&app, "withdrawn", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    let version = submitted(&app, &hacker, "withdrawn").await?;

    let (status, error) = decide(
        &app,
        &manager,
        "withdrawn",
        hacker.user_id,
        json!({"status": "withdrawn", "version": version}),
    )
    .await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(error["fields"].get("status").is_some(), "{error}");

    let path = format!(
        "/api/hackathons/withdrawn/applications/{}/withdraw",
        hacker.user_id
    );
    let body = json!({"version": version});
    let (status, withdrawn) = send(&app, Some(&hacker), Method::POST, &path, Some(body)).await?;
    assert_eq!(status, StatusCode::OK);

    for decision in ["accepted", "waitlisted", "rejected"] {
        let (status, error) = decide(
            &app,
            &manager,
            "withdrawn",
            hacker.user_id,
            json!({"status": decision, "version": withdrawn["version"]}),
        )
        .await?;
        assert_eq!(status, StatusCode::CONFLICT, "{decision}");
        assert_eq!(error["code"], "conflict", "{decision}");
    }
    app.close().await
}

async fn export(
    app: &TestApp,
    session: &TestSession,
    slug: &str,
    body: Value,
) -> anyhow::Result<(StatusCode, String)> {
    let request = session
        .authorize(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/hackathons/{slug}/applications/export")),
        )
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))?;
    let response = app.send(request).await?;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await?;
    Ok((status, String::from_utf8(bytes.to_vec())?))
}

#[tokio::test]
async fn managers_export_submitted_applications_as_csv() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let staff = app.login("staff").await?;
    let hacker = app.login("hacker").await?;
    let drafter = app.login("drafter").await?;
    let id = hackathon(&app, "export", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    organizer(&app, id, staff.user_id, "").await?;
    let form = |size: &str| {
        json!({"sections": [{"title": "About you", "rows": [
            [{"id": "school", "label": "School", "type": "text", "required": false}],
            [{"id": "size", "label": "Size", "type": "dropdown", "required": false,
              "options": [{"id": "l", "label": size}]}],
            [{"id": "resume", "label": "Resume", "type": "file", "required": false}]
        ]}]})
    };
    set_form(&app, id, form("Large")).await?;
    let path = format!("/api/hackathons/export/applications/{}", hacker.user_id);
    let (status, _) = put(
        &app,
        &hacker,
        &path,
        json!({"data": {"school": "=CMU", "size": "l"}, "submit": true}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    set_form(&app, id, form("Extra large")).await?;
    let path = format!("/api/hackathons/export/applications/{}", drafter.user_id);
    let (status, _) = put(&app, &drafter, &path, json!({"data": {"school": "Pitt"}})).await?;
    assert_eq!(status, StatusCode::OK);

    let (status, csv) = export(
        &app,
        &manager,
        "export",
        json!({"fields": ["school", "size"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        csv,
        "\u{feff}\"Name\",\"Email\",\"Status\",\"School\",\"Size\"\r\n\
         \"hacker\",\"hacker@example.com\",\"pending\",\"'=CMU\",\"Large\"\r\n"
    );
    let (_, csv) = export(&app, &manager, "export", json!({"status": "accepted"})).await?;
    assert_eq!(csv, "\u{feff}\"Name\",\"Email\",\"Status\"\r\n");
    let exports = scalar(
        &app,
        &format!(
            "SELECT count(*) AS value FROM audit_event WHERE action='accessed'
                AND hackathon_id='{id}' AND actor_user_id='{}'",
            manager.user_id
        ),
    )
    .await?;
    assert_eq!(exports, 2);

    for (session, body, expected) in [
        (&staff, json!({}), StatusCode::FORBIDDEN),
        (&hacker, json!({}), StatusCode::FORBIDDEN),
        (
            &manager,
            json!({"fields": ["shirt"]}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            &manager,
            json!({"fields": ["resume"]}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            &manager,
            json!({"fields": ["school", "school"]}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            &manager,
            json!({"status": "maybe"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let (status, _) = export(&app, session, "export", body.clone()).await?;
        assert_eq!(status, expected, "{body}");
    }
    app.close().await
}

#[tokio::test]
async fn waitlisted_applicant_sees_acceptance_only_after_release_and_can_confirm()
-> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let applicant = app.login("applicant").await?;
    let id = hackathon(&app, "offer", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    let path = format!("/api/hackathons/offer/applications/{}", applicant.user_id);
    let endpoint = format!("{path}/attendance");

    let version = submitted(&app, &applicant, "offer").await?;
    let (status, _) = decide(
        &app,
        &manager,
        "offer",
        applicant.user_id,
        json!({"status":"waitlisted","version":version}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let (status, released) = release(&app, &manager, "offer", &[applicant.user_id]).await?;
    assert_eq!(status, StatusCode::OK);
    let (status, preliminary) = decide(
        &app,
        &manager,
        "offer",
        applicant.user_id,
        json!({"status":"accepted","version":released["applications"][0]["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preliminary["status"], "accepted");
    assert_eq!(preliminary["published_status"], "waitlisted");
    let (_, own) = get(&app, Some(&applicant), &path).await?;
    assert_eq!(own["status"], "waitlisted");
    assert_eq!(own["published_status"], Value::Null);
    let (status, _) = send(
        &app,
        Some(&applicant),
        Method::POST,
        &endpoint,
        Some(json!({"attending":true,"version":own["version"]})),
    )
    .await?;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _) = release_all(&app, &manager, "offer").await?;
    assert_eq!(status, StatusCode::OK);
    let (_, offer) = get(&app, Some(&applicant), &path).await?;
    assert_eq!(offer["status"], "accepted");
    assert_eq!(offer["attendance_status"], "pending");

    for (actor, expected) in [
        (&manager, StatusCode::FORBIDDEN),
        (&applicant, StatusCode::OK),
        (&applicant, StatusCode::OK),
    ] {
        let (status, response) = send(
            &app,
            Some(actor),
            Method::POST,
            &endpoint,
            Some(json!({"attending":true,"version":offer["version"]})),
        )
        .await?;
        assert_eq!(status, expected);
        if expected == StatusCode::OK {
            assert_eq!(response["attendance_status"], "confirmed");
        }
    }
    app.close().await
}

#[tokio::test]
async fn edit_setting_locks_submitted_answers_but_allows_drafts_and_retries() -> anyhow::Result<()>
{
    let app = TestApp::new().await?;
    let hacker = app.login("edit-setting-applicant").await?;
    let id = hackathon(&app, "edit-setting", "1 day").await?;
    fixture(
        &app,
        Scope::HackathonExclusive(id),
        format!("UPDATE hackathon SET allow_application_edits=false WHERE id='{id}'"),
    )
    .await?;
    let path = format!(
        "/api/hackathons/edit-setting/applications/{}",
        hacker.user_id
    );
    let (status, draft) = put(&app, &hacker, &path, json!({"data":{"school":"CMU"}})).await?;
    assert_eq!(status, StatusCode::OK);
    let submit = json!({"data":{"school":"Pitt"},"version":draft["version"],"submit":true});
    let (status, saved) = put(&app, &hacker, &path, submit.clone()).await?;
    assert_eq!(status, StatusCode::OK);
    let (status, retry) = put(&app, &hacker, &path, submit).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(retry["version"], saved["version"]);
    for submit in [false, true] {
        let (status, _) = put(
            &app,
            &hacker,
            &path,
            json!({"data":{"school":"CMU"},"version":saved["version"],"submit":submit}),
        )
        .await?;
        assert_eq!(status, StatusCode::CONFLICT);
    }
    fixture(
        &app,
        Scope::HackathonExclusive(id),
        format!("UPDATE hackathon SET allow_application_edits=true WHERE id='{id}'"),
    )
    .await?;
    let (status, updated) = put(
        &app,
        &hacker,
        &path,
        json!({"data":{"school":"CMU"},"version":saved["version"],"submit":true}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["data"]["school"], "CMU");
    app.close().await
}

#[tokio::test]
async fn decision_edit_lock_keeps_the_outcome_private() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let hacker = app.login("decision-lock-applicant").await?;
    let manager = app.login("decision-lock-manager").await?;
    let id = hackathon(&app, "decision-lock", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    fixture(
        &app,
        Scope::HackathonExclusive(id),
        format!("UPDATE hackathon SET lock_application_edits_on_decision=true WHERE id='{id}'"),
    )
    .await?;
    let path = format!(
        "/api/hackathons/decision-lock/applications/{}",
        hacker.user_id
    );
    let version = submitted(&app, &hacker, "decision-lock").await?;
    let (status, edited) = put(
        &app,
        &hacker,
        &path,
        json!({"data":{"school":"Pitt"},"version":version,"submit":true}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{edited}");
    let (status, decision) = decide(
        &app,
        &manager,
        "decision-lock",
        hacker.user_id,
        json!({"status":"rejected","version":edited["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{decision}");
    let (status, own) = get(&app, Some(&hacker), &path).await?;
    assert_eq!(status, StatusCode::OK, "{own}");
    assert_eq!(own["status"], "pending");
    assert_eq!(own["edits_locked"], true);
    assert!(own["published_status"].is_null());
    assert!(own["decision_released_at"].is_null());

    for submit in [false, true] {
        let (status, body) = put(
            &app,
            &hacker,
            &path,
            json!({"data":{"school":"CMU"},"version":own["version"],"submit":submit}),
        )
        .await?;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
    }
    let (_, managed) = get(&app, Some(&manager), &path).await?;
    assert_eq!(managed["status"], "rejected");
    assert_eq!(managed["version"], decision["version"]);
    app.close().await
}

#[tokio::test]
async fn decision_email_snapshots_follow_releases() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("email-manager").await?;
    let first = app.login("first-applicant").await?;
    let second = app.login("second-applicant").await?;
    let id = hackathon(&app, "emails", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;

    fixture(
        &app,
        Scope::HackathonExclusive(id),
        format!("UPDATE hackathon SET confirmation_window_days=7 WHERE id='{id}'"),
    )
    .await?;
    let path = "/api/hackathons/emails/decision-email";
    assert_eq!(
        get(&app, Some(&first), path).await?.0,
        StatusCode::FORBIDDEN
    );
    let (status, mut configuration) = get(&app, Some(&manager), path).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(configuration["settings"]["enabled"], false);
    configuration["settings"]["enabled"] = json!(true);
    configuration["settings"]["accepted"]["subject"] = json!("Welcome to {hackathon}");
    assert_eq!(
        put(&app, &manager, path, configuration.clone()).await?.0,
        StatusCode::OK
    );
    assert_eq!(
        put(&app, &manager, path, configuration).await?.0,
        StatusCode::CONFLICT
    );

    let mut targets = Vec::new();
    for applicant in [&first, &second] {
        let version = submitted(&app, applicant, "emails").await?;
        targets.push(json!({"user_id": applicant.user_id, "version": version}));
    }
    let (status, _) = decide_all(
        &app,
        &manager,
        "emails",
        json!({"status": "accepted", "applications": targets}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let count = || scalar(&app, "SELECT count(*) AS value FROM decision_email_outbox");
    assert_eq!(count().await?, 0);

    let (status, _) = release_all(&app, &manager, "emails").await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(count().await?, 2);
    assert_eq!(
        scalar(
            &app,
            "SELECT count(*) AS value FROM decision_email_outbox
            WHERE subject = 'Welcome to Fixture' AND application_path = 'hackathons/emails/apply/'
              AND confirmation_deadline_label = to_char(
                  confirmation_deadline AT TIME ZONE 'America/New_York', 'FMMonth FMDD, YYYY'
              )
              AND recipient IN ('first-applicant@example.com', 'second-applicant@example.com')"
        )
        .await?,
        2,
    );
    let (status, _) = release_all(&app, &manager, "emails").await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(count().await?, 2);
    app.close().await
}

async fn funding_requests(app: &TestApp, id: Uuid) -> anyhow::Result<()> {
    fixture(
        app,
        Scope::HackathonExclusive(id),
        format!(
            r#"
        UPDATE hackathon SET reimbursement_categories =
            '{{"travel":{{}},"hotel":{{}},"meals":{{}},"bus":{{}}}}' WHERE id='{id}';
        INSERT INTO reimbursement_application
            (id, application_id, hackathon_id, data, category_key, status, partial_message,
             decision_reason, approved_amount, currency)
        SELECT gen_random_uuid(), a.id, a.hackathon_id, '{{}}', r.category,
               r.status::reimbursement_status, r.message, 'Private note',
               CASE WHEN r.status='approved' THEN 100 END,
               CASE WHEN r.status='approved' THEN 'USD' END
        FROM application a JOIN "user" u ON u.id=a.user_id
        JOIN (VALUES
            ('both', 'travel', 'partial', 'Half your train fare.'),
            ('both', 'hotel', 'partial', 'One hotel night.'),
            ('travel', 'travel', 'partial', 'Up to $40 for travel.'),
            ('other', 'travel', 'approved', NULL),
            ('other', 'hotel', 'denied', NULL),
            ('other', 'meals', 'pending', NULL),
            ('other', 'bus', 'withdrawn', NULL),
            ('waiting', 'travel', 'partial', 'Waitlisted offer.'),
            ('rejected', 'travel', 'partial', 'Rejected offer.')
        ) r(name, category, status, message) ON u.email=r.name || '@example.com'
        WHERE a.hackathon_id='{id}'"#
        ),
    )
    .await
}

#[tokio::test]
async fn partial_funding_respects_disabled_decision_emails() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let applicant = app.login("travel").await?;
    let id = hackathon(&app, "funding", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    let version = submitted(&app, &applicant, "funding").await?;
    funding_requests(&app, id).await?;
    assert_eq!(
        scalar(
            &app,
            "SELECT count(*) AS value FROM reimbursement_application WHERE status='partial'"
        )
        .await?,
        1
    );
    let (status, _) = decide(
        &app,
        &manager,
        "funding",
        applicant.user_id,
        json!({"status": "accepted", "version": version}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        release_all(&app, &manager, "funding").await?.0,
        StatusCode::OK
    );
    assert_eq!(
        scalar(&app, "SELECT count(*) AS value FROM decision_email_outbox").await?,
        0
    );
    app.close().await
}

#[tokio::test]
async fn partial_funding_snapshots_are_scoped_to_each_acceptance() -> anyhow::Result<()> {
    use sea_orm::EntityTrait;
    use terrier_server::entities::decision_email_outbox;

    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let id = hackathon(&app, "funding", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    let path = "/api/hackathons/funding/decision-email";
    let (status, mut config) = get(&app, Some(&manager), path).await?;
    assert_eq!(status, StatusCode::OK);
    config["settings"]["enabled"] = json!(true);
    config["settings"]["accepted"]["message"] = json!("Welcome to {hackathon}!");
    config["settings"]["waitlisted"]["message"] = json!("Waitlisted");
    config["settings"]["rejected"]["message"] = json!("Rejected");
    assert_eq!(put(&app, &manager, path, config).await?.0, StatusCode::OK);

    for (name, decision) in [
        ("both", "accepted"),
        ("travel", "accepted"),
        ("other", "accepted"),
        ("none", "accepted"),
        ("waiting", "waitlisted"),
        ("rejected", "rejected"),
    ] {
        let applicant = app.login(name).await?;
        let version = submitted(&app, &applicant, "funding").await?;
        let (status, _) = decide(
            &app,
            &manager,
            "funding",
            applicant.user_id,
            json!({"status": decision, "version": version}),
        )
        .await?;
        assert_eq!(status, StatusCode::OK);
    }
    funding_requests(&app, id).await?;
    assert_eq!(
        scalar(
            &app,
            "SELECT count(*) AS value FROM reimbursement_application"
        )
        .await?,
        9
    );
    assert_eq!(
        scalar(&app, "SELECT count(*) AS value FROM decision_email_outbox").await?,
        0
    );
    assert_eq!(
        release_all(&app, &manager, "funding").await?.0,
        StatusCode::OK
    );

    fixture(
        &app,
        Scope::HackathonExclusive(id),
        format!(
            "UPDATE reimbursement_application SET status='denied', partial_message=NULL
         WHERE hackathon_id='{id}' AND status='partial'"
        ),
    )
    .await?;
    let jobs = decision_email_outbox::Entity::find().all(&app.db).await?;
    assert_eq!(jobs.len(), 6);
    let messages = jobs
        .into_iter()
        .map(|job| (job.recipient, job.message))
        .collect::<std::collections::BTreeMap<_, _>>();
    for (name, expected) in [
        (
            "both",
            "Welcome to Fixture!\n\nOne hotel night.\n\nHalf your train fare.",
        ),
        ("travel", "Welcome to Fixture!\n\nUp to $40 for travel."),
        ("other", "Welcome to Fixture!"),
        ("none", "Welcome to Fixture!"),
        ("waiting", "Waitlisted"),
        ("rejected", "Rejected"),
    ] {
        assert_eq!(
            messages
                .get(&format!("{name}@example.com"))
                .map(String::as_str),
            Some(expected),
            "{name}"
        );
    }
    app.close().await
}

#[tokio::test]
async fn managers_record_travel_offers_from_submitted_applications() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let admin = app.login("admin").await?;
    let applicant = app.login("traveler").await?;
    let id = hackathon(&app, "offers", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    organizer(&app, id, admin.user_id, "'hackathon_admin'").await?;
    let version = submitted(&app, &applicant, "offers").await?;
    let event = "/api/hackathons/offers";
    let application = format!("{event}/applications/{}", applicant.user_id);
    let path = format!("{application}/travel-reimbursement");
    let offer = json!({
        "application_version": version, "requested": true,
        "status": "partial", "partial_message": "  Half your train fare.  "
    });
    assert_eq!(
        get(&app, Some(&manager), &path).await?,
        (StatusCode::OK, Value::Null)
    );
    assert_eq!(
        put(&app, &manager, &path, offer.clone()).await?.0,
        StatusCode::CONFLICT
    );
    let (_, mut settings) = get(&app, None, event).await?;
    assert_eq!(settings["settings"]["allow_travel_requests"], false);
    settings["settings"]["allow_travel_requests"] = json!(true);
    let update = json!({"version": settings["version"], "settings": settings["settings"]});
    for (actor, expected) in [(&manager, StatusCode::FORBIDDEN), (&admin, StatusCode::OK)] {
        let (status, body) = send(
            &app,
            Some(actor),
            Method::PATCH,
            event,
            Some(update.clone()),
        )
        .await?;
        assert_eq!(status, expected, "{body}");
    }

    for (field, value) in [
        ("requested", json!(false)),
        ("partial_message", Value::Null),
        ("partial_message", json!("")),
        ("partial_message", json!(" \t\n ")),
        ("status", json!("paid")),
        ("approved_amount", json!("10")),
    ] {
        let mut invalid = offer.clone();
        invalid[field] = value;
        let (status, error) = put(&app, &manager, &path, invalid).await?;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(error["fields"][field].is_string(), "{error}");
    }
    let mut stale = offer.clone();
    stale["application_version"] = json!(0);
    assert_eq!(
        put(&app, &manager, &path, stale).await?.1["code"],
        "stale_revision"
    );

    let (status, saved) = put(&app, &manager, &path, offer.clone()).await?;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved,
        json!({"status":"partial", "version":1, "partial_message":"Half your train fare.",
        "approved_amount":null, "currency":null})
    );
    assert_eq!(get(&app, Some(&admin), &path).await?.1, saved);
    assert_eq!(
        put(&app, &manager, &path, offer.clone()).await?.1["code"],
        "stale_revision"
    );
    let (_, unchanged) = get(&app, Some(&applicant), &application).await?;
    assert_eq!(unchanged["version"], version);
    assert_eq!(unchanged["status"], "pending");
    assert_eq!(unchanged["attendance_status"], Value::Null);
    assert_eq!(
        scalar(&app, "SELECT count(*) AS value FROM decision_email_outbox").await?,
        0
    );
    let audit = format!(
        "SELECT count(*) AS value FROM audit_event WHERE resource_type='reimbursement_application'
         AND actor_user_id='{0}' AND hackathon_id='{id}' AND version=1
         AND after_data->>'decided_by'='{0}' AND after_data->>'decided_at' IS NOT NULL",
        manager.user_id
    );
    assert_eq!(scalar(&app, &audit).await?, 1);

    let approved = json!({"application_version": version, "version":1,
        "status":"approved", "approved_amount":"125.50", "currency":"USD"});
    for (field, value) in [
        ("approved_amount", json!("-1")),
        ("approved_amount", Value::Null),
        ("currency", json!("usd")),
        ("partial_message", json!("Stale offer")),
    ] {
        let mut invalid = approved.clone();
        invalid[field] = value;
        assert_eq!(
            put(&app, &admin, &path, invalid).await?.0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    let (status, full) = put(&app, &admin, &path, approved.clone()).await?;
    assert_eq!(status, StatusCode::OK, "{full}");
    assert_eq!(full["partial_message"], Value::Null);
    assert_eq!(full["currency"], "USD");
    assert_eq!(full["approved_amount"], "125.50");
    assert_eq!(
        put(&app, &manager, &path, approved).await?.1["code"],
        "stale_revision"
    );
    let mut revised = offer;
    revised["version"] = full["version"].clone();
    let (status, partial) = put(&app, &manager, &path, revised).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(partial["approved_amount"], Value::Null);
    assert_eq!(partial["currency"], Value::Null);
    let denied =
        json!({"application_version":version, "version":partial["version"], "status":"denied"});
    let (status, result) = put(&app, &manager, &path, denied).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(result["partial_message"], Value::Null);
    assert_eq!(result["version"], 4);
    let closed = json!({"application_version":version, "version":4, "status":"partial",
        "partial_message":"A new offer."});
    assert_eq!(
        put(&app, &manager, &path, closed).await?.0,
        StatusCode::CONFLICT
    );
    app.close().await
}

#[tokio::test]
async fn travel_decisions_require_scoped_manager_access() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let staff = app.login("staff").await?;
    let applicant = app.login("applicant").await?;
    let id = hackathon(&app, "travel", "1 day").await?;
    let other = hackathon(&app, "other", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    organizer(&app, id, staff.user_id, "").await?;
    organizer(&app, other, staff.user_id, "'hackathon_admin'").await?;
    let application = format!("/api/hackathons/travel/applications/{}", applicant.user_id);
    assert_eq!(
        put(&app, &applicant, &application, json!({"data":{}}))
            .await?
            .0,
        StatusCode::OK
    );
    let path = format!("{application}/travel-reimbursement");
    let self_path = format!(
        "/api/hackathons/travel/applications/{}/travel-reimbursement",
        manager.user_id
    );
    let other_path = path.replace("/travel/", "/other/");
    for (actor, target, expected) in [
        (&staff, &path, StatusCode::FORBIDDEN),
        (&manager, &self_path, StatusCode::FORBIDDEN),
        (&manager, &path, StatusCode::NOT_FOUND),
        (&manager, &other_path, StatusCode::FORBIDDEN),
        (&staff, &other_path, StatusCode::NOT_FOUND),
    ] {
        assert_eq!(get(&app, Some(actor), target).await?.0, expected);
        let body = json!({"status":"denied", "application_version":1, "requested":true});
        assert_eq!(put(&app, actor, target, body).await?.0, expected);
    }
    app.close().await
}

#[tokio::test]
async fn travel_offer_reaches_only_the_released_acceptance() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let applicant = app.login("traveler").await?;
    let id = hackathon(&app, "trip", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    let version = submitted(&app, &applicant, "trip").await?;
    fixture(&app, Scope::HackathonExclusive(id), format!(r#"
        UPDATE hackathon SET reimbursement_categories='{{"travel":{{"enabled":false}},"hotel":{{}}}}'
        WHERE id='{id}';
        INSERT INTO reimbursement_application(id, application_id, hackathon_id, category_key, status, data, evidence)
        SELECT gen_random_uuid(), id, hackathon_id, category, 'pending', '{{}}', '{{"receipt":"private"}}'
        FROM application CROSS JOIN (VALUES ('travel'), ('hotel')) AS categories(category)
        WHERE hackathon_id='{id}'"#)).await?;

    let (status, forms) = save_forms(
        &app,
        &manager,
        "trip",
        &[city_form("travel", "decision", &["applicants"])],
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{forms}");
    let application = format!("/api/hackathons/trip/applications/{}", applicant.user_id);
    let (status, response) = put(
        &app,
        &applicant,
        &format!("{application}?form=travel"),
        json!({"data": {"city": "Pittsburgh"}, "submit": true}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{response}");

    let settings = "/api/hackathons/trip/decision-email";
    let (_, mut config) = get(&app, Some(&manager), settings).await?;
    config["settings"]["enabled"] = json!(true);
    config["settings"]["accepted"]["message"] = json!("Welcome!");
    assert_eq!(
        put(&app, &manager, settings, config).await?.0,
        StatusCode::OK
    );
    let (status, decision) = decide(
        &app,
        &manager,
        "trip",
        applicant.user_id,
        json!({"status":"accepted", "version":version}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let path = format!(
        "/api/hackathons/trip/applications/{}/travel-reimbursement",
        applicant.user_id
    );
    let (_, pending) = get(&app, Some(&manager), &path).await?;
    assert_eq!(pending["status"], "pending");
    assert!(pending.get("evidence").is_none());
    let offer = json!({"application_version":decision["version"], "version":pending["version"],
        "status":"partial", "partial_message":"We can cover half your fare."});
    let (status, saved) = put(&app, &manager, &path, offer).await?;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        scalar(
            &app,
            "SELECT count(*) AS value FROM reimbursement_application
        WHERE category_key='hotel' AND status='pending' AND version=1"
        )
        .await?,
        1
    );
    let (status, decided_response) = send(
        &app,
        Some(&manager),
        Method::PATCH,
        &format!("{application}/status?form=travel"),
        Some(json!({"status": "accepted", "version": response["version"]})),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{decided_response}");
    let (status, released_response) = send(
        &app,
        Some(&manager),
        Method::POST,
        "/api/hackathons/trip/applications/release?form=travel",
        Some(json!({"applications": [
            {"user_id": applicant.user_id, "version": decided_response["version"]}
        ]})),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{released_response}");
    assert_eq!(
        scalar(&app, "SELECT count(*) AS value FROM decision_email_outbox").await?,
        0
    );
    assert_eq!(release_all(&app, &manager, "trip").await?.0, StatusCode::OK);
    assert_eq!(scalar(&app, "SELECT count(*) AS value FROM decision_email_outbox
        WHERE recipient='traveler@example.com' AND message=E'Welcome!\\n\\nWe can cover half your fare.'").await?, 1);
    app.close().await
}

/// Saves `forms` as the hackathon's other forms, based on its latest version.
async fn save_forms(
    app: &TestApp,
    manager: &TestSession,
    slug: &str,
    forms: &[Value],
) -> anyhow::Result<(StatusCode, Value)> {
    let path = format!("/api/hackathons/{slug}");
    let (_, current) = get(app, Some(manager), &format!("{path}/forms")).await?;
    send(
        app,
        Some(manager),
        Method::PATCH,
        &path,
        Some(json!({"version": current["version"], "forms": forms})),
    )
    .await
}

/// A form with one required question, `city`.
fn city_form(slug: &str, kind: &str, audience: &[&str]) -> Value {
    json!({
        "slug": slug,
        "title": slug,
        "kind": kind,
        "audience": audience,
        "form_schema": {"sections": [{"title": "Trip", "rows": [
            [{"id": "city", "label": "City", "type": "text", "required": true}]
        ]}]},
    })
}

fn form_slugs(body: &Value) -> Vec<&str> {
    body["forms"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|form| form["slug"].as_str())
        .collect()
}

#[tokio::test]
async fn forms_are_open_only_to_their_audience() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let hacker = app.login("hacker").await?;
    let judge = app.login("judge").await?;
    let visitor = app.login("visitor").await?;
    let id = hackathon(&app, "forms", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    fixture(&app, Scope::HackathonExclusive(id), format!(
        "INSERT INTO user_hackathon_role(user_id,hackathon_id,role) VALUES('{}','{id}','judge')",
        judge.user_id
    )).await?;
    let (status, saved) = save_forms(
        &app,
        &manager,
        "forms",
        &[
            city_form("travel", "information", &["accepted"]),
            city_form("judging", "information", &["judges", "sponsors"]),
            city_form("diet", "information", &["applicants"]),
        ],
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{saved}");

    let list = "/api/hackathons/forms/forms";
    let (status, _) = get(&app, None, list).await?;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (_, managed) = get(&app, Some(&manager), list).await?;
    assert_eq!(form_slugs(&managed), ["travel", "judging", "diet"]);
    assert_eq!(managed["can_edit"], true);
    assert_eq!(managed["forms"][0]["invited"], false);
    let (_, judging) = get(&app, Some(&judge), list).await?;
    assert_eq!(form_slugs(&judging), ["judging"]);
    assert_eq!(judging["can_edit"], false);
    assert_eq!(judging["can_apply"], false);

    // Someone outside the hackathon can't join it through a form.
    let (_, visible) = get(&app, Some(&visitor), list).await?;
    assert!(form_slugs(&visible).is_empty());
    assert_eq!(visible["can_apply"], true);
    let answer = json!({"data": {"city": "Pittsburgh"}, "submit": true});
    let own = |session: &TestSession, form: &str| {
        format!(
            "/api/hackathons/forms/applications/{}{form}",
            session.user_id
        )
    };
    let (status, _) = put(&app, &visitor, &own(&visitor, "?form=diet"), answer.clone()).await?;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        scalar(
            &app,
            &format!(
                "SELECT count(*) AS value FROM user_hackathon_role WHERE user_id='{}'",
                visitor.user_id
            )
        )
        .await?,
        0
    );

    put(&app, &hacker, &own(&hacker, ""), json!({"data": {}})).await?;
    let (_, drafting) = get(&app, Some(&hacker), list).await?;
    assert!(
        form_slugs(&drafting).is_empty(),
        "a draft isn't an application yet"
    );
    let (_, draft) = get(&app, Some(&hacker), &own(&hacker, "")).await?;
    let (_, applied) = put(
        &app,
        &hacker,
        &own(&hacker, ""),
        json!({"data": {}, "submit": true, "version": draft["version"]}),
    )
    .await?;
    let (_, pending) = get(&app, Some(&hacker), list).await?;
    assert_eq!(form_slugs(&pending), ["diet"]);

    let (status, decided) = send(
        &app,
        Some(&manager),
        Method::PATCH,
        &format!(
            "/api/hackathons/forms/applications/{}/status",
            hacker.user_id
        ),
        Some(json!({"status": "accepted", "version": applied["version"]})),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let (_, preliminary) = get(&app, Some(&hacker), list).await?;
    assert_eq!(
        form_slugs(&preliminary),
        ["diet"],
        "a preliminary acceptance stays hidden"
    );
    let (status, _) = put(&app, &hacker, &own(&hacker, "?form=travel"), answer.clone()).await?;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = send(
        &app,
        Some(&manager),
        Method::POST,
        "/api/hackathons/forms/applications/release",
        Some(json!({"applications": [{"user_id": hacker.user_id, "version": decided["version"]}]})),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let (_, released) = get(&app, Some(&hacker), list).await?;
    assert_eq!(form_slugs(&released), ["travel", "diet"]);
    let (status, response) =
        put(&app, &hacker, &own(&hacker, "?form=travel"), answer.clone()).await?;
    assert_eq!(status, StatusCode::OK, "{response}");
    let (_, responded) = get(&app, Some(&hacker), list).await?;
    assert_eq!(responded["forms"][0]["response"]["status"], "pending");
    assert_eq!(responded["forms"][1].get("response"), None);

    let (status, _) = put(&app, &hacker, &own(&hacker, "?form=missing"), answer).await?;
    assert_eq!(status, StatusCode::NOT_FOUND);
    app.close().await
}

#[tokio::test]
async fn form_responses_stay_separate_from_applications() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let guest = app.login("guest").await?;
    let id = hackathon(&app, "separate", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    attendee(&app, id, guest.user_id, false, json!({})).await?;
    let travel = city_form("travel", "information", &["attendees"]);
    save_forms(&app, &manager, "separate", std::slice::from_ref(&travel)).await?;
    let application = format!("/api/hackathons/separate/applications/{}", guest.user_id);
    let response = format!("{application}?form=travel");
    let (_, before) = get(&app, Some(&guest), &application).await?;

    let (status, incomplete) =
        put(&app, &guest, &response, json!({"data": {}, "submit": true})).await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(incomplete["fields"]["data.city"].is_string());
    let (_, draft) = put(&app, &guest, &response, json!({"data": {"city": "P"}})).await?;
    assert_eq!(draft["status"], Value::Null);
    let (_, submitted) = put(
        &app,
        &guest,
        &response,
        json!({"data": {"city": "Pittsburgh"}, "submit": true, "version": draft["version"]}),
    )
    .await?;
    assert_eq!(submitted["status"], "pending");
    let (status, edited) = put(
        &app,
        &guest,
        &response,
        json!({"data": {"city": "=Boston"}, "submit": true, "version": submitted["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = put(
        &app,
        &guest,
        &response,
        json!({"data": {"city": "Chicago"}, "submit": true, "version": submitted["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::CONFLICT, "an outdated save is rejected");

    let (_, after) = get(&app, Some(&guest), &application).await?;
    assert_eq!(after, before, "the application is unchanged");
    let (_, applications) = get(
        &app,
        Some(&manager),
        "/api/hackathons/separate/applications",
    )
    .await?;
    assert_eq!(
        applications["applications"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(applications["applications"][0]["id"], before["id"]);
    let (_, responses) = get(
        &app,
        Some(&manager),
        "/api/hackathons/separate/applications?form=travel",
    )
    .await?;
    assert_eq!(responses["applications"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        responses["applications"][0]["data"],
        json!({"city": "=Boston"})
    );
    let (status, _) = get(
        &app,
        Some(&manager),
        "/api/hackathons/separate/applications?form=missing",
    )
    .await?;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Information forms take no decisions and can't be withdrawn.
    let target = json!([{"user_id": guest.user_id, "version": edited["version"]}]);
    for (method, path, body) in [
        (
            Method::PATCH,
            format!("{application}/status?form=travel"),
            json!({"status": "accepted", "version": edited["version"]}),
        ),
        (
            Method::POST,
            "/api/hackathons/separate/applications/decisions?form=travel".into(),
            json!({"status": "accepted", "applications": target}),
        ),
        (
            Method::POST,
            "/api/hackathons/separate/applications/release?form=travel".into(),
            json!({"applications": target}),
        ),
    ] {
        let (status, error) = send(&app, Some(&manager), method, &path, Some(body)).await?;
        assert_eq!(status, StatusCode::CONFLICT, "{path} {error}");
    }
    let (status, _) = send(
        &app,
        Some(&guest),
        Method::POST,
        &format!("{application}/withdraw?form=travel"),
        Some(json!({"version": edited["version"]})),
    )
    .await?;
    assert_eq!(status, StatusCode::CONFLICT);

    let export = manager
        .authorize(
            Request::post("/api/hackathons/separate/applications/export?form=travel")
                .header("content-type", "application/json"),
        )
        .body(Body::from(json!({"fields": ["city"]}).to_string()))?;
    let exported = app.send(export).await?;
    assert_eq!(exported.status(), StatusCode::OK);
    assert_eq!(
        exported.headers()["content-disposition"],
        "attachment; filename=\"separate-travel-responses.csv\""
    );
    let csv = String::from_utf8(to_bytes(exported.into_body(), 1 << 20).await?.to_vec())?;
    assert_eq!(csv.lines().count(), 2, "{csv}");
    assert!(csv.contains("\"'=Boston\""), "{csv}");
    app.close().await
}

#[tokio::test]
async fn decision_forms_are_decided_without_changing_attendance() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let staff = app.login("staff").await?;
    let guest = app.login("guest").await?;
    let id = hackathon(&app, "decisions", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    organizer(&app, id, staff.user_id, "").await?;
    attendee(&app, id, guest.user_id, false, json!({})).await?;
    save_forms(
        &app,
        &manager,
        "decisions",
        &[city_form("volunteer", "decision", &["attendees"])],
    )
    .await?;
    let application = format!("/api/hackathons/decisions/applications/{}", guest.user_id);
    let response = format!("{application}?form=volunteer");
    let (_, before) = get(&app, Some(&guest), &application).await?;
    let (_, submitted) = put(
        &app,
        &guest,
        &response,
        json!({"data": {"city": "Pittsburgh"}, "submit": true}),
    )
    .await?;
    let decide = format!("{application}/status?form=volunteer");
    let decision = json!({"status": "accepted", "version": submitted["version"]});
    let (status, _) = send(
        &app,
        Some(&staff),
        Method::PATCH,
        &decide,
        Some(decision.clone()),
    )
    .await?;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, decided) =
        send(&app, Some(&manager), Method::PATCH, &decide, Some(decision)).await?;
    assert_eq!(status, StatusCode::OK, "{decided}");
    let (_, hidden) = get(&app, Some(&guest), &response).await?;
    assert_eq!(hidden["status"], "pending");

    // Releasing applications leaves the form's decisions alone.
    let (status, none) = send(
        &app,
        Some(&manager),
        Method::POST,
        "/api/hackathons/decisions/applications/release-all",
        Some(json!({"applications": []})),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(none["applications"], json!([]));
    let (status, _) = send(
        &app,
        Some(&manager),
        Method::POST,
        "/api/hackathons/decisions/applications/release-all?form=volunteer",
        Some(json!({"applications": [{"user_id": guest.user_id, "version": decided["version"]}]})),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let (_, released) = get(&app, Some(&guest), &response).await?;
    assert_eq!(released["status"], "accepted");
    assert_eq!(released["attendance_status"], Value::Null);
    assert_eq!(released["confirmation_deadline"], Value::Null);
    let (status, _) = put(
        &app,
        &guest,
        &response,
        json!({"data": {"city": "Boston"}, "submit": true, "version": released["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::CONFLICT, "a decided response is locked");
    let (_, after) = get(&app, Some(&guest), &application).await?;
    assert_eq!(after, before);
    app.close().await
}

#[tokio::test]
async fn organizers_edit_forms_without_losing_responses() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let manager = app.login("manager").await?;
    let staff = app.login("staff").await?;
    let guest = app.login("guest").await?;
    let id = hackathon(&app, "editing", "1 day").await?;
    organizer(&app, id, manager.user_id, "'application_management'").await?;
    organizer(&app, id, staff.user_id, "").await?;
    attendee(&app, id, guest.user_id, false, json!({})).await?;
    let travel = city_form("travel", "information", &["attendees"]);

    let (status, _) = save_forms(&app, &staff, "editing", std::slice::from_ref(&travel)).await?;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let mut invalid = travel.clone();
    invalid["audience"] = json!([]);
    let (status, error) = save_forms(&app, &manager, "editing", &[invalid]).await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(error["fields"]["forms[0].audience"].is_string(), "{error}");
    let (status, saved) =
        save_forms(&app, &manager, "editing", std::slice::from_ref(&travel)).await?;
    assert_eq!(status, StatusCode::OK);
    let (status, error) = send(
        &app,
        Some(&manager),
        Method::PATCH,
        "/api/hackathons/editing",
        Some(json!({"version": 1, "forms": []})),
    )
    .await?;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["code"], "stale_revision");
    assert!(saved["version"].as_i64() > Some(1));

    let response = format!(
        "/api/hackathons/editing/applications/{}?form=travel",
        guest.user_id
    );
    let (_, submitted) = put(
        &app,
        &guest,
        &response,
        json!({"data": {"city": "Pittsburgh"}, "submit": true}),
    )
    .await?;

    let (status, error) = save_forms(&app, &manager, "editing", &[]).await?;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    let mut decision = travel.clone();
    decision["kind"] = json!("decision");
    let (status, _) = save_forms(&app, &manager, "editing", &[decision]).await?;
    assert_eq!(status, StatusCode::CONFLICT);

    // Reviewers keep seeing the questions that were answered.
    let mut renamed = travel.clone();
    renamed["form_schema"]["sections"][0]["rows"][0][0]["label"] = json!("Departure city");
    renamed["allow_edits"] = json!(false);
    let (status, _) = save_forms(&app, &manager, "editing", std::slice::from_ref(&renamed)).await?;
    assert_eq!(status, StatusCode::OK);
    let (_, detail) = get(&app, Some(&manager), &response).await?;
    assert_eq!(detail["submitted_form_schema"], travel["form_schema"]);
    let (status, error) = put(
        &app,
        &guest,
        &response,
        json!({"data": {"city": "Boston"}, "submit": true, "version": submitted["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        error["message"],
        "This form does not allow edits after submission."
    );

    // A closed form stays readable to people who answered it.
    renamed["allow_edits"] = json!(true);
    renamed["closes_at"] = json!("2026-01-01T00:00:00Z");
    save_forms(&app, &manager, "editing", std::slice::from_ref(&renamed)).await?;
    let (status, error) = put(
        &app,
        &guest,
        &response,
        json!({"data": {"city": "Boston"}, "version": submitted["version"]}),
    )
    .await?;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["message"], "This form is closed.");
    let (status, _) = get(&app, Some(&guest), &response).await?;
    assert_eq!(status, StatusCode::OK);
    app.close().await
}

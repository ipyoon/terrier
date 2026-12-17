#![expect(
    clippy::tests_outside_test_module,
    reason = "Cargo compiles this integration test target only as a test"
)]

#[cfg(test)]
mod common;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header::CONTENT_TYPE},
};
use common::TestApp;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde_json::{Value, json};
use terrier_server::entities::organizer;

#[tokio::test]
async fn admin_can_create_configure_and_deactivate_a_hackathon() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let admin = app.login("instance-admin").await?;
    let member = app.login("ordinary-member").await?;
    let collection = "/api/hackathons";
    let resource = "/api/hackathons/test-hackathon";
    let mut settings = json!({
        "name": "Test Hackathon",
        "description": "A test event",
        "location": "Campus",
        "contact_email": "events@example.com",
        "max_team_size": 4,
        "max_participants": 120,
        "application_deadline": "2027-01-01T00:00:00Z",
        "team_formation_deadline": "2027-01-02T00:00:00Z",
        "submission_deadline": "2027-01-03T00:00:00Z",
        "application_schema": {"sections": []}
    });
    let input = json!({"slug": "test-hackathon", "settings": settings});
    let forbidden = app
        .send(
            member
                .authorize(Request::post(collection))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(input.to_string()))?,
        )
        .await?;
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);

    for expected in [StatusCode::CREATED, StatusCode::CONFLICT] {
        let response = app
            .send(
                admin
                    .authorize(Request::post(collection))
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(input.to_string()))?,
            )
            .await?;
        assert_eq!(response.status(), expected);
    }

    assert!(
        organizer::Entity::find()
            .filter(organizer::Column::UserId.eq(admin.user_id))
            .one(&app.db)
            .await?
            .is_some()
    );

    let organizer_access = format!("{resource}/organizer-access");
    for (path, session, expected) in [
        ("/api/organizer-access", None, StatusCode::UNAUTHORIZED),
        (
            "/api/organizer-access",
            Some(&member),
            StatusCode::FORBIDDEN,
        ),
        (
            "/api/organizer-access",
            Some(&admin),
            StatusCode::NO_CONTENT,
        ),
        (organizer_access.as_str(), None, StatusCode::UNAUTHORIZED),
        (
            organizer_access.as_str(),
            Some(&member),
            StatusCode::FORBIDDEN,
        ),
        (
            organizer_access.as_str(),
            Some(&admin),
            StatusCode::NO_CONTENT,
        ),
        (
            "/api/hackathons/missing/organizer-access",
            Some(&admin),
            StatusCode::NOT_FOUND,
        ),
    ] {
        let request = Request::get(path);
        let request = match session {
            Some(session) => session.authorize(request),
            None => request,
        };
        let response = app.send(request.body(Body::empty())?).await?;
        assert_eq!(response.status(), expected, "{path}");
    }

    let response = app
        .send(Request::get(resource).body(Body::empty())?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let public: Value = serde_json::from_slice(&to_bytes(response.into_body(), 4096).await?)?;
    assert_eq!(public["settings"]["name"], "Test Hackathon");
    assert_eq!(
        public["settings"]["lock_application_edits_on_decision"],
        false
    );
    assert_eq!(public["settings"]["bug_report_url"], Value::Null);
    assert_eq!(
        public["settings"]["file_fields"],
        json!({"resume": {"types": ["application/pdf"], "max_bytes": 5242880}})
    );
    let version = &public["version"];
    settings["name"] = json!("Updated Hackathon");
    settings["lock_application_edits_on_decision"] = json!(true);
    settings["file_fields"] = json!({"resume": {"types": ["text/plain"]}});
    let invalid = json!({"version": version, "settings": settings});
    let response = app
        .send(
            admin
                .authorize(Request::patch(resource))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(invalid.to_string()))?,
        )
        .await?;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    settings["file_fields"] = json!({"portfolio": {"types": ["*/*"]}});
    settings["bug_report_url"] = json!("https://forms.example.com/feedback");
    let update = json!({"version": version, "settings": settings});

    for (actor, expected) in [
        (&member, StatusCode::FORBIDDEN),
        (&admin, StatusCode::OK),
        (&admin, StatusCode::CONFLICT),
    ] {
        let response = app
            .send(
                actor
                    .authorize(Request::patch(resource))
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(update.to_string()))?,
            )
            .await?;
        assert_eq!(response.status(), expected);
        if expected == StatusCode::CONFLICT {
            let error: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 4096).await?)?;
            assert_eq!(error["code"], "stale_revision");
            continue;
        }
        if expected == StatusCode::OK {
            let saved: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 4096).await?)?;
            assert_eq!(saved["settings"]["name"], "Updated Hackathon");
            assert_eq!(
                saved["settings"]["lock_application_edits_on_decision"],
                true
            );
            assert_eq!(
                saved["settings"]["file_fields"],
                json!({"portfolio": {"types": ["*/*"], "max_bytes": 5242880}})
            );
            assert_ne!(saved["version"], *version);
        }
    }
    let response = app
        .send(Request::get(resource).body(Body::empty())?)
        .await?;
    let current: Value = serde_json::from_slice(&to_bytes(response.into_body(), 4096).await?)?;
    assert_eq!(
        current["settings"]["bug_report_url"],
        settings["bug_report_url"]
    );
    settings["bug_report_url"] = json!("http://forms.example.com/feedback");
    let response = app
        .send(
            admin
                .authorize(Request::patch(resource))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"version": current["version"], "settings": settings}).to_string(),
                ))?,
        )
        .await?;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let error: Value = serde_json::from_slice(&to_bytes(response.into_body(), 4096).await?)?;
    assert!(error["fields"]["settings.bug_report_url"].is_string());

    settings["bug_report_url"] = Value::Null;
    let response = app
        .send(
            admin
                .authorize(Request::patch(resource))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"version": current["version"], "settings": settings}).to_string(),
                ))?,
        )
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let current: Value = serde_json::from_slice(&to_bytes(response.into_body(), 4096).await?)?;
    assert_eq!(current["settings"]["bug_report_url"], Value::Null);

    let response = app
        .send(
            admin
                .authorize(Request::patch(resource))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"version": current["version"], "is_active": false}).to_string(),
                ))?,
        )
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let response = app
        .send(Request::get(resource).body(Body::empty())?)
        .await?;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    app.close().await
}

#[tokio::test]
async fn setup_rejects_malformed_application_forms() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let admin = app.login("instance-admin").await?;
    let settings = |form: Value| {
        json!({
            "name": "Test Hackathon",
            "description": "A test event",
            "location": "Campus",
            "contact_email": "events@example.com",
            "max_team_size": 4,
            "max_participants": 120,
            "application_deadline": "2027-01-01T00:00:00Z",
            "team_formation_deadline": "2027-01-02T00:00:00Z",
            "submission_deadline": "2027-01-03T00:00:00Z",
            "application_schema": form
        })
    };
    let create = |slug: &str, form: Value| {
        admin
            .authorize(Request::post("/api/hackathons"))
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({"slug": slug, "settings": settings(form)}).to_string(),
            ))
    };

    for (form, field) in [
        (json!([]), "settings.application_schema"),
        (json!({"fields": []}), "settings.application_schema"),
        (
            json!({"sections": [{"title": "", "rows": [[]]}]}),
            "settings.application_schema.sections[0].title",
        ),
        (
            json!({"sections": [{"title": "Application", "rows": [[]]}]}),
            "settings.application_schema.sections[0].rows[0]",
        ),
        (
            json!({"sections": [{"title": "Application", "rows": [[{"id": "school", "label": "School", "type": "essay", "required": true}]]}]}),
            "settings.application_schema",
        ),
        (
            json!({"sections": [{"title": "Application", "rows": [[
                {"id": "school", "label": "School", "type": "text", "required": true},
                {"id": "school", "label": "College", "type": "text", "required": false}
            ]]}]}),
            "settings.application_schema.sections[0].rows[0][1].id",
        ),
        (
            json!({"sections": [{"title": "Application", "rows": [[{"id": "shirt", "label": "Shirt", "type": "single_choice", "required": true}]]}]}),
            "settings.application_schema.sections[0].rows[0][0].options",
        ),
        (
            json!({"sections": [{"title": "Application", "rows": [[{"id": "portfolio", "label": "Portfolio", "type": "file", "required": false}]]}]}),
            "settings.application_schema.sections[0].rows[0][0].type",
        ),
        (
            json!({"sections": [{"title": "Application", "rows": [[{"id": "resume", "label": "Resume link", "type": "url", "required": false}]]}]}),
            "settings.application_schema.sections[0].rows[0][0].type",
        ),
    ] {
        let response = app.send(create("malformed", form.clone())?).await?;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{form}"
        );
        let error: Value = serde_json::from_slice(&to_bytes(response.into_body(), 4096).await?)?;
        assert!(error["fields"].get(field).is_some(), "{form}: {error}");
    }

    let form = json!({"sections": [
        {"title": "About you", "description": "Tell us a little about yourself", "rows": [
            [{"id": "school", "label": "School", "type": "text", "required": true},
             {"id": "shirt", "label": "Shirt size", "type": "single_choice", "required": false,
              "options": [{"id": "s", "label": "Small"}]}],
            [{"id": "resume", "label": "Resume", "type": "file", "required": false}]
        ]},
        {"title": "Later", "rows": []}
    ]});
    let response = app.send(create("valid-form", form.clone())?).await?;
    assert_eq!(response.status(), StatusCode::CREATED);
    let response = app
        .send(Request::get("/api/hackathons/valid-form").body(Body::empty())?)
        .await?;
    let public: Value = serde_json::from_slice(&to_bytes(response.into_body(), 4096).await?)?;
    assert_eq!(public["settings"]["application_schema"], form);

    app.close().await
}

#[tokio::test]
async fn application_managers_can_edit_only_the_form() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let admin = app.login("instance-admin").await?;
    let manager = app.login("application-manager").await?;
    let judge = app.login("judging-manager").await?;
    let resource = "/api/hackathons/test-hackathon";
    let settings = json!({
        "name": "Test Hackathon",
        "description": "A test event",
        "location": "Campus",
        "contact_email": "events@example.com",
        "max_team_size": 4,
        "max_participants": 120,
        "application_deadline": "2027-01-01T00:00:00Z",
        "team_formation_deadline": "2027-01-02T00:00:00Z",
        "submission_deadline": "2027-01-03T00:00:00Z",
        "application_schema": {"sections": []}
    });
    let response = app
        .send(
            admin
                .authorize(Request::post("/api/hackathons"))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"slug": "test-hackathon", "settings": settings}).to_string(),
                ))?,
        )
        .await?;
    assert_eq!(response.status(), StatusCode::CREATED);

    for (user, capability) in [
        (&manager, "application_management"),
        (&judge, "judging_management"),
    ] {
        let response = app
            .send(
                admin
                    .authorize(Request::post(format!("{resource}/organizers")))
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "user_id": user.user_id.to_string(),
                            "capabilities": [capability]
                        })
                        .to_string(),
                    ))?,
            )
            .await?;
        assert_eq!(response.status(), StatusCode::CREATED);
    }

    let read_hackathon = async || -> anyhow::Result<Value> {
        let response = app
            .send(Request::get(resource).body(Body::empty())?)
            .await?;
        let public: Value = serde_json::from_slice(&to_bytes(response.into_body(), 4096).await?)?;
        Ok(public)
    };
    let patch = async |actor: &common::TestSession, body: Value| {
        app.send(
            actor
                .authorize(Request::patch(resource))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))?,
        )
        .await
    };

    let before = read_hackathon().await?;
    let version = before["version"].clone();
    let form = json!({"sections": [{"title": "About you", "rows": []}]});

    // Changing the form alone is allowed for application managers, not for other organizers.
    let mut form_only = settings.clone();
    form_only["application_schema"] = form.clone();
    let body = json!({"version": version, "settings": form_only});
    assert_eq!(
        patch(&judge, body.clone()).await?.status(),
        StatusCode::FORBIDDEN
    );

    // Any other setting, or deactivating the hackathon, stays admin-only.
    let mut also_bug_report = form_only.clone();
    also_bug_report["bug_report_url"] = json!("https://forms.example.com/feedback");
    assert_eq!(
        patch(
            &manager,
            json!({"version": version, "settings": also_bug_report})
        )
        .await?
        .status(),
        StatusCode::FORBIDDEN
    );
    let mut also_team_size = form_only.clone();
    also_team_size["max_team_size"] = json!(5);
    assert_eq!(
        patch(
            &manager,
            json!({"version": version, "settings": also_team_size})
        )
        .await?
        .status(),
        StatusCode::FORBIDDEN
    );
    for (key, value) in [
        ("confirmation_deadline", json!("2027-01-05T00:00:00Z")),
        ("confirmation_window_days", json!(7)),
        ("time_zone", json!("America/Los_Angeles")),
        ("lock_application_edits_on_decision", json!(true)),
    ] {
        let mut also_deadline = form_only.clone();
        also_deadline[key] = value;
        assert_eq!(
            patch(
                &manager,
                json!({"version": version, "settings": also_deadline})
            )
            .await?
            .status(),
            StatusCode::FORBIDDEN,
            "{key}"
        );
    }
    assert_eq!(
        patch(&manager, json!({"version": version, "is_active": false}))
            .await?
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        patch(
            &manager,
            json!({"version": version, "settings": form_only, "is_active": false})
        )
        .await?
        .status(),
        StatusCode::FORBIDDEN
    );
    let untouched = read_hackathon().await?;
    assert_eq!(untouched["version"], version);
    assert_eq!(untouched["settings"]["max_team_size"], 4);

    let response = patch(&manager, body.clone()).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let saved: Value = serde_json::from_slice(&to_bytes(response.into_body(), 4096).await?)?;
    assert_eq!(saved["settings"]["application_schema"], form);
    assert_eq!(saved["settings"]["max_team_size"], 4);
    assert_ne!(saved["version"], version);

    // A stale copy is a conflict, not a permission error.
    assert_eq!(patch(&manager, body).await?.status(), StatusCode::CONFLICT);

    // Leaving out a deadline that is set would clear it, so that stays admin-only too.
    let mut with_window = form_only.clone();
    with_window["confirmation_window_days"] = json!(7);
    let response = patch(
        &admin,
        json!({"version": saved["version"], "settings": with_window}),
    )
    .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let version = read_hackathon().await?["version"].clone();
    assert_eq!(
        patch(&manager, json!({"version": version, "settings": form_only}))
            .await?
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        patch(
            &manager,
            json!({"version": version, "settings": with_window})
        )
        .await?
        .status(),
        StatusCode::OK
    );

    app.close().await
}

#[tokio::test]
async fn confirmation_deadline_is_a_fixed_date_or_a_window() -> anyhow::Result<()> {
    let app = TestApp::new().await?;
    let admin = app.login("instance-admin").await?;
    let settings = |extra: Value| {
        let mut settings = json!({
            "name": "Test Hackathon",
            "description": "A test event",
            "location": "Campus",
            "contact_email": "events@example.com",
            "max_team_size": 4,
            "max_participants": 120,
            "application_deadline": "2027-01-01T00:00:00Z",
            "team_formation_deadline": "2027-01-02T00:00:00Z",
            "submission_deadline": "2027-01-03T00:00:00Z",
            "application_schema": {"sections": []}
        });
        for (key, value) in extra.as_object().into_iter().flatten() {
            settings[key] = value.clone();
        }
        settings
    };
    let create = |slug: &str, extra: Value| {
        admin
            .authorize(Request::post("/api/hackathons"))
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({"slug": slug, "settings": settings(extra)}).to_string(),
            ))
    };

    for (extra, field) in [
        (
            json!({"confirmation_deadline": "2027-01-05T00:00:00Z", "confirmation_window_days": 7}),
            "settings.confirmation_deadline",
        ),
        (
            json!({"confirmation_deadline": "2026-12-31T00:00:00Z"}),
            "settings.confirmation_deadline",
        ),
        (
            json!({"confirmation_window_days": 0}),
            "settings.confirmation_window_days",
        ),
        (
            json!({"confirmation_window_days": 366}),
            "settings.confirmation_window_days",
        ),
    ] {
        let response = app.send(create("invalid", extra.clone())?).await?;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{extra}"
        );
        let error: Value = serde_json::from_slice(&to_bytes(response.into_body(), 4096).await?)?;
        assert!(error["fields"].get(field).is_some(), "{extra}: {error}");
    }

    for (slug, extra, deadline, days) in [
        ("none", json!({}), Value::Null, Value::Null),
        (
            "fixed",
            json!({"confirmation_deadline": "2027-01-05T00:00:00Z"}),
            json!("2027-01-05T00:00:00Z"),
            Value::Null,
        ),
        (
            "window",
            json!({"confirmation_window_days": 7}),
            Value::Null,
            json!(7),
        ),
    ] {
        let response = app.send(create(slug, extra)?).await?;
        assert_eq!(response.status(), StatusCode::CREATED, "{slug}");
        let response = app
            .send(Request::get(format!("/api/hackathons/{slug}")).body(Body::empty())?)
            .await?;
        let public: Value = serde_json::from_slice(&to_bytes(response.into_body(), 4096).await?)?;
        assert_eq!(
            public["settings"]["confirmation_deadline"], deadline,
            "{slug}"
        );
        assert_eq!(
            public["settings"]["confirmation_window_days"], days,
            "{slug}"
        );
    }

    app.close().await
}

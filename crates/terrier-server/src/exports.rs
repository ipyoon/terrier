use std::collections::{BTreeMap, HashMap};

use axum::{
    Json, Router,
    extract::rejection::JsonRejection,
    http::header::{CONTENT_DISPOSITION, CONTENT_TYPE},
    response::IntoResponse,
    routing::post,
};
use sea_orm::{
    ActiveEnum, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use serde::Deserialize;
use serde_json::Value;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use crate::{
    applications::{
        responses_in, reviewer_status_filter, statement, submitted_form, with_applicant,
    },
    audit::{Audit, Scope},
    auth::policy::{ApplicationAccess, Auth, ExportApplications},
    entities::{application, audit_event, sea_orm_active_enums as db_enum},
    error::ApiError,
    forms::{Field, FieldType, Form},
    hackathon_forms::{self, FormQuery},
    state::AppState,
};

#[derive(OpenApi)]
#[openapi(paths(export_applications))]
pub struct ExportsApiDoc;

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/hackathons/{slug}/applications/export",
        post(export_applications),
    )
}

/// Which submitted applications to export. Name, email and status are always included.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct ExportRequest {
    /// Question `id`s from the current form, in column order. File questions can't be exported.
    #[serde(default)]
    fields: Vec<String>,
    /// Only applications with this status: `pending`, `accepted`, `rejected`, `waitlisted` or `withdrawn`.
    #[serde(default)]
    status: Option<String>,
}

#[utoipa::path(post, path = "/api/hackathons/{slug}/applications/export", tag = "applications",
    params(("slug" = String, Path, description = "Hackathon slug"), FormQuery),
    request_body = ExportRequest,
    responses((status = 200, content_type = "text/csv", body = String,
            description = "Submitted applications as CSV, oldest submission first"),
        (status = 400, body = crate::error::ErrorResponse),
        (status = 401, body = crate::error::ErrorResponse),
        (status = 403, body = crate::error::ErrorResponse),
        (status = 404, body = crate::error::ErrorResponse),
        (status = 422, body = crate::error::ErrorResponse),
        (status = 500, body = crate::error::ErrorResponse)))]
async fn export_applications(
    auth: Auth<ExportApplications>,
    audit: Audit,
    FormQuery { form: form_slug }: FormQuery,
    input: Result<Json<ExportRequest>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(input) =
        input.map_err(|_error| ApiError::BadRequest("Invalid JSON request.".into()))?;
    let hackathon = auth.data;
    let schema = match &form_slug {
        Some(slug) => hackathon_forms::find(&hackathon.data, slug)?.form_schema,
        None => hackathon.application_schema,
    };
    let form = Form::parse(&schema).map_err(|errors| {
        ApiError::Internal(anyhow::anyhow!(
            "hackathon {} has an invalid form: {errors:?}",
            hackathon.id
        ))
    })?;
    let mut errors = BTreeMap::new();
    let mut columns: Vec<Field> = Vec::new();
    for (index, id) in input.fields.iter().enumerate() {
        let question = form
            .fields()
            .map(|(_, field)| field)
            .find(|field| field.id == *id);
        let message = match question {
            None => "This question isn't on the form.",
            Some(field) if field.kind == FieldType::File => "File questions can't be exported.",
            Some(field) if columns.iter().any(|column| column.id == field.id) => {
                "This question is already included."
            }
            Some(field) => {
                columns.push(field.clone());
                continue;
            }
        };
        errors.insert(format!("fields[{index}]"), message.into());
    }
    let status = match input.status.as_deref() {
        None => None,
        Some(status) => {
            let parsed = db_enum::ApplicationStatus::try_from_value(&status.to_owned()).ok();
            if parsed.is_none() {
                errors.insert("status".into(), "Unknown application status.".into());
            }
            parsed
        }
    };
    if !errors.is_empty() {
        return Err(ApiError::Validation(errors));
    }

    let source = form_slug.as_ref().map_or_else(
        || "applicants".into(),
        |slug| format!("{slug} form responses"),
    );
    let reason = format!(
        "Exported {source} as CSV with columns: name, email, status{}",
        columns
            .iter()
            .map(|column| format!(", {}", column.id))
            .collect::<String>()
    );
    let hackathon_id = hackathon.id;
    let filename = form_slug.as_ref().map_or_else(
        || format!("{}-applications.csv", hackathon.slug),
        |slug| format!("{}-{slug}-responses.csv", hackathon.slug),
    );
    let (rows, forms) = audit
        .write(Scope::Hackathon(hackathon_id), Some(&reason), |db| {
            Box::pin(async move {
                db.execute_raw(statement(
                    "INSERT INTO audit_event(id,hackathon_id,actor_user_id,action,resource_type,resource_key,reason)
                        VALUES(gen_random_uuid(),$1,current_setting('terrier.actor_user_id')::uuid,'accessed',
                            'hackathon',jsonb_build_object('id',$1::uuid),current_setting('terrier.audit_reason'))",
                    [hackathon_id.into()],
                ))
                .await?;
                let mut query =
                    responses_in(hackathon_id, form_slug.as_deref(), ApplicationAccess::Manager);
                if let Some(status) = status {
                    query = query.filter(reviewer_status_filter(status));
                }
                let rows = with_applicant(query)
                    .order_by_asc(application::Column::SubmittedAt)
                    .order_by_asc(application::Column::Id)
                    .all(db)
                    .await?;
                let forms: HashMap<Uuid, Form> = audit_event::Entity::find()
                    .filter(
                        audit_event::Column::Id
                            .is_in(rows.iter().filter_map(|(model, _)| model.submitted_audit_id)),
                    )
                    .select_only()
                    .column(audit_event::Column::Id)
                    .column(audit_event::Column::AfterData)
                    .into_tuple::<(Uuid, Option<Value>)>()
                    .all(db)
                    .await?
                    .into_iter()
                    .map(|(id, after_data)| Ok((id, submitted_form(id, after_data)?)))
                    .collect::<Result<_, ApiError>>()?;
                Ok((rows, forms))
            })
        })
        .await?;

    // A byte order mark lets spreadsheet apps detect UTF-8 names.
    let mut csv = String::from("\u{feff}");
    let header = ["Name", "Email", "Status"]
        .into_iter()
        .chain(columns.iter().map(|column| column.label.as_str()));
    push_row(&mut csv, header);
    for (model, applicant) in rows {
        let applicant = applicant.ok_or_else(|| {
            ApiError::Internal(anyhow::anyhow!("application {} has no user", model.id))
        })?;
        let status = model
            .preliminary_status
            .or(model.status)
            .map(|status| status.to_value())
            .unwrap_or_default();
        let form = model
            .submitted_audit_id
            .and_then(|id| forms.get(&id))
            .ok_or_else(|| {
                ApiError::Internal(anyhow::anyhow!(
                    "application {} has no submitted form",
                    model.id
                ))
            })?;
        let answers: Vec<String> = columns
            .iter()
            .map(|column| answer_text(submitted_field(form, column), model.data.get(&column.id)))
            .collect();
        let row = [
            applicant.display_name.as_str(),
            applicant.email.as_str(),
            status.as_str(),
        ]
        .into_iter()
        .chain(answers.iter().map(String::as_str));
        push_row(&mut csv, row);
    }

    Ok((
        [
            (CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
            (
                CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        csv,
    ))
}

/// Writes a quoted CSV row. Cells that spreadsheets would run as formulas are prefixed with `'`.
fn push_row<'a>(csv: &mut String, cells: impl Iterator<Item = &'a str>) {
    let cells: Vec<String> = cells
        .map(|cell| {
            let prefix = if cell.starts_with(['=', '+', '-', '@', '\t', '\r']) {
                "'"
            } else {
                ""
            };
            format!("\"{prefix}{}\"", cell.replace('"', "\"\""))
        })
        .collect();
    csv.push_str(&cells.join(","));
    csv.push_str("\r\n");
}

/// The question as the applicant answered it, so later edits to option labels don't change the export. A question added after submission has no answer, so its current definition is used.
fn submitted_field<'a>(form: &'a Form, column: &'a Field) -> &'a Field {
    form.fields()
        .map(|(_, field)| field)
        .find(|field| field.id == column.id)
        .unwrap_or(column)
}

/// An answer as spreadsheet text, with choice `id`s shown as their labels.
fn answer_text(field: &Field, answer: Option<&Value>) -> String {
    let label = |id: &str| {
        field
            .options
            .iter()
            .find(|option| option.id == id)
            .map_or(id, |option| option.label.as_str())
            .to_owned()
    };
    match answer {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text))
            if matches!(field.kind, FieldType::SingleChoice | FieldType::Dropdown) =>
        {
            label(text)
        }
        Some(Value::String(text)) => text.clone(),
        Some(Value::Bool(checked)) => if *checked { "Yes" } else { "No" }.into(),
        Some(Value::Array(choices)) => choices
            .iter()
            .filter_map(Value::as_str)
            .map(label)
            .collect::<Vec<_>>()
            .join("; "),
        Some(other) => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{answer_text, push_row, submitted_field};
    use crate::forms::{Field, Form};

    #[test]
    fn cells_are_quoted_and_formulas_are_neutralized() {
        let mut csv = String::new();
        push_row(
            &mut csv,
            ["Ada", "say \"hi\"", "=SUM(A1)", "-1", "a,b\nc"].into_iter(),
        );
        assert_eq!(
            csv,
            "\"Ada\",\"say \"\"hi\"\"\",\"'=SUM(A1)\",\"'-1\",\"a,b\nc\"\r\n"
        );
    }

    #[test]
    fn answers_use_option_labels() {
        let field: Field = serde_json::from_value(json!({
            "id": "shirt",
            "label": "Shirt",
            "type": "multi_choice",
            "required": false,
            "options": [{"id": "s", "label": "Small"}]
        }))
        .unwrap();
        assert_eq!(answer_text(&field, Some(&json!(["s", "xl"]))), "Small; xl");
        assert_eq!(answer_text(&field, None), "");
        assert_eq!(answer_text(&field, Some(&json!(true))), "Yes");
        assert_eq!(answer_text(&field, Some(&json!(3.5))), "3.5");
    }

    #[test]
    fn answers_keep_the_submitted_option_label() {
        let choice = |label: &str| {
            json!({"id": "size", "label": "Size", "type": "dropdown", "required": false,
                "options": [{"id": "l", "label": label}]})
        };
        let current: Field = serde_json::from_value(choice("Extra large")).unwrap();
        let submitted: Form = serde_json::from_value(
            json!({"sections": [{"title": "About you", "rows": [[choice("Large")]]}]}),
        )
        .unwrap();
        let empty: Form = serde_json::from_value(json!({})).unwrap();

        let answer = json!("l");
        assert_eq!(
            answer_text(submitted_field(&submitted, &current), Some(&answer)),
            "Large"
        );
        assert_eq!(answer_text(submitted_field(&empty, &current), None), "");
    }
}

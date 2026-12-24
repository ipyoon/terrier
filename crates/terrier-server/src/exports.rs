use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::Context;
use async_zip::{Compression, ZipEntryBuilder, tokio::write::ZipFileWriter};
use axum::{
    Extension, Json, Router,
    body::Body,
    extract::rejection::JsonRejection,
    http::header::{CONTENT_DISPOSITION, CONTENT_TYPE},
    response::{IntoResponse, Response},
    routing::post,
};
use futures_util::StreamExt;
use sea_orm::{
    ActiveEnum, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use serde::Deserialize;
use serde_json::Value;
use tokio::io::DuplexStream;
use tokio_util::io::ReaderStream;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use crate::{
    applications::{
        applications_in, attendance_status, database_now, reviewer_status_filter, statement,
        submitted_form, with_applicant,
    },
    audit::{Audit, Scope},
    auth::policy::{ApplicationAccess, Auth, ExportApplications},
    entities::{application, audit_event, sea_orm_active_enums as db_enum, user},
    error::ApiError,
    files::Attachment,
    forms::{Field, FieldType, Form},
    state::AppState,
    storage::Storage,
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

/// Which submitted applications and answers to export. Name, email, status, decision, attendance and submission time are always included.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct ExportRequest {
    /// Question `id`s from the current form, in column order. Including a file question returns a ZIP archive with the CSV and each applicant's uploaded file for that question.
    #[serde(default)]
    fields: Vec<String>,
    /// Applicants' user IDs in row order, such as the rows shown in a filtered table. Omit to export every submitted application, oldest submission first.
    #[serde(default)]
    #[schema(value_type = Option<Vec<String>>)]
    user_ids: Option<Vec<Uuid>>,
    /// Only applications with this status: `pending`, `accepted`, `rejected`, `waitlisted` or `withdrawn`.
    #[serde(default)]
    status: Option<String>,
}

/// An uploaded file and its path in the exported archive.
struct ArchiveFile {
    path: String,
    key: String,
}

#[utoipa::path(post, path = "/api/hackathons/{slug}/applications/export", tag = "applications",
    params(("slug" = String, Path, description = "Hackathon slug")),
    request_body = ExportRequest,
    responses((status = 200, content_type = "text/csv", body = String,
            description = "Submitted applications as CSV, or a ZIP archive with the CSV and uploaded files when `fields` includes a file question"),
        (status = 400, body = crate::error::ErrorResponse),
        (status = 401, body = crate::error::ErrorResponse),
        (status = 403, body = crate::error::ErrorResponse),
        (status = 404, body = crate::error::ErrorResponse),
        (status = 422, body = crate::error::ErrorResponse),
        (status = 500, body = crate::error::ErrorResponse)))]
async fn export_applications(
    auth: Auth<ExportApplications>,
    audit: Audit,
    Extension(storage): Extension<Storage>,
    input: Result<Json<ExportRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(input) =
        input.map_err(|_error| ApiError::BadRequest("Invalid JSON request.".into()))?;
    let hackathon = auth.data;
    let form = Form::parse(&hackathon.application_schema).map_err(|errors| {
        ApiError::Internal(anyhow::anyhow!(
            "hackathon {} has an invalid application form: {errors:?}",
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
    if let Some(user_ids) = &input.user_ids {
        let mut seen = HashSet::new();
        for (index, id) in user_ids.iter().enumerate() {
            if !seen.insert(id) {
                errors.insert(
                    format!("user_ids[{index}]"),
                    "This applicant is already included.".into(),
                );
            }
        }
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
    let with_files = columns.iter().any(|column| column.kind == FieldType::File);
    let zone = jiff::tz::TimeZone::get(&hackathon.time_zone)
        .with_context(|| format!("hackathon {} has an unknown time zone", hackathon.id))
        .map_err(ApiError::Internal)?;

    let hackathon_id = hackathon.id;
    let user_ids = input.user_ids;
    let column_ids: String = columns
        .iter()
        .map(|column| format!(", {}", column.id))
        .collect();
    let (rows, forms, now) = audit
        .write(Scope::Hackathon(hackathon_id), None, |db| {
            Box::pin(async move {
                let mut query = applications_in(hackathon_id, ApplicationAccess::Manager);
                if let Some(user_ids) = &user_ids {
                    query = query.filter(application::Column::UserId.is_in(user_ids.clone()));
                }
                if let Some(status) = status {
                    query = query.filter(reviewer_status_filter(status));
                }
                let mut rows = with_applicant(query)
                    .order_by_asc(application::Column::SubmittedAt)
                    .order_by_asc(application::Column::Id)
                    .all(db)
                    .await?;
                if let Some(user_ids) = &user_ids {
                    rows = in_requested_order(rows, user_ids)?;
                }
                let reason = format!(
                    "Exported {} applicants with columns: name, email, status, decision, attendance, submitted{column_ids}",
                    rows.len(),
                );
                db.execute_raw(statement(
                    "INSERT INTO audit_event(id,hackathon_id,actor_user_id,action,resource_type,resource_key,reason)
                        VALUES(gen_random_uuid(),$1,current_setting('terrier.actor_user_id')::uuid,'accessed',
                            'hackathon',jsonb_build_object('id',$1::uuid),$2)",
                    [hackathon_id.into(), reason.into()],
                ))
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
                Ok((rows, forms, database_now(db).await?))
            })
        })
        .await?;

    // A byte order mark lets spreadsheet apps detect UTF-8 names.
    let mut csv = String::from("\u{feff}");
    let header = [
        "Name",
        "Email",
        "Status",
        "Decision",
        "Attendance",
        "Submitted",
    ]
    .into_iter()
    .chain(columns.iter().map(|column| column.label.as_str()));
    push_row(&mut csv, header);
    let mut files = Vec::new();
    let mut paths = HashSet::new();
    for (model, applicant) in rows {
        let applicant = applicant.ok_or_else(|| {
            ApiError::Internal(anyhow::anyhow!("application {} has no user", model.id))
        })?;
        let status = model
            .preliminary_status
            .as_ref()
            .or(model.status.as_ref())
            .map(ActiveEnum::to_value)
            .unwrap_or_default();
        let decision = if model.preliminary_status.is_some() {
            "Not released"
        } else if model.decision_released_at.is_some() {
            "Released"
        } else {
            "Undecided"
        };
        let attendance = attendance_status(&model, now)
            .as_ref()
            .map(ActiveEnum::to_value)
            .unwrap_or_default();
        let submitted = model
            .submitted_at
            .map(|at| {
                let timestamp: jiff::Timestamp = at.to_rfc3339().parse()?;
                Ok::<_, jiff::Error>(
                    timestamp
                        .to_zoned(zone.clone())
                        .strftime("%Y-%m-%d %H:%M")
                        .to_string(),
                )
            })
            .transpose()
            .context("format submission time")
            .map_err(ApiError::Internal)?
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
        let attachments = if with_files {
            Attachment::list(&model)?
        } else {
            Vec::new()
        };
        let mut answers = Vec::new();
        for column in &columns {
            let field = submitted_field(form, column);
            let answer = model.data.get(&column.id);
            if field.kind != FieldType::File {
                answers.push(answer_text(field, answer));
                continue;
            }
            let id = match answer {
                None | Some(Value::Null) => {
                    answers.push(String::new());
                    continue;
                }
                Some(Value::String(id)) => id,
                Some(other) => {
                    return Err(ApiError::Internal(anyhow::anyhow!(
                        "application {} answers file question {} with {other}",
                        model.id,
                        column.id
                    )));
                }
            };
            let attachment = attachments
                .iter()
                .find(|attachment| attachment.submitted && attachment.id.to_string() == *id)
                .ok_or_else(|| {
                    ApiError::Internal(anyhow::anyhow!(
                        "application {} answers {} with missing upload {id}",
                        model.id,
                        column.id
                    ))
                })?;
            let path = archive_path(
                &mut paths,
                &column.id,
                &applicant.display_name,
                &attachment.filename,
            );
            answers.push(path.clone());
            files.push(ArchiveFile {
                path,
                key: attachment.key.clone(),
            });
        }
        let row = [
            applicant.display_name.as_str(),
            applicant.email.as_str(),
            status.as_str(),
            decision,
            attendance.as_str(),
            submitted.as_str(),
        ]
        .into_iter()
        .chain(answers.iter().map(String::as_str));
        push_row(&mut csv, row);
    }

    let name = format!("{}-applications", hackathon.slug);
    if !with_files {
        return Ok((
            [
                (CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
                (
                    CONTENT_DISPOSITION,
                    format!("attachment; filename=\"{name}.csv\""),
                ),
            ],
            csv,
        )
            .into_response());
    }

    // Streaming keeps large archives out of memory and lets the download outlast the request timeout.
    let (writer, reader) = tokio::io::duplex(64 * 1024);
    let task = tokio::spawn(write_archive(
        writer,
        format!("{name}.csv"),
        csv,
        files,
        storage,
    ));
    // A failed archive must end the download with an error, not a truncated file that looks complete.
    let outcome = futures_util::stream::once(async move {
        let error = match task.await {
            Ok(Ok(())) => return None,
            Ok(Err(error)) => error,
            Err(error) => error.into(),
        };
        tracing::error!(hackathon = %hackathon_id, "application export failed: {error:#}");
        Some(Err(std::io::Error::other("application export failed")))
    })
    .filter_map(std::future::ready);
    Ok((
        [
            (CONTENT_TYPE, "application/zip".to_owned()),
            (
                CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}.zip\""),
            ),
        ],
        Body::from_stream(ReaderStream::new(reader).chain(outcome)),
    )
        .into_response())
}

/// Orders rows as requested. Every requested applicant must have a submitted application.
fn in_requested_order(
    rows: Vec<(application::Model, Option<user::Model>)>,
    user_ids: &[Uuid],
) -> Result<Vec<(application::Model, Option<user::Model>)>, ApiError> {
    let mut by_user: HashMap<Uuid, _> = rows.into_iter().map(|row| (row.0.user_id, row)).collect();
    let mut errors = BTreeMap::new();
    let mut ordered = Vec::with_capacity(user_ids.len());
    for (index, id) in user_ids.iter().enumerate() {
        match by_user.remove(id) {
            Some(row) => ordered.push(row),
            None => {
                errors.insert(
                    format!("user_ids[{index}]"),
                    "This applicant has no submitted application.".into(),
                );
            }
        }
    }
    if !errors.is_empty() {
        return Err(ApiError::Validation(errors));
    }
    Ok(ordered)
}

async fn write_archive(
    writer: DuplexStream,
    csv_name: String,
    csv: String,
    files: Vec<ArchiveFile>,
    storage: Storage,
) -> anyhow::Result<()> {
    let mut archive = ZipFileWriter::with_tokio(writer);
    archive
        .write_entry_whole(
            ZipEntryBuilder::new(csv_name.into(), Compression::Stored),
            csv.as_bytes(),
        )
        .await
        .context("write CSV to archive")?;
    // Fetch a few files ahead so storage latency doesn't stall the download.
    let mut contents = futures_util::stream::iter(files)
        .map(|file| {
            let storage = storage.clone();
            async move { Ok::<_, anyhow::Error>((storage.get(&file.key).await?, file.path)) }
        })
        .buffered(4);
    while let Some(file) = contents.next().await {
        let (body, path) = file?;
        archive
            .write_entry_whole(
                ZipEntryBuilder::new(path.clone().into(), Compression::Stored),
                &body,
            )
            .await
            .with_context(|| format!("write {path} to archive"))?;
    }
    archive.close().await.context("finish archive")?;
    Ok(())
}

/// A unique path in the archive: the question's folder, then the applicant's name and the upload's extension.
fn archive_path(
    taken: &mut HashSet<String>,
    question: &str,
    applicant: &str,
    filename: &str,
) -> String {
    let mut name: String = applicant
        .chars()
        .map(|char| {
            if char.is_alphanumeric() || " -_.,'()".contains(char) {
                char
            } else {
                '_'
            }
        })
        .take(100)
        .collect();
    name = name.trim_matches([' ', '.']).to_owned();
    if name.is_empty() {
        name = "Applicant".into();
    }
    let extension = filename
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .filter(|extension| {
            (1..=10).contains(&extension.len())
                && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
        .map(|extension| format!(".{extension}"))
        .unwrap_or_default();
    let mut path = format!("{question}/{name}{extension}");
    let mut copy = 1;
    // Compare without case, since common file systems ignore it.
    while !taken.insert(path.to_lowercase()) {
        copy += 1;
        path = format!("{question}/{name} ({copy}){extension}");
    }
    path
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

    use std::collections::HashSet;

    use super::{answer_text, archive_path, push_row, submitted_field};
    use crate::forms::{Field, Form};

    #[test]
    fn archive_paths_are_safe_and_unique() {
        let mut taken = HashSet::new();
        let mut path = |applicant: &str, filename: &str| {
            archive_path(&mut taken, "resume", applicant, filename)
        };
        assert_eq!(path("Ada Lovelace", "CV.PDF"), "resume/Ada Lovelace.pdf");
        assert_eq!(
            path("ada lovelace", "cv.pdf"),
            "resume/ada lovelace (2).pdf"
        );
        assert_eq!(path("../a/b", "notes"), "resume/_a_b");
        assert_eq!(path(" . ", "x.tar.gz"), "resume/Applicant.gz");
        assert_eq!(path("José", "x.p d f"), "resume/José");
    }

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

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{entities::user, files::FileFields};

const SHORT_TEXT_LIMIT: usize = 255;
const LONG_TEXT_LIMIT: usize = 10_000;

/// A hackathon's application form. Answers are keyed by field `id`.
#[derive(Clone, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Form {
    /// Sections in display order. `{}` is a form with no sections.
    #[serde(default)]
    pub sections: Vec<Section>,
}

/// A titled group of questions.
#[derive(Clone, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub title: String,
    /// A short description shown under the title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Rows in display order. Questions in a row are shown side by side.
    pub rows: Vec<Vec<Field>>,
}

#[derive(Clone, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Field {
    /// Stable item ID and, for questions, the answer key.
    /// Keep it when renaming or reordering the question.
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: FieldType,
    /// Submitting requires an answer. A required checkbox must be checked.
    pub required: bool,
    /// Choices for `single_choice`, `dropdown` and `multi_choice`; omitted for other types.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<FieldOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_words: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_characters: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_rules: Option<LinkRules>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<LocationRules>,
    /// Show this item only when an earlier choice or checkbox matches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_when: Option<VisibilityRule>,
    /// Fills this answer from the applicant's sign-in and locks it when their account has the value
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<IdentityField>,
}

/// A sign-in value a question can be filled from.
/// `email` needs an email question and the others need a short text question.
/// Only university sign-in provides `school`.
#[derive(Clone, Copy, PartialEq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum IdentityField {
    GivenName,
    FamilyName,
    Email,
    School,
}

impl IdentityField {
    fn question_type(self) -> FieldType {
        match self {
            Self::Email => FieldType::Email,
            Self::GivenName | Self::FamilyName | Self::School => FieldType::Text,
        }
    }

    fn value(self, user: &user::Model) -> Option<&str> {
        match self {
            Self::GivenName => user.given_name.as_deref(),
            Self::FamilyName => user.family_name.as_deref(),
            Self::Email => Some(&user.email),
            Self::School => user.school.as_deref(),
        }
    }
}

#[derive(Clone, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LocationRules {
    #[serde(default)]
    pub multiple: bool,
    #[serde(default)]
    pub suggestions: Vec<String>,
}

#[derive(Clone, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LinkRules {
    #[serde(default)]
    pub https_required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hostnames: Vec<String>,
}

impl LinkRules {
    fn allowed_hosts(&self) -> impl Iterator<Item = &str> {
        self.hostname
            .iter()
            .chain(&self.hostnames)
            .map(|host| host.trim())
    }
}

#[derive(Clone, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibilityRule {
    pub field_id: String,
    pub value: VisibilityValue,
    /// Place a short-text follow-up beside the selected option.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inline: Option<bool>,
}

#[derive(Clone, Deserialize, Serialize, ToSchema)]
#[serde(untagged)]
pub enum VisibilityValue {
    /// An option `id` of a choice question, or the text a short text answer must equal,
    /// ignoring case and surrounding spaces
    Answer(String),
    Checked(bool),
}

impl VisibilityRule {
    fn valid_for(&self, source: &Field) -> bool {
        match (&self.value, source.kind) {
            (VisibilityValue::Checked(_), FieldType::Checkbox) => true,
            (
                VisibilityValue::Answer(id),
                FieldType::SingleChoice | FieldType::Dropdown | FieldType::MultiChoice,
            ) => source.options.iter().any(|option| option.id == *id),
            (VisibilityValue::Answer(text), FieldType::Text) => {
                is_label(text) && !text.contains(['\r', '\n'])
            }
            _ => false,
        }
    }

    fn matches(&self, answer: Option<&Value>) -> bool {
        match &self.value {
            VisibilityValue::Checked(value) => {
                answer.and_then(Value::as_bool).unwrap_or(false) == *value
            }
            VisibilityValue::Answer(expected) => {
                answer.and_then(Value::as_str).is_some_and(|text| {
                    text.trim().to_lowercase() == expected.trim().to_lowercase()
                }) || answer
                    .and_then(Value::as_array)
                    .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(expected)))
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    /// One line, up to 255 characters
    Text,
    /// Up to 10,000 characters
    LongText,
    Email,
    Phone,
    Date,
    Location,
    /// An `http` or `https` link
    Url,
    /// Any number, including decimals
    Number,
    /// A whole number
    Integer,
    /// One option `id`
    SingleChoice,
    /// One option `id`, picked from a dropdown list
    Dropdown,
    /// A list of distinct option `id`s
    MultiChoice,
    /// `true` or `false`
    Checkbox,
    /// An attachment UUID returned by the upload route
    File,
    /// Display-only text. The label supplies the body.
    DisplayText,
}

impl FieldType {
    fn accepts_answer(self) -> bool {
        self != Self::DisplayText
    }
}

/// One answer. `null`, empty text and empty lists count as unanswered.
#[derive(Serialize, ToSchema)]
#[serde(untagged)]
pub enum Answer {
    /// Text, email, link, single choice option `id` or file ID
    Text(String),
    Number(f64),
    /// A checkbox
    Checked(bool),
    /// Multiple choice option `id`s
    Choices(Vec<String>),
    /// An unanswered question
    Unanswered,
}

#[derive(Clone, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct FieldOption {
    /// Stable answer value, with the same rules as a field `id`
    pub id: String,
    pub label: String,
}

pub(crate) fn is_key(id: &str) -> bool {
    id.len() <= 64
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn is_label(label: &str) -> bool {
    !label.trim().is_empty() && label.chars().count() <= SHORT_TEXT_LIMIT
}

impl Form {
    /// Every item in display order, with its path such as `sections[0].rows[1][0]`.
    pub(crate) fn fields(&self) -> impl Iterator<Item = (String, &Field)> {
        self.sections
            .iter()
            .enumerate()
            .flat_map(|(section_index, section)| {
                section
                    .rows
                    .iter()
                    .enumerate()
                    .flat_map(move |(row_index, row)| {
                        row.iter().enumerate().map(move |(index, field)| {
                            (
                                format!("sections[{section_index}].rows[{row_index}][{index}]"),
                                field,
                            )
                        })
                    })
            })
    }

    /// Parses and checks a form definition. Error keys are relative to the form, such as `fields[0].id`.
    pub fn parse(value: &Value) -> Result<Self, BTreeMap<String, String>> {
        // Serde also accepts a struct written as a list, so `[]` would parse as an empty form.
        if !value.is_object() {
            return Err(BTreeMap::from([(
                String::new(),
                "Send the application form as an object with a `sections` list.".into(),
            )]));
        }
        let form: Self = serde_json::from_value(value.clone()).map_err(|error| {
            BTreeMap::from([(
                String::new(),
                format!("Use the application form format: {error}."),
            )])
        })?;
        let mut errors = BTreeMap::new();
        for (index, section) in form.sections.iter().enumerate() {
            if !is_label(&section.title) {
                errors.insert(
                    format!("sections[{index}].title"),
                    "Use 1 to 255 characters.".into(),
                );
            }
            if section
                .description
                .as_ref()
                .is_some_and(|description| description.chars().count() > SHORT_TEXT_LIMIT)
            {
                errors.insert(
                    format!("sections[{index}].description"),
                    "Use at most 255 characters.".into(),
                );
            }
            for (row_index, row) in section.rows.iter().enumerate() {
                if row.is_empty() {
                    errors.insert(
                        format!("sections[{index}].rows[{row_index}]"),
                        "Add at least one question or text block to this row.".into(),
                    );
                } else if row.len() > 1
                    && row.iter().any(|field| field.kind == FieldType::DisplayText)
                {
                    errors.insert(
                        format!("sections[{index}].rows[{row_index}]"),
                        "Place text blocks on their own row.".into(),
                    );
                }
            }
        }
        let mut earlier = BTreeMap::<&str, &Field>::new();
        for (path, field) in form.fields() {
            let at = |part: &str| format!("{path}.{part}");
            if !is_key(&field.id) {
                errors.insert(
                    at("id"),
                    "Use up to 64 lowercase letters, digits and underscores, starting with a letter."
                        .into(),
                );
            } else if earlier.contains_key(field.id.as_str()) {
                errors.insert(at("id"), "Each question needs a different ID.".into());
            }
            if let Some(rule) = &field.show_when
                && !earlier
                    .get(rule.field_id.as_str())
                    .is_some_and(|source| rule.valid_for(source))
            {
                errors.insert(
                    at("show_when"),
                    "Choose an earlier question and the answer that shows this one.".into(),
                );
            }
            if let Some(rule) = &field.show_when
                && rule.inline == Some(true)
                && (field.kind != FieldType::Text
                    || !earlier.get(rule.field_id.as_str()).is_some_and(|source| {
                        matches!(
                            source.kind,
                            FieldType::SingleChoice | FieldType::Dropdown | FieldType::MultiChoice
                        )
                    }))
            {
                errors.insert(
                    at("show_when.inline"),
                    "Only short text can appear beside a choice.".into(),
                );
            }
            earlier.insert(field.id.as_str(), field);
            if field.label.trim().is_empty() || field.label.chars().count() > LONG_TEXT_LIMIT {
                errors.insert(at("label"), "Use 1 to 10,000 characters.".into());
            }
            if !field.kind.accepts_answer() && field.required {
                errors.insert(
                    at("required"),
                    "Display content cannot require an answer.".into(),
                );
            }
            for (key, limit) in [
                ("max_words", field.max_words),
                ("max_characters", field.max_characters),
            ] {
                if let Some(limit) = limit
                    && (field.kind != FieldType::LongText
                        || limit == 0
                        || limit as usize > LONG_TEXT_LIMIT)
                {
                    errors.insert(
                        at(key),
                        "Use a limit from 1 to 10,000 on a long text question.".into(),
                    );
                }
            }
            if let Some(identity) = field.identity
                && field.kind != identity.question_type()
            {
                errors.insert(
                    at("identity"),
                    "Link email to an email question and names or school to a short text question."
                        .into(),
                );
            }
            if let Some(rules) = &field.link_rules {
                if field.kind != FieldType::Url {
                    errors.insert(
                        at("link_rules"),
                        "Link rules require a URL question.".into(),
                    );
                }
                if rules.allowed_hosts().any(|hostname| {
                    !matches!(url::Host::parse(hostname), Ok(url::Host::Domain(domain)) if domain.eq_ignore_ascii_case(hostname) && hostname.contains('.') && !hostname.ends_with('.'))
                }) {
                    errors.insert(
                        at("link_rules.hostname"),
                        "Enter a domain such as github.com.".into(),
                    );
                }
            }
            if let Some(location) = &field.location
                && (field.kind != FieldType::Location
                    || location.suggestions.len() > 1000
                    || location
                        .suggestions
                        .iter()
                        .any(|item| !is_label(item) || item.contains(['\r', '\n'])))
            {
                errors.insert(
                    at("location"),
                    "Use at most 1,000 single-line location suggestions.".into(),
                );
            }
            let choice = matches!(
                field.kind,
                FieldType::SingleChoice | FieldType::Dropdown | FieldType::MultiChoice
            );
            if choice && field.options.is_empty() {
                errors.insert(at("options"), "Add at least one option.".into());
            }
            if !choice && !field.options.is_empty() {
                errors.insert(at("options"), "Only choice questions have options.".into());
            }
            let mut option_ids = HashSet::new();
            for (option_index, option) in field.options.iter().enumerate() {
                let at = |part: &str| format!("{path}.options[{option_index}].{part}");
                if !is_key(&option.id) {
                    errors.insert(
                        at("id"),
                        "Use up to 64 lowercase letters, digits and underscores, starting with a letter."
                            .into(),
                    );
                } else if !option_ids.insert(option.id.as_str()) {
                    errors.insert(at("id"), "Each option needs a different ID.".into());
                }
                if !is_label(&option.label) {
                    errors.insert(at("label"), "Use 1 to 255 characters.".into());
                }
            }
        }
        if errors.is_empty() {
            Ok(form)
        } else {
            Err(errors)
        }
    }

    /// Checks that `file` questions are exactly the questions with upload rules, because uploads are accepted only for `file_fields` keys. Error keys are relative to the form.
    pub fn check_file_questions(&self, file_fields: &FileFields) -> BTreeMap<String, String> {
        let mut errors = BTreeMap::new();
        for (path, field) in self.fields() {
            let is_file = field.kind == FieldType::File;
            if is_file == file_fields.contains_key(&field.id) {
                continue;
            }
            let message = if is_file {
                "Add upload rules for this question to the file fields."
            } else {
                "This ID has upload rules in the file fields. Make it a file question or use another ID."
            };
            errors.insert(format!("{path}.type"), message.into());
        }
        errors
    }

    fn hidden_fields(&self, answers: &Map<String, Value>) -> HashSet<&str> {
        let mut hidden = HashSet::new();
        for (_, field) in self.fields() {
            if let Some(rule) = &field.show_when
                && (hidden.contains(rule.field_id.as_str())
                    || !rule.matches(answers.get(&rule.field_id)))
            {
                hidden.insert(field.id.as_str());
            }
        }
        hidden
    }

    /// Sets answers to questions linked to sign-in values the account has
    pub fn apply_identity(&self, answers: &mut Map<String, Value>, user: &user::Model) {
        for (_, field) in self.fields() {
            if let Some(value) = field.identity.and_then(|identity| identity.value(user)) {
                answers.insert(field.id.clone(), Value::String(value.to_owned()));
            }
        }
    }

    /// Removes answers to currently hidden questions from a submission.
    pub fn submission_answers(&self, answers: &Map<String, Value>) -> Map<String, Value> {
        let hidden = self.hidden_fields(answers);
        answers
            .iter()
            .filter(|(id, _)| !hidden.contains(id.as_str()))
            .map(|(id, answer)| (id.clone(), answer.clone()))
            .collect()
    }

    /// Checks answers keyed by field ID against the applicant's `stored` working copy.
    /// Drafts may leave questions unanswered; submissions must answer every required one.
    /// Error keys are field IDs.
    ///
    /// Organizers can edit the form after people start applying. Answers to removed questions are kept as long as they are unchanged, and drafts may keep unchanged answers that no longer fit an edited question, so a form edit never blocks saving other answers.
    pub fn check(
        &self,
        answers: &Map<String, Value>,
        stored: &Map<String, Value>,
        submit: bool,
    ) -> BTreeMap<String, String> {
        let mut errors = BTreeMap::new();
        let unchanged = |key: &str, answer: &Value| stored.get(key) == Some(answer);
        let fields: Vec<&Field> = self
            .fields()
            .map(|(_, field)| field)
            .filter(|field| field.kind.accepts_answer())
            .collect();
        for (key, answer) in answers {
            if !fields.iter().any(|field| &field.id == key) && !unchanged(key, answer) {
                errors.insert(key.clone(), "This question is not on the form.".into());
            }
        }
        let hidden = self.hidden_fields(answers);
        for field in fields {
            let visible = !hidden.contains(field.id.as_str());
            let required_on_submit = submit && visible;
            let answer = answers.get(&field.id).filter(|answer| !is_blank(answer));
            match answer {
                None if required_on_submit && field.required => {
                    errors.insert(field.id.clone(), "Answer this question.".into());
                }
                None => {}
                Some(answer) if !required_on_submit && unchanged(&field.id, answer) => {}
                Some(answer) => {
                    if let Err(message) = field.check(answer, required_on_submit) {
                        errors.insert(field.id.clone(), message);
                    }
                }
            }
        }
        errors
    }
}

/// `null`, empty strings and empty lists count as unanswered. `false` and `0` are answers.
fn is_blank(answer: &Value) -> bool {
    match answer {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(items) => items.is_empty(),
        _ => false,
    }
}

impl Field {
    fn check(&self, answer: &Value, submit: bool) -> Result<(), String> {
        if let Some(text) = answer.as_str() {
            if let Some(limit) = self.max_words
                && text.split_whitespace().count() > limit as usize
            {
                return Err(format!("Use at most {limit} words."));
            }
            if let Some(limit) = self.max_characters
                && text.chars().count() > limit as usize
            {
                return Err(format!("Use at most {limit} characters."));
            }
        }
        if self.kind == FieldType::Url
            && let Some(rules) = &self.link_rules
            && let Some(Ok(link)) = answer.as_str().map(url::Url::parse)
        {
            if rules.https_required && link.scheme() != "https" {
                return Err("Enter a link starting with https://.".into());
            }
            if rules.allowed_hosts().next().is_some()
                && !link.host_str().is_some_and(|host| {
                    let host = site(host);
                    rules.allowed_hosts().any(|allowed| site(allowed) == host)
                })
            {
                let allowed = rules
                    .allowed_hosts()
                    .map(site)
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(format!("Enter a link on {allowed}."));
            }
        }
        self.check_type(answer, submit).map_err(str::to_owned)
    }

    fn check_type(&self, answer: &Value, submit: bool) -> Result<(), &'static str> {
        match self.kind {
            FieldType::DisplayText => Err("Display content cannot be answered."),
            FieldType::Text => match answer.as_str() {
                Some(text) if text.contains('\n') => Err("Use a single line."),
                Some(text) if text.chars().count() > SHORT_TEXT_LIMIT => {
                    Err("Use at most 255 characters.")
                }
                Some(_) => Ok(()),
                None => Err("Enter text."),
            },
            FieldType::LongText => match answer.as_str() {
                Some(text) if text.chars().count() > LONG_TEXT_LIMIT => {
                    Err("Use at most 10,000 characters.")
                }
                Some(_) => Ok(()),
                None => Err("Enter text."),
            },
            FieldType::Phone => match answer.as_str() {
                Some(text)
                    if text.trim().starts_with('+')
                        && phonenumber::parse(None, text).is_ok_and(|number| number.is_valid()) =>
                {
                    Ok(())
                }
                _ => Err("Enter a valid phone number with its country code."),
            },
            FieldType::Location => {
                let valid = |value: &Value| {
                    value
                        .as_str()
                        .is_some_and(|item| is_label(item) && !item.contains(['\r', '\n']))
                };
                if self.location.as_ref().is_some_and(|rules| rules.multiple) {
                    let locations = answer.as_array().ok_or("Add locations one at a time.")?;
                    let mut seen = HashSet::new();
                    if locations.len() > 20
                        || !locations.iter().all(|value| {
                            valid(value)
                                && seen.insert(
                                    value.as_str().unwrap_or_default().trim().to_lowercase(),
                                )
                        })
                    {
                        return Err("Enter up to 20 distinct locations.");
                    }
                    Ok(())
                } else if valid(answer) {
                    Ok(())
                } else {
                    Err("Enter a city or region.")
                }
            }
            FieldType::Date => match answer.as_str() {
                Some(text)
                    if text.len() == 10
                        && sea_orm::prelude::Date::parse_from_str(text, "%Y-%m-%d")
                            .is_ok_and(|date| date.format("%Y-%m-%d").to_string() == text)
                        && !text.starts_with("0000") =>
                {
                    Ok(())
                }
                _ => Err("Enter a valid calendar date."),
            },
            FieldType::Email => match answer.as_str() {
                Some(text) if is_email(text) => Ok(()),
                _ => Err("Enter an email address, such as name@example.com."),
            },
            FieldType::Url => match answer.as_str().map(url::Url::parse) {
                Some(Ok(link)) if matches!(link.scheme(), "http" | "https") => Ok(()),
                _ => Err("Enter a full link starting with https://."),
            },
            FieldType::Number => match answer {
                Value::Number(_) => Ok(()),
                _ => Err("Enter a number."),
            },
            FieldType::Integer => match answer {
                Value::Number(number) if number.is_i64() || number.is_u64() => Ok(()),
                _ => Err("Enter a whole number."),
            },
            FieldType::SingleChoice | FieldType::Dropdown => match answer.as_str() {
                Some(choice) if self.has_option(choice) => Ok(()),
                _ => Err("Choose one of the options."),
            },
            FieldType::MultiChoice => {
                let choices = answer.as_array().ok_or("Choose from the options.")?;
                let mut seen = HashSet::new();
                for choice in choices {
                    match choice.as_str() {
                        Some(choice) if self.has_option(choice) && seen.insert(choice) => {}
                        _ => return Err("Choose each option at most once, from the list."),
                    }
                }
                Ok(())
            }
            FieldType::Checkbox => match answer {
                Value::Bool(false) if submit && self.required => Err("Check this box to continue."),
                Value::Bool(_) => Ok(()),
                _ => Err("Answer with checked or unchecked."),
            },
            FieldType::File => match answer.as_str().map(Uuid::parse_str) {
                Some(Ok(_)) => Ok(()),
                _ => Err("Upload a file."),
            },
        }
    }

    fn has_option(&self, choice: &str) -> bool {
        self.options.iter().any(|option| option.id == choice)
    }
}

fn is_email(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !text.chars().any(char::is_whitespace)
        && !domain.contains('@')
}

fn site(host: &str) -> String {
    let host = host.to_ascii_lowercase();
    host.strip_prefix("www.").map(str::to_owned).unwrap_or(host)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn checks_multiple_locations() {
        let form = Form::parse(&json!({"sections": [{"title": "Sponsors", "rows": [
            [{"id": "work", "label": "Work locations", "type": "location", "required": false,
                "location": {"multiple": true, "suggestions": ["Pittsburgh, PA"]}}]
        ]}]}))
        .unwrap();
        let check = |answers: Value| form.check(answers.as_object().unwrap(), &Map::new(), true);
        assert!(check(json!({})).is_empty());
        assert!(check(json!({"work": ["Pittsburgh, PA", "Boston, MA"]})).is_empty());
        assert!(!check(json!({"work": ["Boston, MA", "  boston, MA  "]})).is_empty());
        assert!(!check(json!({"work": "Boston, MA"})).is_empty());
    }

    #[test]
    fn checks_international_phone_numbers() {
        let form = Form::parse(&json!({"sections": [{"title": "Contact", "rows": [
            [{"id": "phone", "label": "Phone", "type": "phone", "required": true}]
        ]}]}))
        .unwrap();
        let check = |number| {
            let answers = json!({"phone": number});
            form.check(answers.as_object().unwrap(), &Map::new(), true)
        };
        assert!(check("+1 412 268 2000").is_empty());
        assert!(check("+44 20 7946 0958").is_empty());
        assert!(!check("1").is_empty());
        assert!(!check("e").is_empty());
        assert!(!check("+1 111 111 1111").is_empty());
    }

    #[test]
    fn checks_calendar_dates_and_configured_limits() {
        let form = Form::parse(&json!({"sections": [{"title": "Questions", "rows": [
            [{"id": "date", "label": "Date", "type": "date", "required": true}],
            [{"id": "site", "label": "Profile", "type": "url", "required": true,
                "link_rules": {"https_required": true, "hostname": "github.com"}}],
            [{"id": "essay", "label": "Essay", "type": "long_text", "required": true,
                "max_words": 2, "max_characters": 10}]
        ]}]}))
        .unwrap();
        let check = |answers: Value| form.check(answers.as_object().unwrap(), &Map::new(), true);

        assert!(
            check(
                json!({"date": "2028-02-29", "site": "https://github.com/octocat",
            "essay": "two words"})
            )
            .is_empty()
        );
        let errors = check(
            json!({"date": "2026-02-29", "site": "http://github.com/octocat", "essay": "a b c"}),
        );
        assert_eq!(errors.len(), 3);
        assert_eq!(errors["essay"], "Use at most 2 words.");
        let errors = check(
            json!({"date": "2028-02-29", "site": "https://github.com.example.org/",
            "essay": "oneverylongword"}),
        );
        assert_eq!(errors["site"], "Enter a link on github.com.");
        assert_eq!(errors["essay"], "Use at most 10 characters.");
    }

    #[test]
    fn accepts_any_configured_link_domain() {
        let form = Form::parse(&rows(json!([[
            {"id":"profile","label":"Code profile","type":"url","required":false,
             "link_rules":{"https_required":true,"hostnames":["github.com"," GitLab.com "]}}
        ]])))
        .unwrap();
        let check = |url: &str| form.check(&answers(json!({"profile":url})), &Map::new(), true);
        assert!(check("https://github.com/octocat").is_empty());
        assert!(check("https://www.gitlab.com/example").is_empty());
        assert_eq!(
            check("https://gitlab.com.example.org")["profile"],
            "Enter a link on github.com, gitlab.com."
        );
        assert!(!check("http://gitlab.com/example").is_empty());
    }

    fn form() -> Form {
        Form::parse(&json!({"sections": [
            {"title": "About you", "description": "Tell us a little about yourself", "rows": [
                [{"id": "name", "label": "Name", "type": "text", "required": true},
                 {"id": "email", "label": "Email", "type": "email", "required": false}],
                [{"id": "bio", "label": "About you", "type": "long_text", "required": false}],
                [{"id": "site", "label": "Website", "type": "url", "required": false}],
                [{"id": "year", "label": "Year", "type": "integer", "required": true},
                 {"id": "gpa", "label": "GPA", "type": "number", "required": false}]
            ]},
            {"title": "Logistics", "rows": [
                [{"id": "shirt", "label": "Shirt", "type": "single_choice", "required": false,
                  "options": [{"id": "s", "label": "S"}, {"id": "m", "label": "M"}]},
                 {"id": "diet", "label": "Diet", "type": "multi_choice", "required": false,
                  "options": [{"id": "vegan", "label": "Vegan"}, {"id": "halal", "label": "Halal"}]}],
                [{"id": "school", "label": "School", "type": "dropdown", "required": false,
                  "options": [{"id": "cmu", "label": "CMU"}, {"id": "pitt", "label": "Pitt"}]}],
                [{"id": "conduct", "label": "Code of conduct", "type": "checkbox", "required": true}],
                [{"id": "resume", "label": "Resume", "type": "file", "required": false}]
            ]}
        ]}))
        .unwrap_or_else(|errors| panic!("{errors:?}"))
    }

    /// A form with one section holding `rows`.
    fn rows(rows: Value) -> Value {
        json!({"sections": [{"title": "Section", "rows": rows}]})
    }

    fn answers(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    fn keys(errors: BTreeMap<String, String>) -> Vec<String> {
        errors.into_keys().collect()
    }

    #[test]
    fn empty_objects_are_forms_without_sections() {
        let form = Form::parse(&json!({})).unwrap_or_else(|errors| panic!("{errors:?}"));
        assert!(form.sections.is_empty());
        assert!(form.check(&Map::new(), &Map::new(), true).is_empty());
    }

    #[test]
    fn display_text_does_not_accept_answers() {
        let form = Form::parse(&rows(json!([
            [{"id": "intro", "label": "Read this first.", "type": "display_text", "required": false}]
        ])))
        .unwrap();
        let no_answers = Map::new();
        assert!(form.check(&no_answers, &no_answers, true).is_empty());

        let answers = Map::from_iter([("intro".into(), json!("unexpected"))]);
        assert!(
            form.check(&answers, &no_answers, false)
                .contains_key("intro")
        );

        let errors = Form::parse(&rows(json!([
            [{"id": "intro", "label": "Read this first.", "type": "display_text", "required": true}]
        ])))
        .err()
        .unwrap();
        assert!(errors.contains_key("sections[0].rows[0][0].required"));

        let mixed_row = Form::parse(&rows(json!([[
            {"id": "intro", "label": "Read this first.", "type": "display_text", "required": false},
            {"id": "name", "label": "Name", "type": "text", "required": false}
        ]])))
        .err()
        .unwrap();
        assert!(mixed_row.contains_key("sections[0].rows[0]"));
    }

    #[test]
    fn sections_may_be_empty() {
        let form = Form::parse(&json!({"sections": [{"title": "Later", "rows": []}]}))
            .unwrap_or_else(|errors| panic!("{errors:?}"));
        assert_eq!(form.sections.len(), 1);
    }

    #[test]
    fn malformed_forms_are_rejected_with_field_paths() {
        for (form, expected) in [
            (
                rows(json!([[{"id": "a", "label": "A", "type": "essay", "required": true}]])),
                vec![""],
            ),
            (
                rows(json!([[{"id": "a", "label": "A", "type": "text"}]])),
                vec![""],
            ),
            (json!({"fields": []}), vec![""]),
            (json!({"title": "Form", "sections": []}), vec![""]),
            (json!({"sections": "school"}), vec![""]),
            (json!({"sections": [{"rows": []}]}), vec![""]),
            (
                json!({"sections": [{"title": "S", "rows": [{"id": "a", "label": "A", "type": "text", "required": true}]}]}),
                vec![""],
            ),
            (json!([]), vec![""]),
            (json!(null), vec![""]),
            (
                json!({"sections": [{"title": " ", "description": "x".repeat(256), "rows": []}]}),
                vec!["sections[0].description", "sections[0].title"],
            ),
            (
                rows(json!([[{"id": "a", "label": "A", "type": "text", "required": true}], []])),
                vec!["sections[0].rows[1]"],
            ),
            (
                json!({"sections": [
                    {"title": "One", "rows": [[{"id": "a", "label": "A", "type": "text", "required": true}]]},
                    {"title": "Two", "rows": [[
                        {"id": "b", "label": "B", "type": "text", "required": true},
                        {"id": "a", "label": "C", "type": "text", "required": true}
                    ]]}
                ]}),
                vec!["sections[1].rows[0][1].id"],
            ),
            (
                rows(json!([[{"id": "School", "label": " ", "type": "text", "required": true}]])),
                vec!["sections[0].rows[0][0].id", "sections[0].rows[0][0].label"],
            ),
            (
                rows(
                    json!([[{"id": "a", "label": "A", "type": "single_choice", "required": true}]]),
                ),
                vec!["sections[0].rows[0][0].options"],
            ),
            (
                rows(
                    json!([[{"id": "a", "label": "A", "type": "text", "required": true,
                    "options": [{"id": "x", "label": "X"}]}]]),
                ),
                vec!["sections[0].rows[0][0].options"],
            ),
            (
                rows(
                    json!([[], [{"id": "a", "label": "A", "type": "multi_choice", "required": true,
                    "options": [{"id": "x", "label": "X"}, {"id": "x", "label": ""}]}]]),
                ),
                vec![
                    "sections[0].rows[0]",
                    "sections[0].rows[1][0].options[1].id",
                    "sections[0].rows[1][0].options[1].label",
                ],
            ),
        ] {
            let errors = Form::parse(&form)
                .err()
                .unwrap_or_else(|| panic!("accepted {form}"));
            assert_eq!(keys(errors), expected, "{form}");
        }
    }

    #[test]
    fn conditional_rules_reference_an_earlier_option_or_checkbox() {
        let source = json!({"id": "school", "label": "School", "type": "single_choice",
            "required": true, "options": [{"id": "cmu", "label": "CMU"}]});
        let mut dependent = json!({"id": "college", "label": "College", "type": "text",
            "required": true, "show_when": {"field_id": "school", "value": "cmu"}});
        assert!(Form::parse(&rows(json!([[source], [dependent]]))).is_ok());
        let mut dropdown = source.clone();
        dropdown["type"] = json!("dropdown");
        let mut inline = dependent.clone();
        inline["show_when"]["inline"] = json!(true);
        let form = Form::parse(&rows(json!([[dropdown], [inline]])))
            .unwrap_or_else(|errors| panic!("{errors:?}"));
        let saved = answers(json!({"school": "cmu", "college": "Engineering"}));
        assert!(form.check(&saved, &saved, true).is_empty());
        assert_eq!(form.submission_answers(&saved), saved);
        for rows_value in [
            json!([[dependent], [source]]),
            json!([[source], [{
                "id": "college", "label": "College", "type": "text", "required": true,
                "show_when": {"field_id": "school", "value": "deleted_option"}
            }]]),
        ] {
            let errors = Form::parse(&rows(rows_value)).err().unwrap();
            assert!(errors.keys().any(|key| key.ends_with(".show_when")));
        }

        dependent["show_when"]["field_id"] = json!("college");
        assert!(Form::parse(&rows(json!([[source, dependent]]))).is_err());
    }

    #[test]
    fn only_visible_answers_are_required_and_submitted() {
        let form = Form::parse(&rows(json!([
            [{"id": "travel", "label": "Travel support", "type": "checkbox", "required": false}],
            [{"id": "transport", "label": "Transport", "type": "multi_choice", "required": true,
                "options": [{"id": "train", "label": "Train"}],
                "show_when": {"field_id": "travel", "value": true}}],
            [{"id": "station", "label": "Station", "type": "text", "required": true,
                "show_when": {"field_id": "transport", "value": "train"}}],
            [{"id": "local", "label": "Local address", "type": "text", "required": true,
                "show_when": {"field_id": "travel", "value": false}}]
        ])))
        .unwrap_or_else(|errors| panic!("{errors:?}"));

        let draft = answers(json!({"transport": ["train"], "station": "Penn Station"}));
        assert!(form.check(&draft, &Map::new(), false).is_empty());
        assert_eq!(keys(form.check(&draft, &draft, true)), ["local"]);
        assert!(form.submission_answers(&draft).is_empty());

        let travelling =
            answers(json!({"travel": true, "transport": ["train"], "local": "Old address"}));
        assert_eq!(keys(form.check(&travelling, &draft, true)), ["station"]);
        assert_eq!(
            form.submission_answers(&travelling),
            answers(json!({"travel": true, "transport": ["train"]}))
        );
    }

    #[test]
    fn short_text_answers_can_show_later_questions() {
        let rules = |value: Value, inline: bool| {
            rows(json!([
                [{"id": "school", "label": "School", "type": "text", "required": true}],
                [{"id": "college", "label": "College", "type": "text", "required": true,
                    "show_when": {"field_id": "school", "value": value, "inline": inline}}]
            ]))
        };
        assert!(Form::parse(&rules(json!(" "), false)).is_err());
        assert!(Form::parse(&rules(json!("Carnegie\nMellon"), false)).is_err());
        assert!(Form::parse(&rules(json!(true), false)).is_err());
        let errors = Form::parse(&rules(json!("Carnegie Mellon University"), true))
            .err()
            .unwrap_or_default();
        assert_eq!(keys(errors), ["sections[0].rows[1][0].show_when.inline"]);

        let form = Form::parse(&rules(json!("Carnegie Mellon University"), false))
            .unwrap_or_else(|errors| panic!("{errors:?}"));
        let typed = answers(json!({"school": "  carnegie mellon university "}));
        assert_eq!(keys(form.check(&typed, &Map::new(), true)), ["college"]);
        let elsewhere = answers(json!({"school": "University of Pittsburgh", "college": "SCS"}));
        assert_eq!(
            form.submission_answers(&elsewhere),
            answers(json!({"school": "University of Pittsburgh"}))
        );
    }

    #[test]
    fn file_questions_need_upload_rules() {
        let form = form();
        let rules: FileFields = serde_json::from_value(json!({"resume": {}, "bio": {}})).unwrap();
        assert_eq!(
            keys(form.check_file_questions(&rules)),
            ["sections[0].rows[1][0].type"]
        );
        let rules: FileFields = serde_json::from_value(json!({})).unwrap();
        assert_eq!(
            keys(form.check_file_questions(&rules)),
            ["sections[1].rows[3][0].type"]
        );
    }

    #[test]
    fn drafts_accept_partial_answers_of_the_right_type() {
        let form = form();
        assert!(form.check(&Map::new(), &Map::new(), false).is_empty());
        assert!(
            form.check(
                &answers(json!({"name": "", "year": null, "diet": []})),
                &Map::new(),
                false
            )
            .is_empty(),
            "blank answers are unanswered, not wrong"
        );
        let all = answers(json!({
            "name": "Ada", "bio": "Line one\nLine two", "email": "ada@example.com",
            "site": "https://example.com/ada", "year": 0, "gpa": 3.5, "shirt": "m", "school": "cmu", "diet": ["vegan", "halal"],
            "conduct": false, "resume": Uuid::new_v4().to_string()
        }));
        assert!(form.check(&all, &Map::new(), false).is_empty());
    }

    #[test]
    fn submissions_require_required_answers() {
        let form = form();
        assert_eq!(
            keys(form.check(&Map::new(), &Map::new(), true)),
            ["conduct", "name", "year"]
        );
        let complete = answers(json!({"name": "Ada", "year": 0, "conduct": true}));
        assert!(
            form.check(&complete, &Map::new(), true).is_empty(),
            "zero is an answer"
        );
        let unchecked = answers(json!({"name": "Ada", "year": 2027, "conduct": false}));
        assert_eq!(keys(form.check(&unchecked, &Map::new(), true)), ["conduct"]);
    }

    #[test]
    fn wrong_answers_are_reported_by_field() {
        let form = form();
        for (answer, field) in [
            (json!({"name": 7}), "name"),
            (json!({"name": "two\nlines"}), "name"),
            (json!({"name": "x".repeat(256)}), "name"),
            (json!({"bio": "x".repeat(10_001)}), "bio"),
            (json!({"email": "ada"}), "email"),
            (json!({"email": "ada@example"}), "email"),
            (json!({"email": "a da@example.com"}), "email"),
            (json!({"site": "example.com"}), "site"),
            (json!({"site": "ftp://example.com"}), "site"),
            (json!({"year": "2027"}), "year"),
            (json!({"year": 2027.5}), "year"),
            (json!({"gpa": "3.5"}), "gpa"),
            (json!({"shirt": "xl"}), "shirt"),
            (json!({"shirt": ["s"]}), "shirt"),
            (json!({"school": "mit"}), "school"),
            (json!({"diet": ["vegan", "vegan"]}), "diet"),
            (json!({"diet": ["keto"]}), "diet"),
            (json!({"diet": "vegan"}), "diet"),
            (json!({"conduct": "yes"}), "conduct"),
            (json!({"resume": "resume.pdf"}), "resume"),
            (json!({"github": "ada"}), "github"),
        ] {
            assert_eq!(
                keys(form.check(&answers(answer.clone()), &Map::new(), false)),
                [field],
                "{answer}"
            );
        }
    }

    #[test]
    fn unchanged_answers_to_removed_questions_are_kept() {
        let form = form();
        let stored = answers(json!({"github": "ada"}));
        let kept = answers(json!({"github": "ada", "name": "Ada", "year": 1, "conduct": true}));
        assert!(form.check(&kept, &stored, false).is_empty());
        assert!(form.check(&kept, &stored, true).is_empty());
        let changed = answers(json!({"github": "ada-l"}));
        assert_eq!(keys(form.check(&changed, &stored, false)), ["github"]);
    }

    #[test]
    fn drafts_keep_unchanged_answers_to_edited_questions() {
        let form = form();
        let stored = answers(json!({"shirt": "xl"}));
        assert!(
            form.check(&stored, &stored, false).is_empty(),
            "a removed option does not block saving other answers"
        );
        let submitted = answers(json!({"shirt": "xl", "name": "Ada", "year": 1, "conduct": true}));
        assert_eq!(keys(form.check(&submitted, &stored, true)), ["shirt"]);
        let changed = answers(json!({"shirt": "xxl"}));
        assert_eq!(keys(form.check(&changed, &stored, false)), ["shirt"]);
    }

    #[test]
    fn identity_links_need_a_matching_question_type() {
        let parse = |kind: &str, identity: &str| {
            Form::parse(&json!({"sections": [{"title": "About you", "rows": [[
                {"id": "answer", "label": "Answer", "type": kind, "required": false,
                 "identity": identity}
            ]]}]}))
        };
        assert!(parse("text", "given_name").is_ok());
        assert!(parse("text", "school").is_ok());
        assert!(parse("email", "email").is_ok());
        let errors = parse("text", "email").err().unwrap_or_default();
        assert_eq!(keys(errors), ["sections[0].rows[0][0].identity"]);
        assert!(parse("long_text", "family_name").is_err());
    }
}

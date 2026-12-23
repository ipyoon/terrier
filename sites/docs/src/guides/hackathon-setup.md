# Hackathon setup API

Instance admins can create hackathons. The creator receives the hackathon admin capability and can edit its settings. Get your session and CSRF token from [Authentication](authentication.md).

## Create a hackathon

Choose a unique lowercase slug. Send dates as RFC 3339 timestamps. `application_schema` is the application form; see [Application form format](#application-form-format).

```http
POST /api/hackathons
Content-Type: application/json
x-csrf-token: <csrf-token>

{
  "slug": "spring-hacks",
  "settings": {
    "name": "Spring Hacks",
    "description": "A weekend hackathon",
    "location": "Campus",
    "contact_email": "events@example.com",
    "max_team_size": 4,
    "max_participants": 120,
    "application_deadline": "2027-01-01T00:00:00Z",
    "team_formation_deadline": "2027-01-02T00:00:00Z",
    "submission_deadline": "2027-01-03T00:00:00Z",
    "application_schema": {"sections": []}
  }
}
```

On 201, save the returned slug and version. On 409, pick a different slug.

### Travel requests

In **Settings**, under **Travel funding**, enable **Allow managers to record new travel requests**. Choose **Use recorded travel requests only** for requests managers confirm in application review. To detect requests from submitted answers, choose an existing checkbox or choice question under **Travel request question**. For a choice question, select one or more answers that request funding.

The API uses `settings.allow_travel_requests`, `settings.travel_request_question` and `settings.travel_request_options`. Send an empty question ID for recorded-only mode. For choice questions, send the selected option IDs. If the configured question or all configured options are removed from the form, Terrier uses recorded requests only.

New hackathons default to travel requests disabled. Switching modes affects future decision releases and preserves existing requests, decisions and queued emails. Turning off travel requests prevents new requests and preserves existing reimbursement records.

### File fields

`file_fields` sets which files applicants can upload. Each key is the application answer that will hold the file ID. If you omit `file_fields`, the hackathon accepts a `resume` PDF up to 5 MB:

```json
"file_fields": {
  "resume": {"types": ["application/pdf"], "max_bytes": 5242880},
  "portfolio": {"types": ["*/*"], "max_bytes": 20971520}
}
```

- `types` lists accepted MIME types. A field without `types` accepts PDFs only. Use `["*/*"]` to accept any file.
- `max_bytes` is the largest accepted file, up to 25 MB. The default is 5 MB.
- Keys use lowercase letters, numbers and underscores.

Types are checked against file contents, so list only types that have a recognizable format, such as `application/pdf` or `image/png`. Plain text and similar formats need `*/*`.

The organizer screens require organizer access for the selected hackathon, including the standalone form preview. The new-hackathon screen requires an instance admin account. Signed-in users without the required access see the shared [Access denied page](frontend.md#route-errors).

### Confirmation deadline

Accepted applicants confirm their attendance by a deadline. Set at most one of these, or neither for no deadline:

- `confirmation_deadline`: a fixed date for everyone, no earlier than `application_deadline`.
- `confirmation_window_days`: acceptances expire at the end of the calendar day that many days after release, in the hackathon time zone. Choose 1 to 365 days. The default time zone is `America/New_York`.

Accepting an applicant copies the fixed date, or acceptance time plus the window, into that application's `confirmation_deadline`. Changing the setting later does not move deadlines already given. Accepting fails with 409 once a fixed date has passed. The application page disables Accept after that date.

## Read or change settings

Anyone can read an active hackathon at `GET /api/hackathons/{slug}`. Use its `settings` to populate the editor. To save, send `PATCH /api/hackathons/{slug}` with the latest `version`, the full edited `settings` object, and the `x-csrf-token` header.

On 200, keep the returned version for the next edit. On 409 with code `stale_revision`, the settings changed since your version: reload them before applying your edits again. For other 409 errors, show the message. Show field errors from 422 next to the relevant inputs.

To deactivate the hackathon, send `{"version": 1, "is_active": false}` with the current version and CSRF token. Public reads return 404 after deactivation.

## Application form format

`application_schema` holds an ordered `sections` list. Each section has a title, an optional short description, and `rows` of questions. Each row is a list of one or more questions that will appear side by side in the application form. Applicants answer with an object keyed by each question's `id`.

```json
{
  "sections": [
    {
      "title": "Personal information",
      "description": "Tell us a little about yourself",
      "rows": [
        [
          {"id": "first_name", "label": "First name", "type": "text", "required": true},
          {"id": "last_name", "label": "Last name", "type": "text", "required": true}
        ],
        [{"id": "school", "label": "School", "type": "text", "required": true}]
      ]
    },
    {
      "title": "Logistics",
      "rows": [
        [{"id": "shirt", "label": "Shirt size", "type": "single_choice", "required": false,
          "options": [{"id": "s", "label": "Small"}, {"id": "m", "label": "Medium"}]}],
        [{"id": "conduct", "label": "I agree to the code of conduct", "type": "checkbox", "required": true}]
      ]
    }
  ]
}
```

| Section property | Rule |
| -- | -- |
| `title` | 1 to 255 characters |
| `description` | Optional, up to 255 characters |
| `rows` | A list of rows. Each row is a list of at least one question. |

| Question property | Rule |
| -- | -- |
| `id` | Up to 64 lowercase letters, digits and underscores, starting with a letter; unique in the form. Keep it when renaming or reordering a question, because answers are stored under it |
| `label` | The question prompt or text block, 1 to 10,000 characters. Supports formatting and lists. |
| `type` | One of the types below |
| `required` | `true` or `false`. Drafts may leave required questions blank; submitting may not |
| `show_when` | Optional rule with `field_id` and `value`. The referenced question must appear earlier in the form. |
| `identity` | Optional sign-in value that fills the answer: `given_name`, `family_name` or `school` on a `text` question, or `email` on an `email` question |
| `options` | Only for `single_choice`, `dropdown` and `multi_choice`: at least one `{id, label}`, with unique IDs following the `id` rule |

| `type` | Answer |
| -- | -- |
| `text` | One line, up to 255 characters |
| `long_text` | Up to 10,000 characters. Optional `max_words` and `max_characters` apply tighter limits. |
| `email` | An email address |
| `phone` | A valid international phone number including its country code |
| `date` | A calendar date in `YYYY-MM-DD` format |
| `location` | A city or region. Configure `location.suggestions` for autocomplete and `location.multiple` to collect a list. |
| `url` | A link starting with `http://` or `https://`. Optional `link_rules` accepts `https_required` and a `hostnames` list. In the form editor, separate domains with commas. Existing `hostname` rules still work. |
| `number` | Any number, including decimals |
| `integer` | A whole number |
| `single_choice` | One option `id` |
| `dropdown` | One option `id`, picked from a dropdown list, such as a list of universities |
| `multi_choice` | A list of distinct option `id`s |
| `checkbox` | `true` or `false`. A required checkbox must be checked |
| `file` | The attachment ID returned by the upload route |

Questions and text blocks share the same editor. Use **Visual** for the formatting toolbar or **Markdown** to edit the source. You can also paste Markdown into the visual editor. Supported formatting includes headings, emphasis, strikethrough, links, lists, quotes, and code.

In the form editor, open the question you want to show conditionally. Under **Show only when**, choose an earlier question and an answer. For example, set College to show only when School is Carnegie Mellon University (`"show_when": {"field_id": "school", "value": "cmu"}`). The rule matches the option ID for a single-choice question, a selected option ID for a multiple-choice question, or `true` or `false` for a checkbox. An unanswered checkbox counts as unchecked. For a short text question, type the answer to match in **Answer is**, such as Carnegie Mellon University. Matching ignores capitalization and spaces at either end. Changing a choice question to short text turns rules on its options into rules on the option text. Choose **Always show** to remove the rule.

Use **Add Other with text input** to add an Other choice and a required text input that appears beside Other when that choice is selected. For an existing short-text follow-up in the same section, use **Show text box beside the selected option**. Ordinary visibility rules keep the follow-up in its own row. Try both paths in the live preview. When a question is hidden, its answer stays in the applicant's draft and reappears if the question becomes visible again. A submission requires answers only to visible required questions and excludes hidden answers.

To fill a question from the applicant's sign-in, choose a value in the Fill from sign-in menu. Short text questions can use first name, last name or school, and email questions can use email. When the applicant's account has that value, the question shows it with the note "From your sign-in" and cannot be changed; the server saves the account's value no matter what is sent. Every account has a name and email. Only university sign-in provides a school, so applicants who signed in with Google answer a school question themselves. Values update each time the applicant signs in.

Each `file` question needs upload rules under the same key in `file_fields`, and a `file_fields` key used by a question must be a `file` question. The default `resume` rules match a file question with the ID `resume`.

Applicants can withdraw an application that is under review. A withdrawn application keeps its submission and history for application managers. Applicants cannot edit or resubmit it.

You can change the form after people start applying. Applicants keep their answers to removed questions, and an answer that no longer fits an edited question must be fixed before the applicant can submit again.

A form that breaks these rules is rejected with 422. Each error key points at the problem, such as `settings.application_schema.sections[0].rows[1][0].id` for the first question in the second row of the first section. An empty object `{}` is a form with no sections.

See [API errors](../reference/api-errors.md) and [Frontend development](frontend.md) for client integration.

## Change organizer capabilities

Hackathon admins can update an active organizer through `PATCH /api/hackathons/{slug}/organizers/{user_id}` with the session's `x-csrf-token`. Send `{"capabilities":["application_management"]}` to set the organizer's capabilities to application management only. Include every capability they should keep. An empty list leaves the account active as a regular organizer. Admins can update their own capabilities. Removing their own hackathon admin capability means another hackathon admin must grant it again.

## Organizer screens

| Page | Purpose |
| -- | -- |
| `/organizer/hackathons/new` | Create a hackathon. Only global admins can create. |
| `/organizer/hackathons/[slug]/settings` | Edit name, description, location, contact email, bug report form URL, limits, deadlines, and the attendance confirmation deadline. |
| `/organizer/hackathons/[slug]/form` | Build the application form, with a live preview of what applicants see. |
| `/organizer/hackathons/[slug]/applications` | List submitted applications, sort and filter them, add answer columns, and export the table as a CSV, or as a ZIP file with uploaded files when it shows a file column. Select an applicant to review and decide their application in a pop-up, or tick several to record or release decisions together. Ticked applicants stay ticked when a search or filter hides them, and bulk actions include them. |
| `/organizer/hackathons/[slug]/applications/[user_id]` | Read one application's answers and files, and accept, waitlist or reject it. |

The new and settings pages share `HackathonSettingsForm`, which checks the same rules as the server before sending: text fields use 1 to 255 characters, the team size fits within the participant limit, and deadlines are in order. Deadlines are entered and shown in the browser's time zone, which the form displays.

Applicants can use **Contact us** on the application page and before signing in. This link uses the hackathon's contact email. Set **Bug report form URL** to an HTTPS feedback form to show a **Report a problem** link on the application and its sign-in screen. Clear the field to remove the link. Only hackathon admins can change this setting.

Saving sends every settings field with the `version` the page loaded. The form passes `application_schema` through unchanged so it never overwrites the form editor's work. New hackathons start with `{"sections": []}`.

| Response | What the page does |
| -- | -- |
| 200 | Shows "Saved." and reloads the form with the new version. |
| 409 | Shows the server's message and a Reload button. This covers both a stale version and a team size smaller than an existing team. Reloading discards unsaved edits. |
| 422 | Shows each field error under its input. |
| 403 | Shows a permission message. |

Deactivating sends only `version` and `is_active: false`, asks for confirmation first, and returns to the home page. The API cannot reactivate a hackathon, so this cannot be undone from the UI.

In the form editor, select **Add section** and give the section a title. Select **Add question** to start a new row. Select an existing question to edit its settings. To put another question on the same row, open that row's options and select **Add side-by-side question**. Row options also let you move a whole row, including into a neighboring section.

To move a question with a mouse, drag its six-dot grip. A horizontal line marks a new row, and a vertical line marks a position beside another question. With a keyboard or touch screen, select the grip, choose a section and position, then select **Move question**. Select the same grip again or press Escape to exit move mode.

**Preview form** opens the applicant view and follows your unsaved changes. Select **Save form** to save the new layout.

Use **Add text** inside a section to give applicants instructions between questions. The text editor supports bold, italics, bulleted lists, and links. Question prompts support bold and italics. Use the grip to move the text to another row or section.

Under **Deadlines**, turn off **Allow edits after submission** to lock submitted answers and attachments. Applicants can still edit drafts before their first submission, withdraw while under review, and respond to offers. New and existing hackathons allow edits by default. While edits are allowed, turn on **Lock edits when a decision is recorded** to lock answers and attachments as soon as you record a decision, even before you release it. The application deadline still closes edits for everyone.

# Applications

Applications are scoped to a hackathon and addressed by the applicant's Terrier user ID. Applicants save drafts and submit them with one route. Organizers read and list applications, limited by their capabilities. Confirmed attendees can browse a participant directory. See the [policy reference](../reference/policies.md) for the exact rules.

## Apply in the browser

Applicants open `/hackathons/<slug>/apply/`, for example `/hackathons/tartanhacks/apply/`. The page asks them to sign in if needed and returns them to the form afterwards. It then:

- shows the hackathon's form one section at a time and restores any saved draft. A list beside the form shows each section and the current one; applicants move with **Back** and **Next** or jump to any section, and can move on with questions still blank
- saves answers automatically shortly after each change, showing "Saving...", "All changes saved", or "Not saved" with a **Try again** button; answers stay on the page when a save fails
- uploads a file as soon as it is chosen, after checking it against the question's accepted types and size, and shows the attached file's name as a download link
- ends with a review step that lists every section with an **Edit** button, and submits from there with **Submit application**, or **Submit changes** once submitted. If some answers need attention, the page opens the first section with a problem, marks each such section in the list, and shows each problem beside its question until that answer changes
- shows the status: not started, draft, under review, accepted (with the attendance confirmation deadline), waitlisted or not accepted. A decision appears only after organizers [release it](#release-decisions). Applicants keep seeing the last released decision while a change is preliminary
- becomes read-only once a decision is released or the deadline passes, showing every section with the submitted answers that reviewers see

When the page reloads saved answers, it also reloads the form and deadline, so questions or deadlines that organizers changed meanwhile appear without losing typed answers.

If the application is open in two tabs, each tab keeps the other's saved changes. When both changed the same question, the tab saving later keeps its own answer and says so. Switching back to a tab loads changes saved elsewhere.

If the applicant is signed out while editing, the page keeps their answers in the browser tab and restores them after they sign in again. Answers to questions that organizers later remove are kept but not shown. If the applicant changes an answer to a question that was removed after the page loaded, the page loads the updated form, keeps the saved answer, and says that the question was removed.

## Save or submit your application

Get your ID and CSRF token from `GET /api/auth/status`, then send your answers as a JSON object:

```ts
const { data, error } = await api.PUT("/api/hackathons/{slug}/applications/{user_id}", {
  params: { path: { slug: "tartanhacks", user_id: userId } },
  body: { data: answers, submit: false, version: application?.version },
  headers: { "x-csrf-token": csrfToken },
});
```

- `submit: false` saves `data` as your working copy (`draft_data`). The submitted revision is unchanged.
- `submit: true` makes `data` the submitted revision and sets `status` to `pending`.
- `version` is the `version` of the application your answers are based on. Omit it for the first save. Every change, including a file upload, increases the version, so send the one from your latest response.
- Repeating a save that changes nothing succeeds with any version and does not create another revision, so a retry after a lost response is safe.

Answers are checked against the hackathon's [application form](hackathon-setup.md#application-form-format), read from `settings.application_schema` of `GET /api/hackathons/{slug}`. Every answer must match its question's type. A draft may leave questions blank; `null`, empty text and empty lists count as blank, while `false` and `0` are answers. Submitting also requires every required question. Questions with an `identity` link are saved with the applicant's sign-in value whenever their account has one, replacing whatever was sent.

Organizers can edit the form after people start applying. Keep answers to removed questions unchanged in `data`; they are saved and submitted with the rest, but a new or changed answer to a question that is not on the form is rejected. A draft may also keep an unchanged answer that no longer fits an edited question, such as a removed option, but submitting requires a valid answer.

The first save also adds you to the hackathon as a hacker. Saves are accepted until the application deadline while `status` is `null` (draft) or `pending`. Submitting changes after organizers recorded a preliminary decision returns the application to review.

| Status / code | Caller action |
| -- | -- |
| 400 / `bad_request` | Send a JSON body with only `data`, `submit` and `version`. |
| 403 / `forbidden` | Use your own user ID and include the CSRF token. Your role in this hackathon may be deactivated. |
| 404 / `not_found` | The hackathon does not exist or is inactive. |
| 409 / `conflict` | Show `message`: the deadline passed, or the application's decision was released or it was deactivated. These take priority over answer errors. |
| 409 / `stale_revision` | The application changed since the `version` you sent, for example in another tab. Read it again, reapply your changes, and save with the new version. Nothing is saved. |
| 422 / `validation_failed` | Show each message beside its question. Keys are `data.<field id>`, such as `data.school`; `fields.data` means the answers were not an object. A file answer must be an ID returned by an upload to that field. Nothing is saved. |
| 500 / `internal_error` | The hackathon's stored form is invalid. Contact the organizers. |

## Upload files

Each hackathon lists its file fields in `settings.file_fields`, for example a `resume` field that accepts PDFs up to 5 MB. Save your application once, then upload each file as multipart form data with a `file` part:

```ts
const form = new FormData();
form.append("file", resumeFile);
const response = await fetch(
  `/api/hackathons/${slug}/applications/${userId}/files?field=resume`,
  { method: "POST", body: form, headers: { "x-csrf-token": csrfToken } },
);
const file = await response.json();
```

The response has the file `id`, `filename`, `content_type`, `size` and `uploaded_at`. Put the `id` in your answers under the same field name, such as `{"resume": file.id}`, and save or submit as usual. To replace a file, upload a new one and save its ID. Files used by a submitted revision are kept, so a submitted revision always points to the file it was submitted with. Other files are deleted once they are 24 hours old unless your saved or draft answers use them, so save the ID soon after uploading.

The server checks the file's contents, not its name, against the accepted types, and rejects PDFs with scripts, forms or password protection. Uploads follow the same deadline and edit rules as saves.

| Status / code | Caller action |
| -- | -- |
| 400 / `bad_request` | Send `field` in the query and the file as `multipart/form-data`, or retry an upload that took over 20 seconds with a smaller file or faster connection. |
| 409 / `conflict` | Save the application first, or show `message`: the deadline passed, the application's decision was released or it was deactivated, or it already has 10 files not used by a submission. |
| 422 / `validation_failed` | `fields.field`: the hackathon has no such file field. `fields.file`: the file is missing, empty, too large, not an accepted type, unreadable, or a PDF with scripts, forms or password protection. |

## Download files

`GET /api/hackathons/{slug}/applications/{user_id}/files/{file_id}` returns the file as a download. Applications list their files in `files`. The applicant can download all of their uploads. Application managers and admins can download files used by a submitted revision; other files return 404. Other organizers get 403.

## Read an application

`GET /api/hackathons/{slug}/applications/{user_id}` returns one application. What you see depends on who you are:

| Caller | Sees |
| -- | -- |
| The applicant | Their application, including drafts and `draft_data` |
| Application manager or admin | Submitted applications; never drafts |
| Other organizers | Accepted applications with confirmed attendance only |

An application outside your view returns 404. `status` is `null` for a draft. Applicants see the published status. Managers see the preliminary status when there is one and receive the applicant-visible status in `published_status`. `decision_released_at` is the time of the most recent release, or `null` before the first release. `applicant` holds the applicant's account `email`, `display_name`, `given_name` and `family_name`, kept in sync with their sign-in. `files` lists uploads you may download, with `submitted` set once a submitted revision uses the file. Timestamps are RFC 3339 strings.

## List applications

Organizers list a hackathon's applications with `GET /api/hackathons/{slug}/applications`, filtered by the same visibility rules:

```ts
const { data } = await api.GET("/api/hackathons/{slug}/applications", {
  params: { path: { slug: "tartanhacks" }, query: { status: "pending" } },
});
```

The optional `status` filter narrows the list. Results are ordered by submission time. Users without organizer access in that hackathon get 403.

## Review applications in the browser

The organizer applications page loads every submitted application and sorts and filters them in the browser. Use the search box to find an applicant by name or email. Clicking a column heading sorts ascending, then descending, then back to submission order. The filter button beside **Status** shows or hides each status. **Answer columns** adds current form questions as columns. Search the list to find a question, and use **Select all** to add or remove every question the search shows. Choice answers show the label from the submitted form or the text the applicant entered beside an option, and the filter includes historical choices that appear in submissions; each added column's filter button filters by its answers (checkboxes for choices and checkboxes, a range for numbers, and contains-text for everything else) or removes the column. The page saves the columns, filters and sort in the browser's local storage per hackathon, and drops saved columns for questions no longer on the form. **Export** downloads the rows the table shows, in its order, with its answer columns.

Organizers open `/organizer/hackathons/<slug>/applications/`. Decision and export controls are available to application managers and hackathon admins. The **Decision** filter shows **Released**, **Not released**, and **Undecided**. A preliminary change is **Not released** and shows the earlier published decision in parentheses if there is one. **Attendance** shows how an accepted applicant answered their released offer: pending (no answer yet), confirmed, declined, expired (no answer by the confirmation deadline) or revoked. It is blank when there is no released acceptance, shown as **No offer** in its filter. A preliminary change keeps the released offer's attendance until the change is released. To act on several applicants at once, tick their rows, or the box in the header to select every visible row, then:

- **Accept**, **Waitlist** or **Reject** records a preliminary decision for the selected applicants. Withdrawn applicants and confirmed attendees are skipped. Applicants keep seeing their current status. Changing a released acceptance or rejection asks for a reason.
- **Release selected** shows the selected applicants their preliminary decisions.
- **Release all** shows every applicant with a preliminary decision their decision, including applicants hidden by the current filters.

Each action first asks for confirmation and says how many applicants it affects and, for a release, which decisions they will see. If an application changed in the meantime, nothing is saved; reload the list and try again.

In an application, open the PDF filename to preview the resume in a new tab or choose **Download** to save it. Decision controls are available above and below the answers.

## Record travel funding

### In the browser

Open an applicant in **Applications** and review their answers. Under **Travel funding**, confirm that the applicant requested support if this is their first decision. If you cannot find the controls, ask a hackathon admin to [enable travel requests](hackathon-setup.md#travel-requests).

Choose **Partial funding** and write the exact offer the applicant should receive. Choose **Full approval** to record a fixed amount and currency, or **Deny request** to decline funding. Select **Save travel funding** separately from the admission decision. To reverse a denial, select **Full approval** or **Partial funding** and save. Accepted applicants see the current funding decision on their application page.

Save before releasing acceptances. If decision emails are enabled, Terrier includes the saved partial offer when it queues an acceptance. Changes after release do not update a queued message or send a replacement.

### Through the API

Application managers and hackathon admins can review another applicant's travel funding at `/api/hackathons/{slug}/applications/{user_id}/travel-reimbursement`. Use the applicant's Terrier user ID. The applicant must have submitted an application. This route never returns receipts or internal decision reasons.

1. Read the submitted answers to verify that the applicant requested travel support. Keep the application's `version`.
1. Send `GET` to the travel reimbursement route. A successful response contains the saved request or `null` if none exists.
1. Send `PUT` to the same route. For a new request, [enable travel requests](hackathon-setup.md#travel-requests) first, confirm the request with `requested: true` and omit `version`. For an existing request, include its own `version` alongside `application_version`.

For example, to record a first partial offer on application revision 3, send the following body.

```json
{
  "application_version": 3,
  "requested": true,
  "status": "partial",
  "partial_message": "We can cover half your round-trip train fare."
}
```

| Decision | Fields to send with the decision |
| -- | -- |
| `partial` | A nonblank `partial_message` for the applicant's [acceptance email](#decision-emails). |
| `approved` | A nonnegative decimal string in `approved_amount` and a three-letter uppercase `currency`, such as `"125.50"` and `"USD"`. |
| `denied` | Omit the message, amount and currency. Select approval or partial funding to reverse a denial. |

A successful save returns the updated request and its new version. Switching decisions clears fields that no longer apply. Saving does not change admission or attendance, release a decision or send an email. Save funding offers before releasing acceptances.

On `409 stale_revision`, reload both the application and travel request before deciding again. Withdrawn applications and withdrawn or paid requests return `409 conflict` on save. On `422`, show the field errors and correct the decision.

## Decide an application

Application managers and admins record or reset a submitted application decision with `PATCH /api/hackathons/{slug}/applications/{user_id}/status`:

```ts
const { data, error, response } = await api.PATCH("/api/hackathons/{slug}/applications/{user_id}/status", {
  params: { path: { slug: "tartanhacks", user_id: applicantId } },
  body: { status: "accepted", version: application.version },
});
```

- `status` is `accepted`, `waitlisted`, `rejected` or `pending`. Choose **Return to pending** in application review to clear a preliminary or released decision immediately. This removes any attendance offer and cancels queued decision emails that have not started delivery.
- Recording an acceptance, waitlist or rejection leaves the published status and attendance unchanged until you [release it](#release-decisions). Recording a decision that matches the published status clears the preliminary change.
- A reason is required when proposing a change to a published acceptance or rejection. The reason is stored with the decision and in the audit log.
- `version` is the application version you decided from. If the application changed since, the request fails with 409 `stale_revision`; reload it and decide again.
- An applicant who confirmed attendance can't have their decision changed (409).
- A withdrawn application can't be decided (409).
- Sending the current status again returns the application unchanged.

| Response | Meaning |
| -- | -- |
| 200 | The updated application |
| 403 | You aren't an application manager or admin here, or you're deciding your own application |
| 404 | No submitted application for that user |
| 409 `stale_revision` | Reload and decide again |
| 409 `conflict` | Show `message`: the application was withdrawn, attendance is confirmed, or the fixed confirmation deadline has passed |
| 422 | `fields.status` or `fields.reason` explains what to fix |

To give several applicants the same decision, send `POST /api/hackathons/{slug}/applications/decisions`:

```json
{"status": "waitlisted", "applications": [{"user_id": "...", "version": 3}], "reason": null}
```

Each application follows the rules above, and `reason` applies to all of them. The response lists the decided applications. If any one can't be decided, nothing changes and a 409 `message` starts with that applicant's name. Listing an applicant twice, or none, returns 422.

## Release decisions

Releasing shows applicants their preliminary decisions. Accepted applicants get `attendance_status` `pending` and a `confirmation_deadline` from the hackathon's [confirmation deadline setting](hackathon-setup.md#confirmation-deadline), ending at the close of the calculated day in the hackathon time zone when configured as a number of days. Each release is recorded in the audit log.

- `POST /api/hackathons/{slug}/applications/release` with `{"applications": [{"user_id": "...", "version": 4}]}` releases those confirmed versions. Each must have a recorded decision. Applicants with only a published decision are left as they are.
- `POST /api/hackathons/{slug}/applications/release-all` takes the same body and releases only if it matches every preliminary decision in the hackathon.

Both return the applications they released, in `applications`.

| Response | Meaning |
| -- | -- |
| 200 | The released applications; empty when there was nothing to release |
| 403 | You aren't an application manager or admin here |
| 409 `stale_revision` | An application or the set of preliminary decisions changed. Reload and review the batch again. |
| 409 `conflict` | The fixed confirmation deadline has passed and an acceptance would be released. Nothing is released. |
| 422 | `fields.applications`: list each applicant once, and at least one |

## Respond to an acceptance

After release, the applicant can confirm or decline from the application page. The page uses `POST /api/hackathons/{slug}/applications/{user_id}/attendance` with `{"attending": true, "version": 5}` to confirm or `false` to decline. The response includes the updated application. The server checks the stored offer deadline and rejects changes to a confirmed response.

## Export applications

On the applications page, set up the table first: search, filter, sort and add answer columns. Then choose **Export** and download. The file has the applicants the table shows, in the same order, with the table's answer columns.

To collect uploaded files, such as resumes for a resume book, add the file question as a column. A file column shows each applicant's filename and can be filtered to **Uploaded** or **No file**. When the table has a file column, the download is a ZIP file. It holds the spreadsheet and one folder per file question, with each file named after the applicant, for example `resume/Ada Lovelace.pdf`. In the spreadsheet, each file cell gives the file's path in the ZIP file, or stays empty when the applicant uploaded nothing. Applicants with the same name get a number after their name.

`POST /api/hackathons/{slug}/applications/export` downloads submitted applications. Only application managers and admins may export, and each export is recorded in the audit log with the number of applicants and the columns chosen.

```json
{"fields": ["school", "resume"], "user_ids": ["<user UUID>", "<user UUID>"]}
```

The CSV always starts with name, email, status, decision (**Released**, **Not released** or **Undecided**), attendance (`pending`, `confirmed`, `declined`, `expired` once the confirmation deadline passes without an answer, `revoked`, or blank without a released acceptance) and submission time in the hackathon's time zone. `fields` adds answers to questions on the current form, in the order given. `user_ids` lists the applicants to include, in row order; without it, every submitted application is included, oldest submission first. `status` optionally limits the rows to one status. Choice answers show option labels as they read when the applicant submitted, and checkboxes show Yes or No. Cells that a spreadsheet would treat as a formula start with `'`. Unknown questions, repeated questions or applicants, applicants without a submitted application, and unknown statuses return 422.

When `fields` includes a file question, the response is `application/zip` with the CSV first, then the files. The archive streams while files are read from storage. If storage fails partway, the download stops with an error instead of finishing, so an incomplete archive is never saved as a complete one.

## Browse the participant directory

`GET /api/hackathons/{slug}/users` lists hackers who opted into the directory. Each entry has `user_id`, `display_name` and `profile`. `profile` holds only the fields named in the hackathon's `directory_fields`. Confirmed attendees and organizers of the hackathon may read it; others get 403.

See [Authentication](authentication.md), [API errors](../reference/api-errors.md), and [Frontend development](frontend.md) for shared behavior.

## Decision emails

In **Applications**, open **Decision emails** to edit the subject and message for each outcome. Use `{hackathon}` to insert the hackathon name. Terrier adds the application link and includes the saved confirmation deadline for accepted applicants when one applies.

Turn on **Email applicants when decisions are released** to queue emails for future releases. Saving preliminary decisions and editing templates do not queue messages. Each release uses the saved template at the time of release. Email delivery runs separately from decision publication.

In **Decision emails**, select **Accepted** and choose an applicant under **Preview for**. The preview combines your current template with their travel reimbursement decision. It assumes release today and covers travel only. Changing the preview selection does not send email or change who receives it.

When you release an acceptance, Terrier appends the applicant's saved partial funding messages after the template and before the confirmation deadline and application link. Each partially funded category gets its own paragraph, ordered by category key. Include the expense and the offer in each message, such as "We can cover half your train fare."

An acceptance email also includes a travel denial or the approved amount and currency for full travel funding. Funding messages appear only in acceptances. Each email uses the funding decision saved when the acceptance was released.

Production uses the SMTP settings supplied by Governance. To capture messages on a local test instance instead, set `DECISION_EMAIL_CAPTURE_DIR` to an existing private directory and omit the SMTP configuration. The server writes an EML file for each delivery. Use a disposable database and synthetic applicants for previews.

### Automatic travel funding decisions

When decision emails are enabled, releasing an acceptance denies any pending travel request without an approved or partial offer. The applicant's application page shows the denial. With **Use recorded travel requests only**, the acceptance email also tells applicants with an undecided recorded request that they will not receive travel reimbursement. With a form question selected, the acceptance email omits that automatic message. Explicit denials appear in acceptance emails in both modes.

To recognize travel requests directly from submitted answers, add a checkbox or choice question to the application form. Enable travel requests in hackathon settings and select that field under **Travel request question**. For a choice question, select the options that count as a request. Any selected matching option counts. Existing request records are also recognized.

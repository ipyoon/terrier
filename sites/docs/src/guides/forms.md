# Other forms

A hackathon has one [application form](hackathon-setup.md#application-form-format), and organizers can add as many other forms as they need, such as a travel form for accepted applicants or an availability form for judges. Every form uses the same form editor, saving and file upload rules as the application.

## Create a form

Application managers and hackathon admins open `/organizer/hackathons/<slug>/forms/` and select **New form**.

| Setting | Meaning |
| -- | -- |
| Title | The name people see. |
| Slug | The end of the form's link, such as `travel` in `/hackathons/tartanhacks/forms/travel/`. It can't change after you create the form. |
| Description | Optional text shown with the form. |
| Who can fill it in | One or more groups of people. See the table below. |
| Type | **Information only** collects answers. **Accept, waitlist or reject** lets you decide each response, as with applications. The type can't change once someone saves a response. |
| Allow edits after submission | Whether people can change a submitted response while the form is open. |
| Lock edits when a decision is recorded | For forms with decisions, stops edits as soon as you record a decision, even before you release it. |
| Opens, Closes | Optional times. Without them, the form is open as soon as you save it and stays open. |

| Group | Who is in it |
| -- | -- |
| Applicants | Hackers who submitted the application and did not withdraw it |
| Accepted applicants | Applicants whose acceptance you released. A preliminary acceptance does not count. |
| Confirmed attendees | Accepted applicants who confirmed attendance |
| Judges, Sponsors, Organizers | People with that role in the hackathon |

Someone who signed in but never applied is in none of these groups, because signing in does not give them a role in the hackathon.

After you create the form, add its questions and select **Save form**. You can edit the form later. People keep their answers to removed questions, as they do on the application. A form that someone has saved a response to can't be deleted; set a closing time instead.

## Review responses

Select **Responses** beside a form to list, filter and export its submitted responses. For a form with decisions, the page also has the controls to accept, waitlist or reject responses and to release decisions, as described in [Review applications in the browser](applications.md#review-applications-in-the-browser).

Decisions on another form don't change anyone's application or attendance, and Terrier doesn't send decision emails for them.

## Fill in a form

`/hackathons/<slug>/forms/` lists the forms for the signed-in person, with the application first for people who can apply. Each entry shows whether the form is not started, a draft, submitted, decided or closed. A form appears once it opens. Forms that someone already responded to stay on their list, even if they leave the form's group; they can read their response but no longer change it.

Each form opens at `/hackathons/<slug>/forms/<form>/` and works like the [application page](applications.md#apply-in-the-browser). People can withdraw a response only from a form with decisions, while it is under review.

## Use the API

`GET /api/hackathons/{slug}/forms` returns the forms the caller may see. `invited` says whether the caller is in the form's audience, and `response` has the caller's `status` and `submitted_at` once they save one. People who may edit forms get every form and `can_edit: true`.

To change the forms, send the whole list as `forms` to `PATCH /api/hackathons/{slug}` with the `version` from that response and the `x-csrf-token` header. Forms left out of the list are deleted.

```json
{
  "version": 4,
  "forms": [
    {
      "slug": "travel",
      "title": "Travel reimbursement",
      "kind": "decision",
      "audience": ["accepted", "attendees"],
      "closes_at": "2027-01-15T04:59:00Z",
      "form_schema": {"sections": []}
    }
  ]
}
```

`kind` is `information` or `decision`. `audience` takes `applicants`, `accepted`, `attendees`, `judges`, `sponsors` and `organizers`. `form_schema` and `file_fields` follow the [application form format](hackathon-setup.md#application-form-format).

| Status / code | Meaning |
| -- | -- |
| 403 / `forbidden` | Only application managers and hackathon admins can change forms. |
| 409 / `stale_revision` | The hackathon changed since your version. Read the forms again and reapply your edits. |
| 409 / `conflict` | Show `message`: the change would delete a form that has responses, or change its type. |
| 422 / `validation_failed` | Keys name the form by its position, such as `forms[0].slug` or `forms[0].form_schema.sections[0].title`. |

Responses use the [application routes](applications.md) with `?form=<slug>`, for example `PUT /api/hackathons/{slug}/applications/{user_id}?form=travel`. This covers saving, reading, listing, exporting, files, withdrawing, deciding and releasing. Without `form`, these routes act on the application. Saving requires a role in the hackathon and returns 403 to people outside the form's audience. Deciding, releasing or withdrawing a response to an information form returns 409.

<script lang="ts">
  import { untrack } from "svelte";
  import { toLocalInput, fromLocalInput, browserTimeZone } from "$lib/datetime";
  import { formFields } from "$lib/forms/form";
  import type { components } from "$lib/api/schema";

  type Settings = components["schemas"]["Settings"];

  let { mode, initial, onSubmit }: {
    mode: "create" | "edit";
    initial: Settings;
    // returns field errors keyed like "name", or null on success
    onSubmit: (settings: Settings, slug: string) => Promise<Record<string, string> | null>;
  } = $props();

  let slug = $state("");
  const travelQuestions = $derived(formFields(initial.application_schema).filter(
    (field) => field.type === "checkbox" || ((field.type === "single_choice" ||
      field.type === "dropdown" || field.type === "multi_choice") && (field.options?.length ?? 0) > 0),
  ));

  // Copy the starting values once; the edit page remounts this form via {#key} after saves/reloads.
  let form = $state(untrack(() => ({
    ...initial,
    time_zone: initial.time_zone ?? "America/New_York",
    allow_travel_requests: initial.allow_travel_requests ?? false,
    travel_request_question: travelQuestions.find((field) => field.id === initial.travel_request_question)?.id ?? "",
    travel_request_options: initial.travel_request_options ?? [],
    allow_application_edits: initial.allow_application_edits ?? true,
    lock_application_edits_on_decision: initial.lock_application_edits_on_decision ?? false,
    bug_report_url: initial.bug_report_url ?? "",
    application_deadline: toLocalInput(initial.application_deadline),
    team_formation_deadline: toLocalInput(initial.team_formation_deadline),
    submission_deadline: toLocalInput(initial.submission_deadline),
  })));

  // Accepting an applicant sets their confirmation deadline from whichever option is chosen.
  let confirmation = $state<"none" | "fixed" | "window">(
    untrack(() => (initial.confirmation_deadline ? "fixed" : initial.confirmation_window_days ? "window" : "none")),
  );
  let confirmationDate = $state(untrack(() => toLocalInput(initial.confirmation_deadline ?? "")));
  let confirmationDays = $state(untrack(() => initial.confirmation_window_days ?? 7));

  const travelQuestion = $derived(travelQuestions.find((field) => field.id === form.travel_request_question));

  let errors = $state<Record<string, string>>({});
  let saving = $state(false);

  function validate() {
    const e: Record<string, string> = {};

    for (const f of ["name", "description", "location", "contact_email"] as const) {
      const v = form[f].trim();

      if (!v || v.length > 255) e[f] = "Use 1 to 255 characters.";
    }

    const email = form.contact_email.trim();

    if (email && !/^[^\s@]+@[^\s@]+\.[^\s@]+$/u.test(email))
      e.contact_email = "Enter a valid email address, like organizers@example.com.";

    try {
      new Intl.DateTimeFormat("en-US", { timeZone: form.time_zone.trim() });
    } catch {
      e.time_zone = "Enter a valid IANA time zone.";
    }

    const reportUrl = form.bug_report_url.trim();

    if (reportUrl) {
      const url = URL.parse(reportUrl);
      if (!reportUrl.startsWith("https://") || !url?.hostname || url.username || url.password || /\s/u.test(reportUrl))
        e.bug_report_url = "Enter a valid HTTPS URL.";
    }

    if (mode === "create" && !/^[a-z0-9-]+$/u.test(slug)) e.slug = "Use lowercase letters, numbers, and hyphens.";

    if (!Number.isInteger(form.max_participants) || form.max_participants <= 0)
      e.max_participants = "Use a whole number greater than 0.";

    if (!Number.isInteger(form.max_team_size) || form.max_team_size <= 0 || form.max_team_size > form.max_participants)
      e.max_team_size = "Use a whole number that fits within the participant limit.";
    const [a, t, s] = [form.application_deadline, form.team_formation_deadline, form.submission_deadline];

    if (!a || !t || !s) e.deadlines = "Set all three deadlines.";
    else if (new Date(a) > new Date(t) || new Date(t) > new Date(s))
      e.deadlines = "Set the application, team formation, and submission deadlines in order.";

    if (confirmation === "fixed" && !confirmationDate) e.confirmation_deadline = "Pick the date applicants must confirm by.";
    else if (confirmation === "fixed" && a && new Date(confirmationDate) < new Date(a))
      e.confirmation_deadline = "Set the confirmation deadline after applications close.";

    if (confirmation === "window" && (!Number.isInteger(confirmationDays) || confirmationDays < 1 || confirmationDays > 365))
      e.confirmation_window_days = "Use a whole number of days from 1 to 365.";

    if (form.allow_travel_requests && travelQuestion && travelQuestion.type !== "checkbox"
      && form.travel_request_options.length === 0) {
      e.travel_request_options = "Select at least one option that requests funding.";
    }
    return e;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    errors = validate();

    if (Object.keys(errors).length > 0) return;
    saving = true;

    try {
      const result = await onSubmit({
        ...form,
        time_zone: form.time_zone.trim(),
        bug_report_url: form.bug_report_url.trim() || null,
        application_deadline: fromLocalInput(form.application_deadline),
        team_formation_deadline: fromLocalInput(form.team_formation_deadline),
        submission_deadline: fromLocalInput(form.submission_deadline),
        application_schema: initial.application_schema,
        confirmation_deadline: confirmation === "fixed" ? fromLocalInput(confirmationDate) : null,
        confirmation_window_days: confirmation === "window" ? confirmationDays : null,
      }, slug);

      errors = result ?? {};
    } catch {
      errors = { form: "Couldn't reach the server. Check your connection and try again." };
    } finally {
      saving = false;
    }
  }
</script>

<form onsubmit={submit} novalidate>
  <fieldset>
    <legend>Basics</legend>
    <div class="field" class:wide={mode === "edit"}>
      <label for="name">Name</label>
      <input id="name" bind:value={form.name} />
      {#if errors.name}<p>{errors.name}</p>{/if}
    </div>

    {#if mode === "create"}
      <div class="field">
        <label for="slug">Slug</label>
        <input id="slug" bind:value={slug} />
        {#if errors.slug}<p>{errors.slug}</p>{/if}
      </div>
    {/if}

    <div class="field wide">
      <label for="description">Description ({form.description.length}/255)</label>
      <textarea id="description" bind:value={form.description} maxlength="255"></textarea>
      {#if errors.description}<p>{errors.description}</p>{/if}
    </div>

    <div class="field">
      <label for="location">Location</label>
      <input id="location" bind:value={form.location} />
      {#if errors.location}<p>{errors.location}</p>{/if}
    </div>

    <div class="field">
      <label for="contact_email">Contact email</label>
      <input id="contact_email" type="email" bind:value={form.contact_email} />
      {#if errors.contact_email}<p>{errors.contact_email}</p>{/if}
    </div>
    <div>
      <label for="bug_report_url">Bug report form URL (optional)</label>
      <input id="bug_report_url" type="url" maxlength="2048" bind:value={form.bug_report_url}
        aria-describedby="bug_report_url_help" aria-invalid={Boolean(errors.bug_report_url)} />
      <small id="bug_report_url_help">Applicants will see a "Report a problem" link.</small>
      {#if errors.bug_report_url}<p role="alert">{errors.bug_report_url}</p>{/if}
    </div>
  </fieldset>

  <fieldset>
    <legend>Limits</legend>
    <div class="field">
      <label for="max_team_size">Max team size</label>
      <input id="max_team_size" type="number" min="1" step="1" bind:value={form.max_team_size} />
      {#if errors.max_team_size}<p>{errors.max_team_size}</p>{/if}
    </div>

    <div class="field">
      <label for="max_participants">Max participants</label>
      <input id="max_participants" type="number" min="1" step="1" bind:value={form.max_participants} />
      {#if errors.max_participants}<p>{errors.max_participants}</p>{/if}
    </div>
  </fieldset>

  <fieldset class="three">
    <legend>Deadlines ({browserTimeZone})</legend>
    <div class="field">
      <label for="application_deadline">Applications close</label>
      <input id="application_deadline" type="datetime-local" bind:value={form.application_deadline} />
      <label class="edit-setting" for="allow_application_edits">
        <input id="allow_application_edits" type="checkbox" bind:checked={form.allow_application_edits} />
        Allow edits after submission
      </label>
      {#if errors.allow_application_edits}<p role="alert">{errors.allow_application_edits}</p>{/if}
      {#if form.allow_application_edits}
        <label class="edit-setting" for="lock_application_edits_on_decision">
          <input id="lock_application_edits_on_decision" type="checkbox" bind:checked={form.lock_application_edits_on_decision} />
          Lock edits when a decision is recorded
        </label>
      {/if}
    </div>
    <div class="field">
      <label for="team_formation_deadline">Teams lock</label>
      <input id="team_formation_deadline" type="datetime-local" bind:value={form.team_formation_deadline} />
    </div>
    <div class="field">
      <label for="submission_deadline">Submissions close</label>
      <input id="submission_deadline" type="datetime-local" bind:value={form.submission_deadline} />
    </div>
    {#if errors.deadlines || errors.application_deadline}<p>{errors.deadlines ?? errors.application_deadline}</p>{/if}
  </fieldset>

  <fieldset>
    <legend>Travel funding</legend>
    <div class="field wide">
      <label class="edit-setting" for="allow_travel_requests">
        <input id="allow_travel_requests" type="checkbox" bind:checked={form.allow_travel_requests} />
        Allow managers to record new travel requests
      </label>
      <div class="hint">
        Add a travel question to the application form so managers can verify requests.
        Turning this off keeps existing requests and decisions.
      </div>
      {#if errors.allow_travel_requests}<p role="alert">{errors.allow_travel_requests}</p>{/if}
    </div>
    {#if form.allow_travel_requests}
      <div class="field wide">
        <label for="travel_request_question">Travel request question</label>
        <select id="travel_request_question" bind:value={form.travel_request_question} onchange={() => (form.travel_request_options = [])}>
          <option value="">Use recorded travel requests only</option>
          {#each travelQuestions as field (field.id)}
            <option value={field.id}>{field.label}</option>
          {/each}
        </select>
        {#if errors.travel_request_question}<p role="alert">{errors.travel_request_question}</p>{/if}
      </div>
      {#if travelQuestion && travelQuestion.type !== "checkbox"}
        <fieldset class="field wide travel-options">
          <legend>Options that request travel funding</legend>
          {#each travelQuestion.options ?? [] as option (option.id)}
            <label class="edit-setting">
              <input type="checkbox" value={option.id} bind:group={form.travel_request_options} />
              {option.label}
            </label>
          {/each}
          {#if errors.travel_request_options}<p role="alert">{errors.travel_request_options}</p>{/if}
        </fieldset>
      {/if}
    {/if}
  </fieldset>

  <fieldset>
    <legend>Attendance confirmation</legend>
    <div class="field">
      <label for="time_zone">Hackathon time zone</label>
      <input id="time_zone" type="text" bind:value={form.time_zone} placeholder="America/New_York" />
      {#if errors.time_zone}<p>{errors.time_zone}</p>{/if}
    </div>
    <div class="field">
      <label for="confirmation">Accepted applicants confirm by</label>
      <select id="confirmation" bind:value={confirmation}>
        <option value="none">No deadline</option>
        <option value="fixed">A fixed date</option>
        <option value="window">A number of days after acceptance</option>
      </select>
    </div>

    {#if confirmation === "fixed"}
      <div class="field">
        <label for="confirmation_deadline">Confirmation deadline ({browserTimeZone})</label>
        <input id="confirmation_deadline" type="datetime-local" bind:value={confirmationDate} />
        {#if errors.confirmation_deadline}<p>{errors.confirmation_deadline}</p>{/if}
      </div>
    {:else if confirmation === "window"}
      <div class="field">
        <label for="confirmation_window_days">Days to confirm</label>
        <input id="confirmation_window_days" type="number" min="1" max="365" step="1" bind:value={confirmationDays} />
        {#if errors.confirmation_window_days}<p>{errors.confirmation_window_days}</p>{/if}
      </div>
    {/if}
  </fieldset>

  {#if errors.form}<p role="alert">{errors.form}</p>{/if}
  <button type="submit" disabled={saving}>{saving ? "Saving..." : mode === "create" ? "Create" : "Save"}</button>
</form>

<style>
  .hint {
    margin-top: 0.5rem;
    color: var(--text-muted);
  }

  .field .edit-setting {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    margin: 0.625rem 0 0;
    padding-block: 0.125rem;
    line-height: 1.25;
    cursor: pointer;
  }

  .field .edit-setting input {
    flex: 0 0 auto;
    width: 1rem;
    min-height: 0;
    height: 1rem;
    margin: 0;
    accent-color: var(--accent);
  }

  /* Undo the organizer layout's card styles for this nested group. */
  .field.travel-options {
    display: block;
    margin: 1rem 0 0;
    padding: 0;
    border-radius: 0;
    background: none;
  }

  .field.travel-options legend {
    float: none;
    margin: 0;
    font-family: inherit;
    font-size: inherit;
    font-weight: 500;
  }

  select {
    box-sizing: border-box;
    display: block;
    width: 100%;
    min-height: 2.75rem;
    margin-top: 0.25rem;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text);
    font: inherit;
  }
</style>

<script lang="ts">
  import { onMount, tick } from "svelte";
  import { api } from "$lib/api/client";
  import type { components } from "$lib/api/schema";
  import { travelEmailMessage } from "$lib/applications/travel";

  type Configuration = components["schemas"]["DecisionEmailConfiguration"];
  type Application = components["schemas"]["Application"];
  type Outcome = "accepted" | "waitlisted" | "rejected";

  let { slug, name, confirmationDeadline, confirmationWindowDays, timeZone, applications, travelRequestQuestion }: {
    slug: string;
    name: string;
    confirmationDeadline: string | null;
    confirmationWindowDays: number | null;
    timeZone: string;
    applications: Application[];
    travelRequestQuestion: string | null;
  } = $props();
  let configuration = $state<Configuration>();
  let outcome = $state<Outcome>("accepted");
  let saving = $state(false);
  let loading = $state(true);
  let canManage = $state(true);
  let error = $state("");
  let saved = $state("");
  let errors = $state<Record<string, string>>({});
  const hackathonToken = "{hackathon}";
  let messageInput = $state<HTMLTextAreaElement>();
  let template = $derived(configuration?.settings[outcome]);
  const acceptedApplicants = $derived(applications.filter((application) => application.status === "accepted"));
  let previewApplicantId = $derived(acceptedApplicants[0]?.user_id);
  const previewApplicant = $derived(acceptedApplicants.find(({ user_id }) => user_id === previewApplicantId));
  let funding = $derived(configuration && outcome === "accepted" && previewApplicant ? loadFunding(previewApplicant) : null);
  let now = $state(Date.now());
  const fixedDeadline = $derived(confirmationDeadline ? Date.parse(confirmationDeadline) : null);
  const deadlineExpired = $derived(fixedDeadline !== null && fixedDeadline <= now);
  const localDate = $derived(new Intl.DateTimeFormat("en-US", { dateStyle: "long", timeZone }));
  const localTime = $derived(new Intl.DateTimeFormat("en-US", {
    hour: "numeric", minute: "2-digit", timeZone, timeZoneName: "short",
  }));
  const calendarDate = $derived(new Intl.DateTimeFormat("en-CA", {
    year: "numeric", month: "2-digit", day: "2-digit", timeZone,
  }));
  const dateOnly = new Intl.DateTimeFormat("en-US", { dateStyle: "long", timeZone: "UTC" });
  const deadlineLabel = $derived.by(() => {
    if (fixedDeadline !== null)
      return `${localDate.format(fixedDeadline)} at ${localTime.format(fixedDeadline)}`;
    if (confirmationWindowDays === null) return null;
    const parts = calendarDate.formatToParts(now);
    const year = Number(parts.find((part) => part.type === "year")?.value);
    const month = Number(parts.find((part) => part.type === "month")?.value);
    const day = Number(parts.find((part) => part.type === "day")?.value);
    return dateOnly.format(Date.UTC(year, month - 1, day + confirmationWindowDays));
  });
  let applicationUrl = $derived(new URL(`/hackathons/${slug}/apply/`, location.origin).href);

  async function load() {
    loading = true;
    error = "";
    try {
      const result = await api.GET("/api/hackathons/{slug}/decision-email", { params: { path: { slug } } });
      if (result.response.status === 403) canManage = false;
      else if (result.data) configuration = result.data;
      else error = result.error?.message ?? "Couldn't load the decision emails.";
    } catch {
      error = "Couldn't reach the server. Try again.";
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void load();
    const timer = window.setInterval(() => { now = Date.now(); }, 1000);
    return () => window.clearInterval(timer);
  });

  async function loadFunding(application: Application) {
    const { data, error } = await api.GET("/api/hackathons/{slug}/applications/{user_id}/travel-reimbursement", {
      params: { path: { slug, user_id: application.user_id } },
    });
    if (data === undefined) throw new Error(error?.message ?? "Couldn't load travel funding.");
    return travelEmailMessage(data, travelRequestQuestion !== null && application.data[travelRequestQuestion] === true);
  }

  function edited() {
    saved = "";
  }

  async function insertHackathonName() {
    const input = messageInput;
    if (!template || !input) return;
    const { selectionStart, selectionEnd } = input;
    const value = template.message.slice(0, selectionStart) + hackathonToken + template.message.slice(selectionEnd);
    if (value.length > input.maxLength) return;
    template.message = value;
    edited();
    await tick();
    input.focus();
    const cursor = selectionStart + hackathonToken.length;
    input.setSelectionRange(cursor, cursor);
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!configuration) return;
    saving = true;
    error = "";
    errors = {};
    saved = "";
    try {
      const result = await api.PUT("/api/hackathons/{slug}/decision-email", {
        params: { path: { slug } },
        body: configuration,
      });
      if (result.data) {
        configuration = result.data;
        saved = "Decision emails saved.";
      } else {
        errors = result.error?.fields ?? {};
        error = result.error?.message ?? "Couldn't save the decision emails.";
        const invalid = (["accepted", "waitlisted", "rejected"] as const)
          .find((value) => errors[`${value}.subject`] || errors[`${value}.message`]);
        if (invalid) outcome = invalid;
      }
    } catch {
      error = "Couldn't reach the server. Try again.";
    } finally {
      saving = false;
    }
  }

  function render(value: string) {
    return value.replaceAll("{hackathon}", name);
  }
</script>

{#if canManage}
<section aria-labelledby="decision-emails-title">
  <h2 id="decision-emails-title">Decision emails</h2>
  {#if loading}
    <p>Loading email templates...</p>
  {:else if configuration && template}
    <form onsubmit={save}>
      <label class="enable">
        <input type="checkbox" bind:checked={configuration.settings.enabled} onchange={edited} />
        Email applicants when decisions are released
      </label>
      <div class="columns">
        <div class="editor">
          <label for="decision-email-outcome">Decision</label>
          <select id="decision-email-outcome" bind:value={outcome}>
            <option value="accepted">Accepted</option>
            <option value="waitlisted">Waitlisted</option>
            <option value="rejected">Rejected</option>
          </select>
          <label for="decision-email-subject">Subject</label>
          <input id="decision-email-subject" bind:value={template.subject} oninput={edited} required maxlength="200" />
          {#if errors[`${outcome}.subject`]}<p role="alert">{errors[`${outcome}.subject`]}</p>{/if}
          <label for="decision-email-message">Message</label>
          <textarea id="decision-email-message" bind:this={messageInput} bind:value={template.message} oninput={edited} required rows="6" maxlength="10000"></textarea>
          {#if errors[`${outcome}.message`]}<p role="alert">{errors[`${outcome}.message`]}</p>{/if}
          <div class="placeholder-picker">
            <button class="placeholder-key" type="button" onclick={insertHackathonName}
              aria-label="Insert hackathon name placeholder" title="Insert hackathon name">
              <kbd>{hackathonToken}</kbd>
            </button>
          </div>
        </div>
        <div class="preview" aria-label="Email preview">
          <h3>Preview</h3>
          {#if !configuration.settings.enabled}
            <p class="hint">Decision emails are disabled.</p>
          {/if}
          {#if outcome === "accepted"}
            {#if previewApplicant}
              <label class="preview-applicant" for="decision-email-preview-applicant">Preview for
                <select id="decision-email-preview-applicant" bind:value={previewApplicantId}>
                  {#each acceptedApplicants as applicant (applicant.user_id)}
                    <option value={applicant.user_id}>{applicant.applicant.display_name} ({applicant.applicant.email})</option>
                  {/each}
                </select>
              </label>
              {#if previewApplicant.decision_released_at}
                <p class="hint">Already released. This shows the current draft, not the email sent earlier.</p>
              {/if}
            {:else}
              <p class="hint">Choose an accepted applicant once available to see their travel reimbursement decision.</p>
            {/if}
            {#if confirmationWindowDays !== null}
              <p class="hint">The deadline assumes release today.</p>
            {/if}
          {/if}
          {#snippet email(subject: string, message: string, offer: string | null)}
            <p class="subject">{render(subject.trim())}</p>
            <div class="message">
              <p>{render(message.trim())}</p>
              {#if offer}<p>{offer}</p>{/if}
              {#if outcome === "accepted" && deadlineLabel && !deadlineExpired}
                <p>Confirm by {deadlineLabel}.</p>
              {/if}
              <p>Open your application: {applicationUrl}</p>
            </div>
          {/snippet}
          {#if funding && previewApplicant}
            {#await funding}
              <p role="status">Loading travel funding...</p>
            {:then offer}
              {#if !offer}<p class="hint">No travel reimbursement decision for this applicant.</p>{/if}
              {@render email(template.subject, template.message, offer)}
            {:catch}
              <p role="alert">Couldn't load travel funding for this preview.</p>
              <button type="button" class="secondary" onclick={() => funding = loadFunding(previewApplicant!)}>Retry</button>
            {/await}
          {:else}
            {@render email(template.subject, template.message, null)}
          {/if}
          {#if outcome === "accepted" && deadlineExpired}
            <p class="hint">The confirmation deadline has passed. Update it before releasing acceptances.</p>
          {/if}
        </div>
      </div>
      <div class="actions">
        <button type="submit" disabled={saving}>{saving ? "Saving..." : "Save email settings"}</button>
        {#if saved}<span role="status">{saved}</span>{/if}
      </div>
      {#if error}<p role="alert">{error}</p>{/if}
    </form>
  {:else}
    <p role="alert">{error}</p>
    <button type="button" onclick={load}>Try again</button>
  {/if}
</section>
{/if}

<style>
  h2 {
    margin-block: 0 1rem;
  }

  form {
    display: grid;
    gap: 1.25rem;
    border: 1px solid var(--border, #dedede);
    border-radius: 1rem;
    padding: clamp(1rem, 3vw, 1.5rem);
  }

  .enable, .actions {
    display: flex;
    align-items: center;
    gap: 0.625rem;
  }

  .enable input {
    flex: none;
    width: 1rem;
    height: 1rem;
    min-height: 0;
    margin: 0;
    accent-color: var(--accent);
  }

  .columns {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 1.5rem;
    align-items: start;
  }

  .editor {
    display: grid;
    gap: 0.375rem;
  }

  .editor label:not(:first-child) {
    margin-top: 0.5rem;
  }

  .editor select, .editor input, .editor textarea {
    width: 100%;
    font: inherit;
    box-sizing: border-box;
  }

  .preview {
    border: 1px solid var(--border, #dedede);
    border-radius: 0.75rem;
    padding: 1rem;
    overflow-wrap: anywhere;
  }

  .preview h3, .subject {
    margin: 0 0 0.75rem;
  }

  .hint + .subject {
    margin-top: 1rem;
  }

  .subject {
    font-weight: 600;
    padding-bottom: 0.75rem;
    border-bottom: 1px solid var(--border, #dedede);
  }

  .message {
    display: grid;
    gap: 0.625rem;
    line-height: 1.5;
  }

  .message p {
    margin: 0;
    white-space: pre-wrap;
  }

  .preview-applicant {
    display: grid;
    gap: 0.375rem;
    margin-bottom: 0.75rem;
  }

  .preview-applicant select {
    min-width: 0;
    width: 100%;
    font: inherit;
    box-sizing: border-box;
  }

  .placeholder-picker {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.5rem;
    font-size: 0.875rem;
    color: var(--text-muted, #595959);
  }

  .placeholder-key {
    padding: 0.125rem 0.5rem;
    border: 1px solid var(--line, #d5d5d5);
    border-bottom-width: 2px;
    border-radius: 0.375rem;
    background: var(--surface, white);
    color: var(--accent, #2048dc);
    font-size: inherit;
  }

  .placeholder-key:hover {
    border-color: currentColor;
  }

  .hint {
    font-size: 0.875rem;
    margin-block: 0.5rem 0;
  }

  @media (max-width: 720px) {
    .columns {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>

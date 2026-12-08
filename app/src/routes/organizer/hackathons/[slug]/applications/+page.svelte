<script lang="ts">
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { api } from "$lib/api/client";
  import type { components } from "$lib/api/schema";
  import {
    decidable,
    describeStatuses,
    isPreliminary,
    isReleased,
    needsReason,
    updateApplications,
    withStatus,
  } from "$lib/applications/list";
  import ApplicationReview from "$lib/components/organizer/ApplicationReview.svelte";

  type Application = components["schemas"]["Application"];
  type Field = components["schemas"]["Field"];

  const statuses = ["pending", "accepted", "waitlisted", "rejected", "withdrawn"];

  let applications = $state<Application[] | null>(null);
  let failure = $state<string | null>(null);

  const slug = $derived(page.params.slug ?? "");
  const status = $derived(page.url.searchParams.get("status") ?? "");
  const visible = $derived(applications && withStatus(applications, status));

  const messages: Record<number, string> = {
    401: "Sign in to view applications.",
    403: "You don't have access to this hackathon's applications.",
    404: "This hackathon doesn't exist or is no longer active.",
  };

  // Every application is loaded so that "Release all" can count those hidden by the filter.
  async function load(slug: string) {
    applications = null;
    failure = null;
    checked = [];

    try {
      const { data, response } = await api.GET("/api/hackathons/{slug}/applications", {
        params: { path: { slug } },
      });

      if (data) applications = data.applications;
      else failure = messages[response.status] ?? "Couldn't load applications. Try again.";
    } catch {
      failure = "Couldn't reach the server. Check your connection and try again.";
    }
  }

  $effect(() => {
    void load(slug);
  });

  function filter(event: Event) {
    const value = (event.currentTarget as HTMLSelectElement).value;
    checked = [];
    const url = new URL(page.url);
    if (value) url.searchParams.set("status", value);
    else url.searchParams.delete("status");
    void goto(url, { replaceState: true, keepFocus: true, noScroll: true });
  }

  let statusFilter: HTMLSelectElement | undefined = $state();
  let reviewDialog: HTMLDialogElement | undefined = $state();
  let selected = $state<string | null>(null);
  let deciding = $state(false);
  let pressedBackdrop = false;

  function openReview(event: MouseEvent, userId: string) {
    // Let modified clicks open the full page in a new tab or window.
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;

    event.preventDefault();
    selected = userId;
    reviewDialog?.showModal();
  }

  function closeReview() {
    if (!deciding) reviewDialog?.close();
  }

  function reviewClosed() {
    // The close event arrives late, so the dialog may already show another applicant.
    if (reviewDialog?.open) return;

    // The browser returns focus to the applicant's link unless the filter now hides it.
    if (!visible?.some((application) => application.user_id === selected)) {
      statusFilter?.focus({ preventScroll: true });
    }

    selected = null;
  }

  // Questions organizers can add to the CSV. Name, email and status are always included.
  let questions = $state<Field[]>([]);
  let confirmationDeadline = $state<string | null>(null);
  let chosen = $state<string[]>([]);
  let exporting = $state(false);
  let exportError = $state<string | null>(null);

  $effect(() => {
    chosen = [];
    void api
      .GET("/api/hackathons/{slug}", { params: { path: { slug } } })
      .then(({ data }) => {
        if (data) {
          confirmationDeadline = data.settings.confirmation_deadline ?? null;
          questions = (data.settings.application_schema.sections ?? [])
            .flatMap((section) => section.rows.flat())
            .filter((field) => field.type !== "file" && field.type !== "display_text");
        } else {
          exportError = "Couldn't load the form questions. Reload to add answers to the export.";
        }
      })
      .catch(() => {
        exportError = "Couldn't reach the server to load the form questions.";
      });
  });

  async function exportCsv() {
    exporting = true;
    exportError = null;

    try {
      const { data, error, response } = await api.POST("/api/hackathons/{slug}/applications/export", {
        params: { path: { slug } },
        body: { fields: questions.map((field) => field.id).filter((id) => chosen.includes(id)), status: status || null },
        parseAs: "blob",
      });

      if (data) {
        const link = document.createElement("a");
        link.href = URL.createObjectURL(data);
        link.download = `${slug}-applications.csv`;
        link.click();
        setTimeout(() => URL.revokeObjectURL(link.href));
      } else if (response.status === 422) {
        exportError = "The form changed since this page loaded. Reload and try again.";
      } else {
        exportError =
          response.status === 403
            ? "Only application managers and admins can export applications."
            : (error?.message ?? "Couldn't export. Try again.");
      }
    } catch {
      exportError = "Couldn't reach the server. Check your connection and try again.";
    } finally {
      exporting = false;
    }
  }

  // User IDs of the rows checked for a bulk action.
  let checked = $state<string[]>([]);
  const selectedRows = $derived(visible?.filter((application) => checked.includes(application.user_id)) ?? []);
  const allChecked = $derived(selectedRows.length > 0 && selectedRows.length === visible?.length);
  const unreleased = $derived(applications?.filter(isPreliminary) ?? []);
  const acceptClosed = $derived(
    confirmationDeadline != null && new Date(confirmationDeadline).getTime() <= Date.now(),
  );

  function checkAll(event: Event) {
    const on = (event.currentTarget as HTMLInputElement).checked;
    checked = on ? (visible ?? []).map((application) => application.user_id) : [];
  }

  const decisions = [
    { status: "accepted", label: "Accept" },
    { status: "waitlisted", label: "Waitlist" },
    { status: "rejected", label: "Reject" },
  ];

  type BulkAction = { kind: "decide"; status: string } | { kind: "release" } | { kind: "release-all" };

  let bulkDialog: HTMLDialogElement | undefined = $state();
  let action = $state<BulkAction | null>(null);
  let bulkReason = $state("");
  let bulkError = $state<{ text: string; stale: boolean } | null>(null);
  let working = $state(false);
  let notice = $state<string | null>(null);

  const targets = $derived.by(() => {
    if (action?.kind === "decide") return decidable(selectedRows);
    if (action?.kind === "release") return selectedRows.filter(isPreliminary);
    return unreleased;
  });
  const skipped = $derived(action?.kind === "release-all" ? 0 : selectedRows.length - targets.length);
  const reasonNeeded = $derived(action?.kind === "decide" && needsReason(targets, action.status));
  const alreadyReleased = $derived(
    action?.kind === "decide" ? targets.filter(isReleased).length : 0,
  );

  const applicants = (count: number) => (count === 1 ? "1 applicant" : `${count} applicants`);

  function startBulk(next: BulkAction) {
    action = next;
    bulkReason = "";
    bulkError = null;
    notice = null;
    bulkDialog?.showModal();
  }

  function closeBulk() {
    if (!working) bulkDialog?.close();
  }

  async function confirmBulk() {
    if (!action || !applications) return;

    if (reasonNeeded && !bulkReason.trim()) {
      bulkError = { text: "Give a reason for changing released decisions.", stale: false };

      return;
    }

    const current = action;
    const count = targets.length;
    const path = { path: { slug } };
    working = true;
    bulkError = null;

    try {
      const { data, error, response } =
        current.kind === "decide"
          ? await api.POST("/api/hackathons/{slug}/applications/decisions", {
              params: path,
              body: {
                status: current.status,
                applications: targets.map(({ user_id, version }) => ({ user_id, version })),
                reason: bulkReason.trim() || null,
              },
            })
          : current.kind === "release"
            ? await api.POST("/api/hackathons/{slug}/applications/release", {
                params: path,
                body: { user_ids: targets.map((application) => application.user_id) },
              })
            : await api.POST("/api/hackathons/{slug}/applications/release-all", { params: path });

      if (data) {
        applications = updateApplications(applications ?? [], data.applications);
        notice =
          current.kind === "decide"
            ? `Marked ${applicants(count)} as ${current.status}.`
            : `Released decisions to ${applicants(data.applications.length)}.`;
        bulkDialog?.close();
      } else if (response.status === 403) {
        bulkError = { text: "Only application managers and admins can decide applications.", stale: false };
      } else {
        bulkError = {
          text: error?.fields?.reason ?? error?.message ?? "Couldn't save the change. Try again.",
          stale: response.status === 409,
        };
      }
    } catch {
      bulkError = { text: "Couldn't reach the server. Check your connection and try again.", stale: false };
    } finally {
      working = false;
    }
  }

  function reloadAfterConflict() {
    bulkDialog?.close();
    void load(slug);
  }

  const formatTime = (iso: string) =>
    new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
</script>

<h1>Applications</h1>

<label class="filter">
  Status
  <select bind:this={statusFilter} value={status} onchange={filter}>
    <option value="">All submitted</option>
    {#each statuses as option (option)}
      <option value={option}>{option[0].toUpperCase() + option.slice(1)}</option>
    {/each}
  </select>
</label>

<details class="export">
  <summary>Export CSV</summary>
  <p>Includes name, email and status{status ? ` for ${status} applications` : ""}. Add answers:</p>
  {#each questions as question (question.id)}
    <label class="check">
      <input type="checkbox" value={question.id} bind:group={chosen} />
      {question.label}
    </label>
  {/each}
  {#if exportError}<p role="alert">{exportError}</p>{/if}
  <button type="button" disabled={exporting} onclick={exportCsv}>
    {exporting ? "Exporting..." : "Download CSV"}
  </button>
</details>

{#if notice}<p role="status" class="notice">{notice}</p>{/if}

{#if applications}
  <div class="bulk" role="group" aria-label="Bulk actions">
    <span>{selectedRows.length} selected</span>
    {#each decisions as decision (decision.status)}
      <button
        type="button"
        class="secondary"
        disabled={decidable(selectedRows).length === 0 || (decision.status === "accepted" && acceptClosed)}
        title={decision.status === "accepted" && acceptClosed
          ? "The confirmation deadline in Settings has passed."
          : undefined}
        onclick={() => startBulk({ kind: "decide", status: decision.status })}
      >
        {decision.label}
      </button>
    {/each}
    <button
      type="button"
      disabled={!selectedRows.some(isPreliminary)}
      onclick={() => startBulk({ kind: "release" })}
    >
      Release selected
    </button>
    <button type="button" disabled={unreleased.length === 0} onclick={() => startBulk({ kind: "release-all" })}>
      Release all ({unreleased.length})
    </button>
  </div>
{/if}

{#if failure}
  <p role="alert">{failure}</p>
{:else if visible === null}
  <p role="status">Loading applications...</p>
{:else if visible.length === 0}
  <p role="status">
    {status ? `No ${status} applications.` : "No submitted applications yet."}
  </p>
{:else}
  <div class="table">
    <table>
      <thead>
        <tr>
          <th scope="col" class="select">
            <input
              type="checkbox"
              aria-label="Select all shown applicants"
              checked={allChecked}
              indeterminate={selectedRows.length > 0 && !allChecked}
              onchange={checkAll}
            />
          </th>
          <th scope="col">Name</th>
          <th scope="col">Email</th>
          <th scope="col">Status</th>
          <th scope="col">Decision</th>
          <th scope="col">Submitted</th>
        </tr>
      </thead>
      <tbody>
        {#each visible as application (application.id)}
          <tr class:checked={checked.includes(application.user_id)}>
            <td class="select">
              <input
                type="checkbox"
                aria-label="Select {application.applicant.display_name}"
                value={application.user_id}
                bind:group={checked}
              />
            </td>
            <td>
              <a href="{application.user_id}/" onclick={(event) => openReview(event, application.user_id)}>
                {application.applicant.display_name}
              </a>
            </td>
            <td><span class="email">{application.applicant.email}</span></td>
            <td class="status">{application.status}</td>
            <td>
              {#if isPreliminary(application)}
                <span class="preliminary">Not released</span>
              {:else if application.decision_released_at}
                Released
              {/if}
            </td>
            <td>{application.submitted_at ? formatTime(application.submitted_at) : ""}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

<dialog
  bind:this={bulkDialog}
  class="confirm"
  aria-labelledby="bulk-title"
  oncancel={(event) => {
    if (working) event.preventDefault();
  }}
>
  {#if action?.kind === "decide"}
    <h2 id="bulk-title">Mark {applicants(targets.length)} as {action.status}?</h2>
    <p>
      This is a preliminary decision. Applicants keep seeing "Under review" until you release it, and accepted
      applicants' confirmation deadlines start then.
    </p>
    {#if alreadyReleased > 0}
      <p>
        {applicants(alreadyReleased)} already {alreadyReleased === 1 ? "has" : "have"} a released decision and will
        see this change right away.
      </p>
    {/if}
    {#if skipped > 0}
      <p>{applicants(skipped)} withdrew or confirmed attendance and will be skipped.</p>
    {/if}
    {#if reasonNeeded}
      <label for="bulk-reason">Reason for changing released decisions</label>
      <textarea id="bulk-reason" bind:value={bulkReason} maxlength="1000"></textarea>
    {/if}
  {:else if action}
    <h2 id="bulk-title">Release decisions to {applicants(targets.length)}?</h2>
    <p>
      {targets.length === 1 ? "This applicant" : "These applicants"} will see their decisions now: {describeStatuses(
        targets,
      )}.
      {#if targets.some((application) => application.status === "accepted")}
        Accepted applicants' confirmation deadlines start now.
      {/if}
    </p>
    {#if action.kind === "release-all" && status}
      <p>This includes applicants hidden by the status filter.</p>
    {/if}
    {#if skipped > 0}
      <p>{applicants(skipped)} selected {skipped === 1 ? "has" : "have"} no unreleased decision and won't change.</p>
    {/if}
  {/if}
  {#if bulkError}<p role="alert">{bulkError.text}</p>{/if}
  <div class="buttons">
    {#if bulkError?.stale}
      <button type="button" class="secondary" onclick={reloadAfterConflict}>Reload applications</button>
    {/if}
    <button type="button" class="secondary" disabled={working} onclick={closeBulk}>Cancel</button>
    <button type="button" disabled={working || targets.length === 0} onclick={confirmBulk}>
      {#if working}
        Saving...
      {:else if action?.kind === "decide"}
        Mark as {action.status}
      {:else}
        Release {targets.length === 1 ? "decision" : "decisions"}
      {/if}
    </button>
  </div>
</dialog>

<!-- Only a click that starts on the backdrop closes the dialog, so selecting text past its edge doesn't. -->
<dialog
  bind:this={reviewDialog}
  class="review"
  aria-label="Application review"
  oncancel={(event) => {
    if (deciding) event.preventDefault();
  }}
  onclose={reviewClosed}
  onpointerdown={(event) => {
    pressedBackdrop = event.target === reviewDialog;
  }}
  onclick={(event) => {
    if (pressedBackdrop && event.target === reviewDialog) closeReview();
  }}
>
  <div class="panel">
    {#if selected}
      <div class="review-bar">
        <a href="{selected}/">Open full page</a>
        <button type="button" class="secondary" disabled={deciding} onclick={closeReview}>Close</button>
      </div>
      {#key selected}
        <ApplicationReview
          {slug}
          userId={selected}
          heading="h2"
          {confirmationDeadline}
          bind:deciding
          onchange={(changed) => {
            if (applications) applications = updateApplications(applications, [changed]);
          }}
        />
      {/key}
    {/if}
  </div>
</dialog>

<style>
  .filter {
    display: inline-block;
    margin: 0 0 1.5rem;
  }

  select {
    display: block;
    min-height: 2.75rem;
    margin-top: 0.25rem;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text);
    font: inherit;
  }

  .export {
    margin: 0 0 1.5rem;
    padding: 1rem 1.5rem;
    border-radius: var(--radius-lg);
    background: var(--card);
  }

  summary {
    font-weight: 600;
    cursor: pointer;
  }

  .export button {
    margin-top: 1rem;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    font-weight: 400;
  }

  .check input {
    width: auto;
    min-height: 0;
    margin: 0;
  }

  .bulk {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    margin: 0 0 1rem;
  }

  .bulk span {
    margin-right: 0.5rem;
    color: var(--text-muted);
  }

  .notice {
    margin: 0 0 1rem;
  }

  .table {
    overflow-x: auto;
    border-radius: var(--radius-lg);
    background: var(--card);
  }

  table {
    width: 100%;
    border-collapse: collapse;
  }

  th,
  td {
    padding: 0.75rem 1rem;
    border-bottom: 1px solid var(--border);
    text-align: left;
  }

  tbody tr:last-child td {
    border-bottom: none;
  }

  th {
    color: var(--text-muted);
    font-weight: 600;
  }

  td {
    font-variant-numeric: tabular-nums;
  }

  tbody tr {
    position: relative;
  }

  tbody tr:hover {
    background: var(--border);
  }

  td a {
    color: var(--text);
    font-weight: 600;
  }

  /* The name link covers its whole row, except the email so it can be selected. */
  td a::after {
    content: "";
    position: absolute;
    inset: 0;
  }

  /* The checkbox and email stay above the row's link so they can be used on their own. */
  .email,
  .select input {
    position: relative;
    z-index: 1;
  }

  .select {
    width: 1px;
  }

  .select input {
    width: auto;
    min-height: 0;
    margin: 0;
  }

  tbody tr.checked {
    background: var(--border);
  }

  .preliminary {
    color: var(--text-muted);
    font-style: italic;
  }

  .status {
    text-transform: capitalize;
  }

  .confirm {
    box-sizing: border-box;
    width: min(32rem, calc(100vw - 2rem));
    padding: 1.5rem;
    border: none;
    border-radius: var(--radius-lg);
    background: var(--bg);
    color: var(--text);
  }

  .confirm::backdrop {
    background: var(--backdrop);
  }

  .confirm h2 {
    margin-top: 0;
  }

  .confirm textarea {
    width: 100%;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0.5rem;
    margin-top: 1rem;
  }

  /* The panel scrolls and fills the dialog, so clicks on the dialog itself are on the backdrop. */
  .review {
    box-sizing: border-box;
    width: min(56rem, calc(100vw - 2rem));
    max-width: none;
    max-height: none;
    padding: 0;
    overflow: hidden;
    border: none;
    border-radius: var(--radius-lg);
    background: var(--bg);
    color: var(--text);
  }

  .review::backdrop {
    background: var(--backdrop);
  }

  .panel {
    box-sizing: border-box;
    max-height: calc(100dvh - 2rem);
    padding: 2rem;
    overflow-y: auto;
  }

  .review-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
  }

  .review-bar a {
    color: var(--text);
  }

  /* Keep the table's scroll position while the pop-up is open. */
  :global(html:has(dialog.review[open])) {
    overflow: hidden;
  }

  @media (max-width: 40rem) {
    .panel {
      padding: 1rem;
    }
  }
</style>

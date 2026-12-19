<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api/client";
  import type { components } from "$lib/api/schema";
  import TravelFunding from "./TravelFunding.svelte";
  import FormRenderer from "$lib/forms/FormRenderer.svelte";
  import type { AttachedFile } from "$lib/forms/types";

  type Application = components["schemas"]["ApplicationDetail"];

  let {
    slug,
    userId,
    formSlug,
    takesDecisions = true,
    heading = "h1",
    confirmationDeadline,
    allowTravelRequests,
    deciding = $bindable(false),
    onchange,
  }: {
    /** Remount the component to show a different application. */
    slug: string;
    userId: string;
    /** Shows the response to this form instead of the hackathon application. */
    formSlug?: string;
    /** Whether responses to the form are accepted, waitlisted or rejected. */
    takesDecisions?: boolean;
    heading?: "h1" | "h2";
    /** The hackathon's fixed confirmation date, after which the server refuses new acceptances. */
    confirmationDeadline?: string | null;
    allowTravelRequests: boolean;
    /** Whether a decision is being saved. */
    deciding?: boolean;
    /** Called with the latest application after each load or saved decision. */
    onchange?: (application: Application) => void;
  } = $props();

  let application = $state<Application | null>(null);
  let failure = $state<string | null>(null);

  const messages: Record<number, string> = {
    400: "This applicant link isn't valid.",
    401: "Sign in to view this application.",
    403: "You don't have access to this hackathon's applications.",
    404: "This application doesn't exist or hasn't been submitted.",
  };

  async function load() {
    const notify = onchange;
    application = null;
    failure = null;

    try {
      const { data, response } = await api.GET("/api/hackathons/{slug}/applications/{user_id}", {
        params: { path: { slug, user_id: userId }, query: { form: formSlug } },
      });

      if (data) {
        application = data;
        notify?.(data);
      } else failure = messages[response.status] ?? "Couldn't load this application. Try again.";
    } catch {
      failure = "Couldn't reach the server. Check your connection and try again.";
    }
  }

  onMount(() => {
    void load();
  });

  const files = $derived(
    Object.fromEntries(
      (application?.files ?? []).map((file) => {
        const query = new URLSearchParams(formSlug === undefined ? {} : { form: formSlug });
        const preview = new URLSearchParams([...query, ["preview", "true"]]);
        const path = `/api/hackathons/${encodeURIComponent(slug)}/applications/${userId}/files/${file.id}`;
        return [file.id, {
          filename: file.filename,
          href: query.size > 0 ? `${path}?${query}` : path,
          previewHref: file.content_type === "application/pdf" ? `${path}?${preview}` : undefined,
        } satisfies AttachedFile];
      }),
    ),
  );

  const decisions = [
    { status: "accepted", label: "Accept", done: "Accepted." },
    { status: "waitlisted", label: "Waitlist", done: "Waitlisted." },
    { status: "rejected", label: "Reject", done: "Rejected." },
  ];

  let reason = $state("");
  let reasonError = $state<string | null>(null);

  const published = $derived(application?.published_status ?? application?.status);
  const reversing = $derived(published === "accepted" || published === "rejected");
  const locked = $derived(application?.attendance_status === "confirmed");
  const acceptClosed = $derived(
    confirmationDeadline != null && new Date(confirmationDeadline).getTime() <= Date.now(),
  );

  let toast = $state<{ text: string; kind: "success" | "error" } | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;

  function showToast(text: string, kind: "success" | "error") {
    toast = { text, kind };
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      toast = null;
    }, 4000);
  }

  let conflictDialog: HTMLDialogElement | undefined = $state();
  let conflictMessage = $state("");

  async function decide(status: string, done: string) {
    if (!application) return;

    reasonError = null;

    if (reversing && status !== published && !reason.trim()) {
      reasonError = "Give a reason for changing this decision.";

      return;
    }

    // The pop-up can be forced closed mid-save, so keep what the result needs.
    const current = application;
    const notify = onchange;
    deciding = true;

    try {
      const { data, error, response } = await api.PATCH("/api/hackathons/{slug}/applications/{user_id}/status", {
        params: { path: { slug, user_id: userId }, query: { form: formSlug } },
        body: { status, version: current.version, reason: reason.trim() || null },
      });

      if (data) {
        const updated = { ...current, ...data };
        application = updated;
        notify?.(updated);
        reason = "";
        showToast(data.published_status == null ? done : `${done} Release it from the list to notify the applicant.`, "success");
      } else if (response.status === 422) {
        reasonError = error?.fields?.reason ?? error?.fields?.status ?? "Check the decision and try again.";
      } else if (response.status === 409 && error?.code === "stale_revision") {
        conflictMessage = error.message;
        conflictDialog?.showModal();
      } else {
        showToast(
          response.status === 403
            ? "You don't have permission to decide applications."
            : (error?.message ?? "Couldn't save the decision. Try again."),
          "error",
        );
      }
    } catch {
      showToast("Couldn't reach the server. Check your connection and try again.", "error");
    } finally {
      deciding = false;
    }
  }

  async function reload() {
    conflictDialog?.close();
    await load();
  }

  const formatTime = (iso: string) =>
    new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
</script>

{#snippet decisionControls(status: string | null, placement: "top" | "bottom")}
  {#if reversing}
    <label for={`reason-${placement}`}>Reason for changing the decision</label>
    <textarea id={`reason-${placement}`} bind:value={reason} maxlength="1000"></textarea>
  {/if}
  {#if reasonError}<p role="alert">{reasonError}</p>{/if}
  {#if acceptClosed && status !== "accepted"}
    <p id={`accept-closed-${placement}`} class="hint">
      The confirmation deadline, {formatTime(confirmationDeadline ?? "")}, has passed, so applicants can't be accepted.
      Change it in Settings to accept more.
    </p>
  {/if}
  <div class="buttons">
    {#each decisions as decision (decision.status)}
      {#if decision.status !== status}
        <button
          type="button"
          class:secondary={decision.status !== "accepted"}
          disabled={deciding || (decision.status === "accepted" && acceptClosed)}
          aria-describedby={decision.status === "accepted" && acceptClosed ? `accept-closed-${placement}` : undefined}
          onclick={() => decide(decision.status, decision.done)}
        >
          {decision.label}
        </button>
      {/if}
    {/each}
  </div>
{/snippet}

{#if failure}
  <p role="alert">{failure}</p>
{:else if application === null}
  <p role="status">Loading application...</p>
{:else}
  <svelte:element this={heading}>{application.applicant.display_name}</svelte:element>

  <dl>
    <dt>Email</dt>
    <dd>{application.applicant.email}</dd>
    {#if takesDecisions}
      <dt>Status</dt>
      <dd class="status">{application.status}</dd>
    {/if}
    {#if application.submitted_at}
      <dt>Submitted</dt>
      <dd>{formatTime(application.submitted_at)}</dd>
    {/if}
    {#if application.published_status != null}
      <dt>Applicant sees</dt>
      <dd class="status">{application.published_status === "pending" ? "Under review" : application.published_status}</dd>
    {/if}
    {#if application.decision_released_at}
      <dt>Last released</dt>
      <dd>{formatTime(application.decision_released_at)}</dd>
    {/if}
    {#if application.confirmation_deadline}
      <dt>Confirm by</dt>
      <dd>{formatTime(application.confirmation_deadline)}</dd>
    {/if}
  </dl>

  {#if takesDecisions && application.can_manage}
    <section class="decision">
      <h2>Decision</h2>
      {#if locked}
        <p role="status">This applicant confirmed attendance, so the decision can't change.</p>
      {:else if application.status === "withdrawn"}
        <p role="status">This applicant withdrew their application, so it can't be decided.</p>
      {:else}

        {@render decisionControls(application.status ?? null, "top")}
      {/if}
    </section>
  {/if}

  <section>
    <h2>Answers</h2>
    {#if application.submitted_form_schema}
      <FormRenderer
        form={application.submitted_form_schema}
        answers={application.data}
        readonly
        {files}
      />
    {:else}
      <p role="status">No submitted answers.</p>
    {/if}
  </section>

  {#if formSlug === undefined && application.can_manage && application.status !== "withdrawn"}
    <TravelFunding {slug} {application} allowNew={allowTravelRequests} bind:busy={deciding} reload={load} />
  {/if}

  {#if takesDecisions && application.can_manage && !locked && application.status !== "withdrawn"}
    <section class="decision decision-footer" aria-label="Application decision">
      <h2>Decision</h2>
      {@render decisionControls(application.status ?? null, "bottom")}
    </section>
  {/if}
{/if}

{#if toast}
  <div class="toast" class:error={toast.kind === "error"} role={toast.kind === "error" ? "alert" : "status"}>
    {toast.text}
  </div>
{/if}

<dialog bind:this={conflictDialog} class="modal" aria-labelledby="conflict-title">
  <h2 id="conflict-title">Couldn't save the decision</h2>
  <p>{conflictMessage}</p>
  <div class="actions">
    <button type="button" class="secondary" onclick={() => conflictDialog?.close()}>Close</button>
    <button type="button" onclick={reload}>Reload</button>
  </div>
</dialog>

<style>
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.5rem 1.5rem;
    margin: 0 0 2rem;
    padding: 1.5rem 2rem;
    border-radius: var(--radius-lg);
    background: var(--card);
  }

  dt {
    color: var(--text-muted);
    font-weight: 600;
  }

  dd {
    margin: 0;
    font-variant-numeric: tabular-nums;
  }

  .status {
    text-transform: capitalize;
  }

  .decision {
    margin: 0 0 2rem;
  }

  .hint {
    color: var(--text-muted);
  }

  .decision-footer {
    margin-top: 1.5rem;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 0.75rem;
    margin-top: 1rem;
  }
</style>

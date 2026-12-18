<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api/client";
  import type { components } from "$lib/api/schema";
  import { travelDecision, travelDraft } from "$lib/applications/travel";

  type Request = components["schemas"]["TravelReimbursement"];
  const endpoint = "/api/hackathons/{slug}/applications/{user_id}/travel-reimbursement";

  let { slug, application, allowNew, busy = $bindable(false), reload }: {
    slug: string;
    application: components["schemas"]["Application"];
    allowNew: boolean;
    busy: boolean;
    reload: () => Promise<void>;
  } = $props();

  const params = $derived({ path: { slug, user_id: application.user_id } });
  let request = $state<Request | null>();
  let draft = $state(travelDraft(null));
  let error = $state("");
  let stale = $state(false);
  let saving = $state(false);
  let saved = $state(false);
  const closed = $derived(request && ["paid", "rejected", "denied", "withdrawn"].includes(request.status));

  function restore(value: Request | null) {
    request = value;
    draft = travelDraft(value);
  }

  async function load() {
    error = "";
    try {
      const result = await api.GET(endpoint, { params });
      if (result.data !== undefined) restore(result.data);
      else error = result.error?.message ?? "Couldn't load travel funding.";
    } catch {
      error = "Couldn't reach the server. Try again.";
    }
  }

  onMount(() => { void load(); });

  function edited() {
    saved = false;
    error = "";
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (busy || stale || request === undefined) return;

    edited();
    const decision = travelDecision(draft, application.version, request);
    if ("error" in decision) {
      error = decision.error;
      return;
    }

    busy = true;
    saving = true;
    try {
      const result = await api.PUT(endpoint, { params, body: decision.body });
      if (result.data) {
        restore(result.data);
        saved = true;
      } else {
        stale = result.error?.code === "stale_revision";
        error = Object.values(result.error?.fields ?? {})[0] ?? result.error?.message ?? "Couldn't save travel funding.";
      }
    } catch {
      error = "Couldn't confirm the save. Check your connection and reload before trying again.";
    } finally {
      busy = false;
      saving = false;
    }
  }
</script>

{#if request === undefined}
  {#if error}
    <p role="alert">{error}</p>
    <button type="button" class="secondary" onclick={load}>Retry loading travel funding</button>
  {:else if allowNew}
    <p role="status">Loading travel funding...</p>
  {/if}
{:else if request || allowNew}
  <form onsubmit={save} oninput={edited} novalidate>
    <fieldset disabled={busy || stale}>
      <legend>Travel funding</legend>
      {#if request}
        <div class="field wide"><span class="pill">Current decision: {request.status}</span></div>
      {:else}
        <label class="field wide confirm">
          <input type="checkbox" bind:checked={draft.requested} />
          I verified that this applicant requested travel funding.
        </label>
      {/if}
      {#if !closed}
        <div class="field wide">
          <label for="travel-status">Funding decision</label>
          <select id="travel-status" bind:value={draft.status}>
            <option value={request?.status === "pending" ? "pending" : ""} disabled>Choose a decision</option>
            <option value="partial">Partial funding</option>
            <option value="approved">Full approval</option>
            <option value="denied">Deny request</option>
          </select>
        </div>
        {#if draft.status === "partial"}
          <div class="field wide">
            <label for="travel-message">Message for the applicant</label>
            <textarea
              id="travel-message"
              aria-describedby="travel-hint"
              bind:value={draft.message}
              rows="3"
              required
              placeholder="We can cover half your round-trip train fare."
            ></textarea>
            <div class="hint" id="travel-hint">
              This text appears in the applicant's acceptance email if decision emails are enabled. Include the expense and what you can cover.
            </div>
          </div>
        {:else if draft.status === "approved"}
          <div class="field">
            <label for="travel-amount">Approved amount</label>
            <input id="travel-amount" inputmode="decimal" bind:value={draft.amount} placeholder="125.50" required />
          </div>
          <div class="field">
            <label for="travel-currency">Currency</label>
            <input id="travel-currency" bind:value={draft.currency} maxlength="3" placeholder="USD" required />
          </div>
        {:else if draft.status === "denied"}
          <div class="field wide warning">Denying this request closes it. You won't be able to change it here.</div>
        {/if}
        {#if application.decision_released_at}
          <div class="field wide warning">A decision was already released. Saving won't update or resend a previous email.</div>
        {/if}
        <div class="field wide actions">
          <button type="submit" disabled={busy || stale}>{saving ? "Saving..." : "Save travel funding"}</button>
          {#if !saved}<span class="hint">Saving does not send an email.</span>{/if}
        </div>
      {/if}
      {#if saved}<span class="field wide saved" role="status">Travel funding saved.</span>{/if}
    </fieldset>
    {#if error}<p role="alert">{error}</p>{/if}
    {#if stale}<button type="button" class="secondary" onclick={reload}>Reload application</button>{/if}
  </form>
{/if}

<style>
  form {
    margin-block: 1.5rem;
  }

  fieldset {
    min-width: 0;
  }

  .confirm, .actions {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }

  .actions {
    flex-wrap: wrap;
    margin-top: 1rem;
  }

  .hint, .warning {
    font-size: 0.925rem;
    line-height: 1.5;
    color: var(--text-muted);
  }

  .warning {
    margin-top: 0.75rem;
    color: var(--warning);
  }

  .saved {
    margin-top: 0.5rem;
  }
</style>

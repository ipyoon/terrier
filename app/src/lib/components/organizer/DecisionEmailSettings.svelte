<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api/client";
  import type { components } from "$lib/api/schema";

  type Configuration = components["schemas"]["DecisionEmailConfiguration"];
  type Outcome = "accepted" | "waitlisted" | "rejected";

  let { slug, name }: { slug: string; name: string } = $props();
  let configuration = $state<Configuration>();
  let outcome = $state<Outcome>("accepted");
  let saving = $state(false);
  let loading = $state(true);
  let canManage = $state(true);
  let error = $state("");
  let saved = $state("");
  let errors = $state<Record<string, string>>({});
  let template = $derived(configuration?.settings[outcome]);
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

  onMount(() => { void load(); });

  function edited() {
    saved = "";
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
          <textarea id="decision-email-message" bind:value={template.message} oninput={edited} required rows="6" maxlength="10000"></textarea>
          {#if errors[`${outcome}.message`]}<p role="alert">{errors[`${outcome}.message`]}</p>{/if}
          <p class="hint">Use <code>{'{hackathon}'}</code> to insert the hackathon name.</p>
        </div>
        <div class="preview" aria-label="Email preview">
          <h3>Preview</h3>
          <p class="subject">{render(template.subject)}</p>
          <div class="message">{render(template.message)}</div>
          {#if outcome === "accepted"}
            <p class="hint">A confirmation deadline is included when one applies.</p>
          {/if}
          <p class="link">Open your application: {applicationUrl}</p>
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

  .subject {
    font-weight: 600;
    padding-bottom: 0.75rem;
    border-bottom: 1px solid var(--border, #dedede);
  }

  .message {
    white-space: pre-wrap;
    line-height: 1.5;
  }

  .hint, .link {
    font-size: 0.875rem;
  }

  .hint {
    margin-block: 0.5rem 0;
  }

  @media (max-width: 720px) {
    .columns {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>

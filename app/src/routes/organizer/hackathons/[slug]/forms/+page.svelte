<script lang="ts">
  import { goto, invalidateAll } from "$app/navigation";
  import { page } from "$app/state";
  import type { ListedForm } from "$lib/applications/forms";
  import {
    audienceLabels,
    emptySettings,
    kindLabels,
    saveForm,
    toForm,
  } from "$lib/components/organizer/form-settings";
  import FormSettingsFields from "$lib/components/organizer/FormSettings.svelte";
  import type { PageProps } from "./$types";

  let { data }: PageProps = $props();

  const slug = $derived(page.params.slug ?? "");
  const base = $derived(`/organizer/hackathons/${slug}`);

  let creating = $state(false);
  let draft = $state(emptySettings());
  let errors = $state<Record<string, string>>({});
  let problem = $state<string | null>(null);
  let working = $state(false);

  /** Saves a change to the list of forms, returning whether it was saved. */
  async function change(...args: Parameters<typeof saveForm>) {
    if (working) return false;
    working = true;
    problem = null;
    errors = {};

    try {
      const result = await saveForm(...args);

      if (!result.problem) return true;

      const { status, code, message, fields } = result.problem;

      if (status === 422) {
        errors = fields;
      } else if (code === "stale_revision") {
        await invalidateAll();
        problem = "Someone else changed this hackathon. The latest forms are shown; try again.";
      } else {
        problem =
          status === 403 ? "You don't have permission to edit forms." : (message ?? "Couldn't save. Try again.");
      }
    } catch {
      problem = "Couldn't reach the server. Check your connection and try again.";
    } finally {
      working = false;
    }

    return false;
  }

  async function create(event: SubmitEvent) {
    event.preventDefault();
    const form = toForm(draft, { form_schema: { sections: [] }, file_fields: {} });

    // Saving replaces a form with the same slug, so a new form needs its own.
    if (data.list.forms.some((other) => other.slug === form.slug)) {
      errors = { slug: "Another form already uses this slug." };

      return;
    }

    if (await change(slug, data.list, form.slug, form)) await goto(`${base}/forms/${form.slug}/`);
  }

  async function remove(form: ListedForm) {
    if (!confirm(`Delete "${form.title}"? This can't be undone.`)) return;
    if (await change(slug, data.list, form.slug, null)) await invalidateAll();
  }

  const formatTime = (iso: string) =>
    new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

  function schedule({ opens_at: opens, closes_at: closes }: ListedForm) {
    const parts = [opens && `Opens ${formatTime(opens)}`, closes && `Closes ${formatTime(closes)}`].filter(Boolean);
    return parts.length > 0 ? parts.join(". ") : "Always open";
  }
</script>

<div class="heading">
  <h1>Forms</h1>
  {#if data.list.can_edit && !creating}
    <button type="button" onclick={() => (creating = true)}>New form</button>
  {/if}
</div>
<p class="muted">
  Extra forms for applicants, attendees, judges, sponsors or organizers. The hackathon application has its own tab.
</p>

{#if problem}<p role="alert">{problem}</p>{/if}

{#if creating}
  <form onsubmit={create} novalidate>
    <FormSettingsFields bind:settings={draft} {errors} mode="create" />
    <div class="buttons">
      <button type="submit" disabled={working}>{working ? "Creating..." : "Create and add questions"}</button>
      <button
        type="button"
        class="secondary"
        disabled={working}
        onclick={() => {
          creating = false;
          draft = emptySettings();
          errors = {};
        }}
      >
        Cancel
      </button>
    </div>
  </form>
{/if}

{#if !data.list.can_edit}
  <p role="status">Only application managers and admins can view and edit forms.</p>
{:else if data.list.forms.length === 0}
  <p role="status">No extra forms yet.</p>
{:else}
  <ul>
    {#each data.list.forms as form (form.slug)}
      <li>
        <h2>{form.title}</h2>
        <dl>
          <dt>Type</dt>
          <dd>{kindLabels[form.kind]}</dd>
          <dt>Filled in by</dt>
          <dd>{form.audience.map((audience) => audienceLabels[audience]).join(", ")}</dd>
          <dt>When</dt>
          <dd>{schedule(form)}</dd>
          <dt>Link</dt>
          <dd><a href={`/hackathons/${slug}/forms/${form.slug}/`}>/hackathons/{slug}/forms/{form.slug}/</a></dd>
        </dl>
        <div class="buttons">
          <a class="action" href={`${base}/forms/${form.slug}/`}>Edit<span class="visually-hidden"> {form.title}</span></a>
          <a class="action" href={`${base}/applications/?form=${form.slug}`}>
            Responses<span class="visually-hidden"> to {form.title}</span>
          </a>
          <button type="button" class="danger" disabled={working} onclick={() => void remove(form)}>
            Delete<span class="visually-hidden"> {form.title}</span>
          </button>
        </div>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .heading,
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
  }

  .heading {
    justify-content: space-between;
  }

  .muted {
    color: var(--text-muted);
  }

  form {
    margin-bottom: 2rem;
  }

  ul {
    display: grid;
    gap: 1.5rem;
    margin: 1.5rem 0 0;
    padding: 0;
    list-style: none;
  }

  li {
    padding: 1.5rem 2rem 2rem;
    border-radius: var(--radius-lg);
    background: var(--card);
  }

  h2 {
    margin: 0 0 1rem;
    font-size: 1.25rem;
  }

  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.5rem 1.5rem;
    margin: 0 0 1rem;
  }

  dt {
    color: var(--text-muted);
    font-weight: 600;
  }

  dd {
    min-width: 0;
    margin: 0;
    overflow-wrap: anywhere;
  }

  dd a {
    color: var(--text);
  }

  .action {
    display: inline-flex;
    align-items: center;
    min-height: 2.75rem;
    color: var(--accent);
    font-weight: 600;
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>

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
  <h1>Other forms</h1>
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
          <button type="button" class="quiet danger" disabled={working} onclick={() => void remove(form)}>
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

  li .buttons {
    gap: 0 1.25rem;
    margin-top: -0.375rem;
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
    margin: 2rem 0 0;
    padding: 0;
    border-bottom: 1px solid var(--border);
    list-style: none;
  }

  /* The gradient line draws across a form's top edge on hover and keyboard focus. */
  li {
    display: grid;
    grid-template-columns: minmax(10rem, 1fr) minmax(0, 2fr) auto;
    gap: 1rem 2rem;
    align-items: start;
    padding: 1.75rem 0;
    border-top: 1px solid var(--border);
    background: var(--brand-gradient) top left / 0 2px no-repeat;
    transition: background-size 0.5s var(--ease);
  }

  li:hover,
  li:focus-within {
    background-size: 100% 2px;
  }

  h2 {
    margin: 0;
    font-size: 1.5rem;
    line-height: 1.2;
    overflow-wrap: anywhere;
  }

  @media (max-width: 52rem) {
    li {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.5rem 1.5rem;
    margin: 0;
  }

  dt {
    color: var(--text-muted);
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
    min-height: 2.5rem;
    color: var(--text);
    font-weight: 500;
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

<script lang="ts">
  import { page } from "$app/state";
  import { onMount } from "svelte";
  import type { components } from "$lib/api/schema";
  import ApplicantPage from "$lib/applications/ApplicantPage.svelte";
  import {
    applicationForm,
    concernsMe,
    isOpen,
    listForms,
    otherForm,
    statusPill,
    type FillableForm,
    type FormKind,
    type ListedForm,
  } from "$lib/applications/forms";
  import { fetchApplication, fetchHackathon, OFFLINE } from "$lib/applications/requests";
  import { loadSession, loginUrl } from "$lib/auth";

  type Schemas = components["schemas"];

  type Entry = {
    href: string;
    title: string;
    description: string;
    kind: FormKind;
    rules: FillableForm;
    response?: { status?: string | null; attendance_status?: string | null };
  };

  const slug = $derived(page.params.slug ?? "");

  let loading = $state(true);
  let problem = $state<string | null>(null);
  let signedOut = $state(false);
  let settings = $state.raw<Schemas["Settings"]>();
  let entries = $state.raw<Entry[]>([]);
  const now = Date.now();

  function applicationEntry(saved: Schemas["Settings"], application: Schemas["Application"] | null): Entry {
    return {
      href: `/hackathons/${slug}/apply/`,
      title: "Hacker application",
      description: `Apply to ${saved.name}.`,
      kind: "decision",
      rules: applicationForm(saved),
      response: application ?? undefined,
    };
  }

  function formEntry(form: ListedForm): Entry {
    return {
      href: `/hackathons/${slug}/forms/${form.slug}/`,
      title: form.title,
      description: form.description ?? "",
      kind: form.kind,
      rules: otherForm(form),
      response: form.response ?? undefined,
    };
  }

  onMount(() => void load());

  async function load() {
    try {
      const session = await loadSession();

      if (!session) {
        const found = await fetchHackathon(slug);
        settings = found.hackathon?.settings;
        problem = found.message;
        signedOut = found.hackathon !== null;

        return;
      }

      const [applied, listed] = await Promise.all([fetchApplication(slug, session.user.id), listForms(slug)]);

      if (applied.hackathon === null || listed.data === undefined) {
        problem = applied.message ?? listed.error?.message ?? "Couldn't load your forms. Try again.";

        return;
      }

      settings = applied.hackathon.settings;
      entries = listed.data.forms.filter((form) => concernsMe(form, now)).map((form) => formEntry(form));

      if (listed.data.can_apply) entries = [applicationEntry(settings, applied.application), ...entries];
    } catch {
      problem = OFFLINE;
    } finally {
      loading = false;
    }
  }

  function progress({ response, kind, rules }: Entry) {
    if (response) return statusPill(response, kind);
    return { label: isOpen(rules, now) ? "Not started" : "Closed", kind: "neutral" };
  }

  function action({ response, rules }: Entry) {
    if (!isOpen(rules, now)) return response ? "View" : null;
    if (!response) return "Start";
    return response.status === null || response.status === undefined ? "Continue" : "View";
  }

  function deadline({ rules }: Entry) {
    if (rules.closesAt === null) return null;
    const at = new Date(rules.closesAt).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
    return `${isOpen(rules, now) ? "Closes" : "Closed"} ${at}.`;
  }
</script>

<svelte:head>
  <title>{settings ? `Forms: ${settings.name}` : "Forms"}</title>
</svelte:head>

<ApplicantPage hackathonName={settings?.name}>
  <div class="sheet">
    <h1>Your forms</h1>
    {#if loading}
      <p role="status">Loading your forms...</p>
    {:else if problem}
      <p role="alert">{problem}</p>
    {:else if signedOut}
      <p>You're signed out. <a href={loginUrl()} rel="external">Sign in</a> to see your forms.</p>
    {:else if entries.length === 0}
      <p>There are no forms for you to fill in right now.</p>
    {:else}
      <ul>
        {#each entries as entry (entry.href)}
          {@const pill = progress(entry)}
          {@const label = action(entry)}
          {@const closes = deadline(entry)}
          <li>
            <div class="entry-head">
              <h2>{entry.title}</h2>
              <span class="pill {pill.kind}">{pill.label}</span>
            </div>
            {#if entry.description}<p>{entry.description}</p>{/if}
            {#if closes}<p class="muted">{closes}</p>{/if}
            {#if label}
              <a href={entry.href}>{label}<span class="visually-hidden"> {entry.title}</span></a>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</ApplicantPage>

<style>
  ul {
    margin: 1.5rem 0 0;
    padding: 0;
    list-style: none;
  }

  li {
    padding: 1.25rem 0;
    border-top: 1px solid var(--border);
  }

  li:last-child {
    padding-bottom: 0;
  }

  .entry-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem 1rem;
  }

  h2 {
    margin: 0;
    font-size: 1.125rem;
  }

  li p {
    margin: 0.5rem 0 0;
    white-space: pre-line;
  }

  li a {
    display: inline-flex;
    align-items: center;
    min-height: 2.75rem;
    color: var(--accent);
    font-weight: 600;
  }

  .muted {
    color: var(--text-muted);
    font-size: 0.875rem;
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

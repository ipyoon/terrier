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
    statusLabel,
    type FillableForm,
    type FormKind,
    type ListedForm,
  } from "$lib/applications/forms";
  import { fetchApplication, fetchHackathon, OFFLINE } from "$lib/applications/requests";
  import { loadSession, loginUrl } from "$lib/auth";
  import Hero from "$lib/components/art/Hero.svelte";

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
    if (response) return statusLabel(response, kind);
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
  <Hero>
    <h1>Your forms</h1>
    {#if loading}
      <p role="status">Loading your forms...</p>
    {:else if problem}
      <p role="alert">{problem}</p>
    {:else if signedOut}
      <p>You're signed out. Sign in to see your forms.</p>
      <a class="button" href={loginUrl()} rel="external">Sign in</a>
    {:else if entries.length === 0}
      <p>There are no forms for you to fill in right now.</p>
    {:else if settings}
      <p>Everything {settings.name} needs from you.</p>
    {/if}
  </Hero>

  {#if entries.length > 0}
    <ul>
      {#each entries as entry (entry.href)}
        {@const progressLabel = progress(entry)}
        {@const label = action(entry)}
        {@const closes = deadline(entry)}
        <li class:open={label}>
          <div>
            <h2>
              {#if label}<a href={entry.href}>{entry.title}</a>{:else}{entry.title}{/if}
            </h2>
            {#if entry.description}<p>{entry.description}</p>{/if}
          </div>
          <div class="standing">
            <span class="status-label {progressLabel.kind}">{progressLabel.label}</span>
            {#if closes}<p>{closes}</p>{/if}
          </div>
          <span class="action" aria-hidden="true">{label ?? ""}</span>
        </li>
      {/each}
    </ul>
  {/if}
</ApplicantPage>

<style>
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* The whole row opens the form. The gradient line draws along its lower edge on hover and focus. */
  li {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, 1fr) 13rem 5rem;
    gap: 0.75rem 2rem;
    align-items: baseline;
    padding: 1.75rem 0;
    border-bottom: 1px solid var(--border);
  }

  li::after {
    position: absolute;
    inset: auto 0 -1px;
    height: 2px;
    background: var(--brand-gradient);
    content: "";
    transform: scaleX(0);
    transform-origin: left;
    transition: transform 0.5s var(--ease);
  }

  .open:hover::after,
  .open:focus-within::after {
    transform: scaleX(1);
  }

  h2 {
    margin: 0;
    font-size: 1.625rem;
    overflow-wrap: anywhere;
  }

  h2 a {
    color: var(--text);
    text-decoration: none;
  }

  h2 a::before {
    position: absolute;
    inset: 0;
    z-index: 1;
    content: "";
  }

  h2 a:focus-visible {
    outline: none;
  }

  h2 a:focus-visible::before {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }

  li p {
    margin: 0.375rem 0 0;
    color: var(--text-muted);
    white-space: pre-line;
  }

  .standing p {
    font-size: 0.875rem;
  }

  .action {
    color: var(--accent);
    font-weight: 500;
    text-align: right;
    transition: transform 0.4s var(--ease);
  }

  .open:hover .action {
    transform: translateX(-0.375rem);
  }

  @media (max-width: 48rem) {
    li {
      grid-template-columns: minmax(0, 1fr) auto;
    }

    li > :first-child {
      grid-column: 1 / -1;
    }
  }
</style>

<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api/client";
  import type { PageProps } from "./$types";

  let { data }: PageProps = $props();
  const hackathon = $derived(data.hackathon);
  const settings = $derived(hackathon.settings);

  const deadlines = $derived([
    { label: "Applications close", at: settings.application_deadline },
    { label: "Teams lock", at: settings.team_formation_deadline },
    { label: "Submissions close", at: settings.submission_deadline },
  ]);

  // Which stage the event is in, worked out from the deadlines.
  function phaseFor(now: Date) {
    if (now < new Date(settings.application_deadline)) return "Applications open";

    if (now < new Date(settings.team_formation_deadline)) return "Teams forming";

    if (now < new Date(settings.submission_deadline)) return "Submissions open";

    return "Submissions closed";
  }

  let now = $state(Date.now());

  /** The first deadline still ahead, which the current stage runs up to. */
  const upcoming = $derived(deadlines.findIndex(({ at }) => new Date(at).getTime() > now));

  function stage(index: number) {
    if (upcoming === -1 || index < upcoming) return "past";
    return index === upcoming ? "current" : "ahead";
  }
  const phase = $derived(phaseFor(new Date(now)));

  onMount(() => {
    const timer = setInterval(() => (now = Date.now()), 1_000);

    return () => clearInterval(timer);
  });

  // "in 6 days", "2 hours ago", in the organizer's language.
  const relative = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });

  function fromNow(iso: string) {
    const minutes = Math.round((new Date(iso).getTime() - now) / 60_000);

    if (Math.abs(minutes) < 60) return relative.format(minutes, "minute");
    const hours = Math.round(minutes / 60);

    if (Math.abs(hours) < 48) return relative.format(hours, "hour");

    return relative.format(Math.round(hours / 24), "day");
  }

  const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

  let total = $state<number | null>(null);
  let byStatus = $state<Record<string, number>>({});
  let applicationsError = $state("");
  let retry = $state<(() => void) | undefined>();

  $effect(() => {
    const slug = hackathon.slug;
    const request = new AbortController();
    retry = () => void loadApplications(slug, request.signal);
    void loadApplications(slug, request.signal);

    return () => request.abort();
  });

  async function loadApplications(slug: string, signal: AbortSignal) {
    total = null;
    byStatus = {};
    applicationsError = "";

    try {
      const { data: list, response } = await api.GET("/api/hackathons/{slug}/applications", {
        params: { path: { slug } },
        signal,
      });

      if (signal.aborted) return;

      if (!list) {
        applicationsError =
          response.status === 403 ? "You don't have access to applications." : "Couldn't load applications.";

        return;
      }

      const counts: Record<string, number> = {};

      for (const application of list.applications) {
        const status = application.status ?? "status hidden";
        counts[status] = (counts[status] ?? 0) + 1;
      }

      total = list.applications.length;
      byStatus = counts;
    } catch {
      if (!signal.aborted) applicationsError = "Couldn't load applications.";
    }
  }
</script>

<span class="status-label">{phase}</span>
<h1>{settings.name}</h1>

<section aria-labelledby="deadlines">
  <h2 id="deadlines" class="visually-hidden">Deadlines</h2>
  <ol class="timeline">
    {#each deadlines as deadline, index (deadline.label)}
      <li class={stage(index)}>
        <span>{deadline.label}</span>
        <strong>{fromNow(deadline.at)}</strong>
        <span class="muted">{dateFormat.format(new Date(deadline.at))}</span>
      </li>
    {/each}
  </ol>
  <a href={`/organizer/hackathons/${hackathon.slug}/settings/`}>Edit deadlines</a>
</section>

<section class="ledger applications">
  <h2>Applications you can view</h2>
  <div class="wide">
    {#if applicationsError}
      <p class="muted" role="alert">{applicationsError}</p>
      <button type="button" onclick={retry}>Try again</button>
    {:else if total === null}
      <p class="muted" role="status">Loading...</p>
    {:else}
      <p class="stat">{total}</p>
      {#if total === 0}
        <p class="muted">No applications are visible to you.</p>
      {:else}
        <ul>
          {#each Object.entries(byStatus) as [status, count] (status)}
            <li><span class="status">{status}</span><strong>{count}</strong></li>
          {/each}
        </ul>
      {/if}
    {/if}
  </div>
</section>

<style>
  h1 {
    margin: 0.75rem 0 3rem;
    font-size: clamp(2.5rem, 5.5vw, 4rem);
    line-height: 1.05;
    letter-spacing: -0.02em;
    overflow-wrap: anywhere;
  }

  /* Each stage is a stretch of line: solid once past, the gradient while it runs, pale when ahead. */
  .timeline {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 1.5rem;
    margin: 0 0 1rem;
    padding: 0;
    list-style: none;
  }

  .timeline li {
    position: relative;
    display: grid;
    gap: 0.125rem;
    padding-top: 1.25rem;
    color: var(--text-muted);
  }

  .timeline li::before {
    position: absolute;
    inset: 0 0 auto;
    height: 3px;
    background: var(--border);
    content: "";
  }

  .timeline .past::before {
    background: var(--text);
  }

  .timeline .current::before {
    background: var(--brand-gradient);
  }

  @media (prefers-reduced-motion: no-preference) {
    .timeline .current::before {
      transform-origin: left;
      animation: run 1s 0.15s var(--ease) both;
    }
  }

  @keyframes run {
    from {
      transform: scaleX(0);
    }
  }

  .timeline strong {
    font-size: 1.75rem;
    font-weight: 700;
    line-height: 1.2;
    letter-spacing: -0.01em;
  }

  .timeline .current {
    color: var(--text);
  }

  .applications {
    margin-top: 3rem;
  }

  .applications .stat {
    margin: 0 0 1.5rem;
    color: var(--text);
    font-size: 5rem;
    font-weight: 700;
    line-height: 0.9;
    letter-spacing: -0.03em;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  ul li {
    display: flex;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.625rem 0;
    border-top: 1px solid var(--border);
  }

  .status {
    text-transform: capitalize;
  }

  .muted,
  .applications .muted {
    margin: 0 0 0.75rem;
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

  @media (max-width: 40rem) {
    .timeline {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>

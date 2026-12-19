<script lang="ts">
  import type { Snippet } from "svelte";
  import { page } from "$app/state";
  import Brand from "$lib/components/Brand.svelte";
  import scottylabsDog from "$lib/assets/scottylabs-dog-only.svg";

  let { children }: { children: Snippet } = $props();
  // Tabs only show on pages for a specific hackathon (/organizer/hackathons/<slug>/...).
  const slug = $derived(page.params.slug);
  const base = $derived(`/organizer/hackathons/${slug}`);

  const tabs = $derived([
    { label: "Overview", href: `${base}/`, exact: true },
    { label: "Settings", href: `${base}/settings/`, exact: false },
    { label: "Application form", href: `${base}/form/`, exact: false },
    { label: "Applications", href: `${base}/applications/`, exact: false },
    { label: "Other forms", href: `${base}/forms/`, exact: false },
  ]);

  function isActive(href: string, exact: boolean) {
    // Responses to another form use the applications pages, but belong to the Other forms tab.
    const path = page.url.searchParams.has("form") ? `${base}/forms/` : page.url.pathname;

    return exact ? path === href : path.startsWith(href);
  }
</script>

<div class="organizer">
  <header class="topbar">
    <div class="container">
      <div class="brand-row">
        <Brand section="Organizer" />
        <img class="mascot" class:alone={!slug} src={scottylabsDog} alt="" />
      </div>
      {#if slug}
        <nav aria-label="Organizer pages">
          {#each tabs as tab (tab.href)}
            <a href={tab.href} aria-current={isActive(tab.href, tab.exact) ? "page" : undefined}>
              {tab.label}
              {#if isActive(tab.href, tab.exact)}<span class="marker"></span>{/if}
            </a>
          {/each}
        </nav>
      {/if}
    </div>
  </header>

  <main class="container content">
    {@render children()}
  </main>
</div>

<style>
  .container {
    box-sizing: border-box;
    max-width: 72rem;
    margin: 0 auto;
    padding-inline: 2rem;
  }

  .topbar {
    border-bottom: 1px solid var(--border-strong);
    view-transition-name: topbar;
  }

  .topbar .container {
    position: relative;
    padding-top: 1.75rem;
  }

  .brand-row {
    margin-bottom: 1.25rem;
  }

  /* The dog stands on the header's line. */
  .mascot {
    position: absolute;
    right: 2rem;
    bottom: -1px;
    display: block;
    width: auto;
    height: 4rem;
    transform-origin: 30% 100%;
    transition: transform 0.4s cubic-bezier(0.3, 1.6, 0.5, 1);
  }

  .mascot:hover {
    transform: rotate(-5deg);
  }

  nav {
    display: flex;
    flex-wrap: wrap;
    gap: 0 1.75rem;
    padding-right: 6rem;
  }

  nav a {
    position: relative;
    padding: 0.25rem 0 0.75rem;
    color: var(--text-muted);
    text-decoration: none;
    transition: color 0.2s;
  }

  nav a:hover,
  nav a[aria-current="page"] {
    color: var(--text);
  }

  nav a[aria-current="page"] {
    font-weight: 500;
  }

  .marker {
    position: absolute;
    inset: auto 0 -1px;
    height: 3px;
    background: var(--brand-gradient);
    view-transition-name: tab-marker;
  }

  .content {
    padding-block: 2.5rem 5rem;
    view-transition-name: page;
  }

  @media (max-width: 40rem) {
    .container {
      padding-inline: 1rem;
    }

    .topbar .container {
      padding-top: 1.25rem;
    }

    .mascot {
      right: 1rem;
      height: 3rem;
    }

    /* The tabs take the width, so the dog stands beside the name instead. */
    .mascot:not(.alone) {
      top: 0.75rem;
      bottom: auto;
      height: 2.5rem;
    }

    nav {
      gap: 0 1.25rem;
      padding-right: 0;
    }

    .content {
      padding-top: 1.5rem;
    }
  }

  /* A titled block of a page: its name on the left, its contents on the right, a line above. */
  .organizer :global(.ledger) {
    position: relative;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0 2.5rem;
    padding: 1.75rem 0 2.75rem 17rem;
    border-top: 1px solid var(--border);
  }

  .organizer :global(.ledger.three) {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }

  .organizer :global(.ledger > legend),
  .organizer :global(.ledger > h2) {
    position: absolute;
    top: 1.75rem;
    left: 0;
    box-sizing: border-box;
    width: 15rem;
    margin: 0;
    font-family: var(--font-heading);
    font-size: 1.25rem;
    font-weight: 700;
    line-height: 1.3;
  }

  .organizer :global(.ledger > .wide),
  .organizer :global(.ledger > p) {
    grid-column: 1 / -1;
  }

  .organizer :global(:where(label)) {
    display: block;
    margin-top: 1.25rem;
    font-weight: 500;
  }

  .organizer :global(.ledger > div > label:first-child) {
    margin-top: 0;
  }

  .organizer :global(.ledger > div) {
    margin-bottom: 1.5rem;
  }

  .organizer :global(.ledger > p),
  .organizer :global(.ledger > .field > p),
  .organizer :global([role="alert"]) {
    margin: 0.375rem 0 0;
    color: var(--error);
    font-size: 0.875rem;
  }

  .organizer :global(small) {
    display: block;
    margin-top: 0.375rem;
    color: var(--text-muted);
    font-size: 0.875rem;
  }

  .organizer :global(#slug) {
    font-family: var(--font-mono);
  }

  /* Links that lead back up a level sit above the title. */
  .organizer :global(.back) {
    color: var(--text-muted);
    text-decoration: none;
  }

  .organizer :global(.back:hover) {
    color: var(--text);
    text-decoration: underline;
  }

  /* Toast: short message pinned to the top of the screen. */
  .organizer :global(.toast) {
    position: fixed;
    top: 1.5rem;
    left: 50%;
    z-index: 10;
    transform: translateX(-50%);
    margin: 0;
    padding: 0.75rem 1.5rem;
    border-radius: var(--radius);
    background: var(--text) var(--brand-gradient) bottom left / 100% 2px no-repeat;
    color: var(--bg);
    font-size: 1rem;
    font-weight: 500;
    box-shadow: var(--shadow);
    animation: toast-in 0.4s var(--ease);
  }

  .organizer :global(.toast.error) {
    background: var(--error);
    color: var(--on-error);
  }

  @keyframes -global-toast-in {
    from {
      opacity: 0;
      transform: translate(-50%, -1rem);
    }
  }

  /* Centered pop-up with a dimmed background. */
  .organizer :global(dialog) {
    border: 0;
    border-radius: var(--radius);
    background: var(--bg);
    color: var(--text);
    box-shadow: var(--shadow);
  }

  .organizer :global(dialog[open]) {
    animation: dialog-in 0.3s var(--ease);
  }

  .organizer :global(dialog::backdrop) {
    background: var(--backdrop);
  }

  @keyframes -global-dialog-in {
    from {
      opacity: 0;
      transform: translateY(0.75rem);
    }
  }

  .organizer :global(dialog.modal) {
    max-width: 28rem;
    padding: 2rem;
  }

  .organizer :global(dialog.modal h2) {
    margin: 0 0 0.5rem;
    font-size: 1.25rem;
  }

  .organizer :global(dialog.modal p) {
    margin: 0 0 1.5rem;
    color: var(--text-muted);
  }

  .organizer :global(.actions) {
    display: flex;
    justify-content: flex-end;
    gap: 0.75rem;
  }

  @media (max-width: 52rem) {
    .organizer :global(.ledger) {
      padding: 1.5rem 0 2rem;
    }

    .organizer :global(.ledger > legend),
    .organizer :global(.ledger > h2) {
      position: static;
      float: left;
      grid-column: 1 / -1;
      width: auto;
      margin-bottom: 1rem;
    }
  }

  @media (max-width: 40rem) {
    .organizer :global(.ledger),
    .organizer :global(.ledger.three) {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>

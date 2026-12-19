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
    { label: "Forms", href: `${base}/forms/`, exact: false },
  ]);

  function isActive(href: string, exact: boolean) {
    // Responses to another form use the applications pages, but belong to the Forms tab.
    const path = page.url.searchParams.has("form") ? `${base}/forms/` : page.url.pathname;

    return exact ? path === href : path.startsWith(href);
  }
</script>

<div class="organizer">
  <div class="container">
    <header class="topbar">
      <div class="brand-row">
        <Brand section="Organizer" />
        <img class="mascot" src={scottylabsDog} alt="" />
      </div>
      {#if slug}
        <nav aria-label="Organizer pages">
          {#each tabs as tab (tab.href)}
            <a href={tab.href} aria-current={isActive(tab.href, tab.exact) ? "page" : undefined}>
              {tab.label}
            </a>
          {/each}
        </nav>
      {/if}
    </header>

    <main class="content">
      {@render children()}
    </main>
  </div>
</div>

<style>
  .organizer {
    padding: 2rem;
  }

  .container {
    max-width: 67.5rem;
    margin: 0 auto;
  }

  /* Header with the ScottyLabs gradient as its bottom line. */
  .topbar {
    margin-bottom: 2rem;
    padding-bottom: 2px;
    background: var(--brand-gradient) bottom / 100% 2px no-repeat;
  }

  .brand-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    margin-bottom: 0.75rem;
  }

  .mascot {
    display: block;
    height: 4rem;
    width: auto;
  }

  nav {
    display: flex;
    flex-wrap: wrap;
    gap: 1.5rem;
  }

  nav a {
    padding: 0 0 0.75rem;
    color: var(--text-muted);
    text-decoration: none;
  }

  nav a:hover {
    color: var(--text);
  }

  nav a[aria-current="page"] {
    background: var(--brand-gradient) bottom / 100% 3px no-repeat;
    color: var(--text);
    font-weight: 600;
  }

  @media (max-width: 30rem) {
    .organizer {
      padding: 1rem;
    }

    .mascot {
      display: none;
    }

    nav {
      gap: 0 1rem;
    }
  }

  /* Form sections are gray rounded cards with fields in two columns. */
  .organizer :global(fieldset) {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0 1.5rem;
    margin: 0 0 1.5rem;
    padding: 1.5rem 2rem 2rem;
    border: none;
    border-radius: var(--radius-lg);
    background: var(--card);
  }

  .organizer :global(fieldset.three) {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }

  .organizer :global(legend) {
    float: left;
    grid-column: 1 / -1;
    margin: 0 0 0.5rem;
    padding: 0;
    font-family: var(--font-heading);
    font-size: 1.25rem;
    font-weight: 700;
  }

  .organizer :global(.field.wide),
  .organizer :global(fieldset > p) {
    grid-column: 1 / -1;
  }

  .organizer :global(label) {
    display: block;
    margin-top: 0.75rem;
    font-weight: 500;
  }

  .organizer :global(fieldset p),
  .organizer :global([role="alert"]) {
    margin: 0.25rem 0 0;
    color: var(--error);
    font-size: 0.875rem;
  }

  .organizer :global(#slug) {
    font-family: var(--font-mono);
  }

  /* Destructive actions: separated and outlined in red. */
  .organizer :global(.danger-zone) {
    margin-top: 3rem;
    padding: 1.5rem 2rem 2rem;
    border: 1px solid var(--error);
    border-radius: var(--radius-lg);
  }

  .organizer :global(.danger-zone h2) {
    margin: 0 0 0.5rem;
    font-size: 1.25rem;
  }

  .organizer :global(.danger-zone p) {
    margin: 0 0 1rem;
    color: var(--text-muted);
  }

  .organizer :global(button.danger) {
    border: 1px solid var(--error);
    background: transparent;
    color: var(--error);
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
    border-radius: 999px;
    background: var(--text);
    color: var(--bg);
    font-size: 1rem;
    font-weight: 600;
    box-shadow: var(--shadow);
  }

  .organizer :global(.toast.error) {
    background: var(--error);
    color: var(--on-error);
  }

  /* Centered pop-up with a dimmed background. */
  .organizer :global(dialog.modal) {
    max-width: 28rem;
    padding: 2rem;
    border: none;
    border-radius: var(--radius-lg);
    background: var(--bg);
    color: var(--text);
    font-family: var(--font-body);
  }

  .organizer :global(dialog.modal::backdrop) {
    background: var(--backdrop);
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

  /* Phones: one column, smaller dog. */
  @media (max-width: 40rem) {
    .organizer :global(fieldset),
    .organizer :global(fieldset.three) {
      grid-template-columns: minmax(0, 1fr);
    }

    .mascot {
      height: 3rem;
    }
  }
</style>
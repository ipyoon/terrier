<script lang="ts">
  import { page } from "$app/state";
  import ApplicantPage from "$lib/applications/ApplicantPage.svelte";
  import Hero from "$lib/components/art/Hero.svelte";

  const title = $derived(page.error?.message ?? "Something went wrong");
</script>

<svelte:head>
  <title>{title} | Terrier</title>
</svelte:head>

<ApplicantPage>
  <Hero letters={String(page.status)}>
    <p class="status">Error {page.status}</p>
    <h1>{title}</h1>
    {#if page.error?.detail}
      <p>{page.error.detail}</p>
    {/if}
    <div class="links">
      {#if page.status >= 500}
        <a class="button" href={page.url.pathname + page.url.search} data-sveltekit-reload>Try again</a>
        <a href="/">Back to home</a>
      {:else}
        <a class="button" href="/">Back to home</a>
      {/if}
    </div>
  </Hero>
</ApplicantPage>

<style>
  .status {
    margin: 0 0 0.75rem;
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-size: 0.875rem;
  }

  .links {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 1.25rem;
    margin-top: 1.75rem;
  }

  .links a:not(.button) {
    color: var(--text);
  }
</style>

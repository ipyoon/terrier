<!-- Page frame shared by applicant pages and the organizer's full preview, so the preview
     matches what applicants see. Content goes in `sheet` blocks. Blocks and form sections
     placed directly in the frame are separated by lines. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import Brand from "$lib/components/Brand.svelte";

  let {
    hackathonName,
    wide = false,
    actions,
    children,
  }: {
    hackathonName?: string;
    /** Room for a sidebar beside the content, as the step-by-step form uses. */
    wide?: boolean;
    /** Shown beside the hackathon's name, such as the sign-out button. */
    actions?: Snippet;
    children: Snippet;
  } = $props();
</script>

<div class="applicant" class:wide>
  <header class="topbar">
    <Brand section={hackathonName} />
    {@render actions?.()}
  </header>
  <main class="sheets">
    {@render children()}
  </main>
</div>

<style>
  .applicant {
    box-sizing: border-box;
    max-width: 64rem;
    margin: 0 auto;
    padding: 1.75rem 2rem 5rem;
  }

  .applicant.wide {
    max-width: 72rem;
  }

  .topbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.25rem 2rem;
    min-height: 2.75rem;
    view-transition-name: topbar;
  }

  .sheets {
    view-transition-name: page;
  }

  .sheets :global(.sheet),
  .sheets > :global(.form-section) {
    max-width: 44rem;
    margin: 0;
    padding: 2.5rem 0;
    border: 0;
  }

  .sheets > :global(.form-section) {
    border-top: 1px solid var(--border);
  }

  /* The hero already ends in a line. */
  .sheets > :global(.hero + .form-section) {
    border-top: 0;
  }

  .sheets :global(.row:last-child .field) {
    margin-bottom: 0;
  }

  @media (max-width: 40rem) {
    .applicant {
      padding: 1.25rem 1rem 3rem;
    }

    .sheets :global(.sheet),
    .sheets > :global(.form-section) {
      padding: 1.75rem 0;
    }
  }
</style>

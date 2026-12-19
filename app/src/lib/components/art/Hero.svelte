<!-- Opens a page with its title between drafting lines, standing on a rule. With `art`, the
     ScottyLabs dog stands on the same rule. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import Bark from "./Bark.svelte";

  let { art = true, letters, children }: {
    art?: boolean;
    /** Characters for the dog to bark, such as an error code. */
    letters?: string;
    children: Snippet;
  } = $props();
</script>

<div class="hero" class:art>
  <div class="copy">{@render children()}</div>
  {#if art}<div class="picture"><Bark {letters} /></div>{/if}
</div>

<style>
  .hero {
    display: grid;
    align-items: end;
    border-bottom: 1px solid var(--border-strong);
  }

  .hero.art {
    grid-template-columns: minmax(0, 1fr) minmax(0, 27rem);
    gap: 2rem;
  }

  .copy {
    position: relative;
    z-index: 0;
    align-self: center;
    padding: 3.5rem 0;
  }

  .copy :global(h1) {
    position: relative;
    width: fit-content;
    margin: 0 0 1.25rem;
    font-size: clamp(2.5rem, 5.5vw, 4rem);
    font-weight: 700;
    line-height: 1.05;
    letter-spacing: -0.02em;
    overflow-wrap: anywhere;
    text-wrap: balance;
  }

  .copy :global(h1:focus) {
    outline: none;
  }

  .copy :global(> p) {
    max-width: 34rem;
    margin: 0 0 1rem;
  }

  .copy :global(> .status-label) {
    margin-bottom: 1rem;
  }

  .copy :global(> .button),
  .copy :global(> button) {
    display: inline-block;
    margin-top: 0.5rem;
  }

  /* Drafting lines along the title's edges, as on scottylabs.org. They run off the left of the page. */
  .copy :global(h1)::before,
  .copy :global(h1)::after {
    position: absolute;
    z-index: -1;
    border: 0 solid var(--border);
    content: "";
    pointer-events: none;
  }

  .copy :global(h1)::before {
    inset: 0.08em -2rem 0 -100vw;
    border-block-width: 1px;
    transform-origin: left;
  }

  .copy :global(h1)::after {
    inset: -3.5rem 0 -2.5rem;
    border-inline-width: 1px;
    transform-origin: top;
  }

  .picture {
    margin-bottom: -1px;
  }

  @media (prefers-reduced-motion: no-preference) {
    .copy :global(h1)::before {
      animation: draw-across 0.9s cubic-bezier(0.65, 0, 0.2, 1) both;
    }

    .copy :global(h1)::after {
      animation: draw-down 0.7s 0.25s cubic-bezier(0.65, 0, 0.2, 1) both;
    }
  }

  @keyframes draw-across {
    from {
      transform: scaleX(0);
    }
  }

  @keyframes draw-down {
    from {
      transform: scaleY(0);
    }
  }

  @media (max-width: 48rem) {
    .hero.art {
      grid-template-columns: minmax(0, 1fr);
      gap: 0;
    }

    .copy {
      padding: 2.5rem 0 1.5rem;
    }

    /* No wider than the page's side padding, which would make it scroll sideways. */
    .copy :global(h1)::before {
      right: -1rem;
    }

    .picture {
      width: min(17rem, 80%);
      margin-left: auto;
    }
  }
</style>

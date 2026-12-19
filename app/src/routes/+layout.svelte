<script lang="ts">
  import { onNavigate } from "$app/navigation";
  import type { Snippet } from "svelte";
  import { prefersReducedMotion } from "svelte/motion";
  import scottylabsDog from "$lib/assets/scottylabs-dog-only.svg";
  import { scottylabsTheme, themeStyle } from "$lib/themes";

  let { children }: { children: Snippet } = $props();

  // Colors, fonts, and corner radius live in src/lib/themes/index.ts; change them there.
  const theme = scottylabsTheme;

  // Pages cross-fade and the tab marker slides. Browsers without view transitions just switch.
  onNavigate((navigation) => {
    if (!("startViewTransition" in document) || prefersReducedMotion.current) return;
    if (navigation.from?.url.pathname === navigation.to?.url.pathname) return;

    return new Promise((resolve) => {
      document.startViewTransition(async () => {
        resolve();
        // Rejects only when another click replaces this navigation, which starts its own.
        await navigation.complete.catch(() => undefined);
      });
    });
  });
</script>

<svelte:head>
  <link rel="icon" type="image/svg+xml" href={scottylabsDog} />
  {#each theme.fontsHrefs ?? [] as href (href)}
    <link rel="stylesheet" {href} />
  {/each}
</svelte:head>

<div class="app" style={themeStyle(theme)}>
  {@render children()}
</div>

<style>
  :global(body) {
    margin: 0;
  }

  .app {
    min-height: 100vh;
    background: var(--bg);
    color: var(--text);
    font-family: var(--font-body);
    line-height: 1.5;
  }

  /* Base styles use bare element selectors so any component's own styles override them. */
  :global(h1),
  :global(h2) {
    font-family: var(--font-heading);
    line-height: 1.2;
    letter-spacing: -0.01em;
    overflow-wrap: break-word;
    text-wrap: balance;
  }

  :global(h1) {
    font-size: 2.25rem;
  }

  :global(a) {
    color: var(--accent);
    text-decoration-thickness: 1px;
    text-underline-offset: 0.2em;
  }

  :global(a:hover) {
    text-decoration-thickness: 2px;
  }

  :global(fieldset) {
    min-inline-size: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  :global(legend) {
    padding: 0;
  }

  /* Inputs are a line to write on. Focus draws the gradient along it. */
  :global(input:not([type="checkbox"]):not([type="radio"])),
  :global(select),
  :global(textarea) {
    --line: 1px;
    --drawn: 0%;

    box-sizing: border-box;
    display: block;
    width: 100%;
    min-height: 2.75rem;
    margin-top: 0.125rem;
    padding: 0.5rem 0;
    border: 0;
    border-radius: 0;
    background:
      var(--focus-gradient) bottom left / var(--drawn) 2px no-repeat,
      linear-gradient(var(--border-strong), var(--border-strong)) bottom left / 100% var(--line) no-repeat;
    color: var(--text);
    font: inherit;
    transition: background-size 0.35s var(--ease);
  }

  /* The last two layers draw the arrow. */
  :global(select) {
    appearance: none;
    padding-right: 1.5rem;
    background:
      var(--focus-gradient) bottom left / var(--drawn) 2px no-repeat,
      linear-gradient(var(--border-strong), var(--border-strong)) bottom left / 100% var(--line) no-repeat,
      linear-gradient(45deg, transparent 50%, var(--text) 50%) right 0.5rem center / 0.375rem 0.375rem no-repeat,
      linear-gradient(315deg, transparent 50%, var(--text) 50%) right 0.125rem center / 0.375rem 0.375rem no-repeat;
  }

  /* Long answers need their area marked, not only its foot. */
  :global(textarea) {
    min-height: 5.5rem;
    margin-top: 0.5rem;
    padding: 0.625rem 0.75rem;
    border: 1px solid var(--border);
    border-bottom: 0;
  }

  :global(input:hover),
  :global(select:hover),
  :global(textarea:hover) {
    --line: 2px;
  }

  :global(input:focus),
  :global(select:focus),
  :global(textarea:focus) {
    --drawn: 100%;
  }

  :global(input:focus:not([type="checkbox"]):not([type="radio"])),
  :global(select:focus),
  :global(textarea:focus) {
    outline: none;
  }

  :global(input:read-only:not([type="checkbox"]):not([type="radio"])),
  :global(select:disabled),
  :global(textarea:read-only) {
    background: linear-gradient(var(--border), var(--border)) bottom left / 100% 1px no-repeat;
    opacity: 1;
  }

  :global(input[aria-invalid="true"]:not([type="checkbox"]):not([type="radio"])),
  :global(select[aria-invalid="true"]),
  :global(textarea[aria-invalid="true"]) {
    background: linear-gradient(var(--error), var(--error)) bottom left / 100% 2px no-repeat;
  }

  :global(::placeholder) {
    color: var(--text-muted);
    opacity: 1;
  }

  :global(input[type="checkbox"]),
  :global(input[type="radio"]) {
    width: 1.0625rem;
    height: 1.0625rem;
    accent-color: var(--accent);
  }

  :global(:focus-visible) {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }

  :global(button),
  :global(a.button) {
    box-sizing: border-box;
    min-height: 2.5rem;
    padding: 0.5rem 1.375rem;
    border: 1px solid var(--action);
    border-radius: 999px;
    background: var(--action);
    color: var(--on-action);
    font: inherit;
    font-weight: 500;
    line-height: 1.375;
    text-decoration: none;
    cursor: pointer;
    transition:
      background-color 0.2s,
      border-color 0.2s,
      color 0.2s,
      transform 0.2s var(--ease);
  }

  :global(button:hover:not(:disabled)),
  :global(a.button:hover) {
    border-color: var(--accent);
    background: var(--accent);
  }

  :global(button:active:not(:disabled)),
  :global(a.button:active) {
    transform: scale(0.97);
  }

  :global(button:disabled) {
    opacity: 0.4;
    cursor: not-allowed;
  }

  :global(button.secondary) {
    background: transparent;
    color: var(--text);
  }

  :global(button.secondary:hover:not(:disabled)) {
    border-color: var(--accent);
    background: transparent;
    color: var(--accent);
  }

  /* Minor actions read as text, so each page keeps one or two real buttons. */
  :global(button.quiet) {
    padding-inline: 0;
    border-color: transparent;
    border-radius: 0;
    background: linear-gradient(currentColor, currentColor) left calc(100% - 0.5rem) / 100% 1px no-repeat;
    color: var(--text);
    transition:
      background-size 0.3s var(--ease),
      color 0.2s;
  }

  :global(button.quiet:hover:not(:disabled)) {
    border-color: transparent;
    background: linear-gradient(currentColor, currentColor) right calc(100% - 0.5rem) / 0 1px no-repeat;
    color: var(--accent);
  }

  :global(button.danger) {
    border-color: var(--error);
    background: transparent;
    color: var(--error);
  }

  :global(button.danger:hover:not(:disabled)) {
    border-color: var(--error);
    background: var(--error);
    color: var(--on-error);
  }

  :global(button.quiet.danger) {
    border-color: transparent;
    background: none;
    color: var(--error);
  }

  :global(button.quiet.danger:hover:not(:disabled)) {
    background: linear-gradient(currentColor, currentColor) left calc(100% - 0.5rem) / 100% 1px no-repeat;
    color: var(--error);
  }

  :global([role="alert"]) {
    color: var(--error);
  }

  :global([role="status"]) {
    color: var(--text-muted);
  }

  :global(.saved) {
    color: var(--success);
  }

  /* Status labels such as "Accepted" or "Under review": a dot in the status color, then the words. */
  :global(.status-label) {
    display: inline-flex;
    align-items: baseline;
    gap: 0.5rem;
    color: var(--accent);
    font-weight: 500;
    white-space: nowrap;
  }

  :global(.status-label)::before {
    width: 0.5rem;
    height: 0.5rem;
    border-radius: 50%;
    background: currentColor;
    content: "";
  }

  :global(.status-label.success) {
    color: var(--success);
  }

  :global(.status-label.warning) {
    color: var(--warning);
  }

  :global(.status-label.rejected) {
    color: var(--error);
  }

  :global(.status-label.neutral) {
    color: var(--text-muted);
  }

  /* An open ring: nothing has happened yet, or nothing more can. */
  :global(.status-label.neutral)::before {
    box-sizing: border-box;
    border: 1.5px solid currentColor;
    background: none;
  }

  :global(::view-transition-group(*)) {
    animation-duration: 0.4s;
    animation-timing-function: cubic-bezier(0.2, 0.7, 0.2, 1);
  }

  :global(::view-transition-old(page)) {
    animation: page-out 0.12s ease-out both;
  }

  :global(::view-transition-new(page)) {
    animation: page-in 0.4s 0.08s cubic-bezier(0.2, 0.7, 0.2, 1) both;
  }

  @keyframes -global-page-out {
    to {
      opacity: 0;
    }
  }

  @keyframes -global-page-in {
    from {
      opacity: 0;
      transform: translateY(10px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    :global(*),
    :global(*)::before,
    :global(*)::after {
      transition-duration: 0s !important;
      animation-duration: 0s !important;
      animation-delay: 0s !important;
    }
  }
</style>

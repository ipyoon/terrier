<!-- The application form one section at a time, with a list of sections to jump
     between and a final review step that submits. Shared by the apply page and
     the organizer's full preview. -->
<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import scottylabsDog from "$lib/assets/scottylabs-dog-only.svg";
  import { plainPrompt } from "$lib/forms/formatted-text";
  import { formFields, hiddenFields, type Identity } from "$lib/forms/form";
  import FormRenderer from "$lib/forms/FormRenderer.svelte";
  import type { Answers, AttachedFile, Field, FieldErrors, FileRules, Form, Upload } from "$lib/forms/types";

  let {
    form,
    name = "application",
    startAtReview = false,
    stepKey,
    answers = $bindable(),
    errors = {},
    upload,
    files = {},
    fileRules = {},
    identity,
    onsubmit,
    intro,
    badge,
    notices,
    status,
    submit,
  }: {
    form: Form;
    /** What the page calls the answers being submitted. */
    name?: "application" | "response";
    startAtReview?: boolean;
    stepKey?: string;
    answers: Answers;
    errors?: FieldErrors;
    upload?: Upload;
    files?: Record<string, AttachedFile>;
    /** The signed-in applicant's account values, which lock linked questions */
    identity?: Identity;
    fileRules?: Record<string, FileRules>;
    /** Submits from the review step. Resolves to whether it succeeded. */
    onsubmit: () => Promise<boolean>;
    /** Shown above the progress bar, such as the page title and application status. */
    intro: Snippet;
    /** Shown beside the step count, such as the application's status label. */
    badge?: Snippet;
    /** Shown at the top of every step, such as save problems. */
    notices?: Snippet;
    /** Shown at the bottom of every step, such as the save state. */
    status?: Snippet;
    /** The submit button, shown on the review step. */
    submit: Snippet;
  } = $props();

  let step = $state<string | null>(null);
  let panel: HTMLFormElement | undefined = $state();
  let backwards = $state(false);

  const hidden = $derived(hiddenFields(form, answers));
  const entries = $derived((form.sections ?? []).flatMap((section, index) => {
    const fields = formFields({ sections: [section] }).filter((field) => !hidden.has(field.id));
    const hasVisibleContent = section.rows.some((row) => row.some((field) => !hidden.has(field.id)));
    return hasVisibleContent ? [{ section, fields, key: String(index) }] : [];
  }));
  const sections = $derived(entries.map(({ section }) => section));
  const visibleQuestions = $derived(entries.map(({ fields }) => fields));
  const reviewStep = $derived(sections.length);
  const current = $derived.by(() => {
    if (step === "review" || (step === null && startAtReview)) return reviewStep;
    return Math.max(0, entries.findIndex(({ key }) => key === step));
  });

  $effect(() => {
    if (stepKey) step = sessionStorage.getItem(stepKey);
  });

  const required = $derived(visibleQuestions[current]?.some((field) => field.required));
  const flagged = $derived(
    visibleQuestions.map((fields) => fields.some((field) => errors[field.id] !== undefined)),
  );

  function reviewValue(field: Field): string {
    const value = answers[field.id];
    if (field.type === "checkbox") return value === true ? "Checked" : "Unchecked";
    if (value == null || (typeof value === "string" && !value.trim())) return "Not answered";
    if (field.type === "file" && typeof value === "string") {
      return files[value]?.filename ?? "File unavailable";
    }

    const optionLabel = (id: string) =>
      field.options?.find((option) => option.id === id)?.label ?? "Option no longer available";

    if ((field.type === "single_choice" || field.type === "dropdown") && typeof value === "string") return optionLabel(value);
    if (Array.isArray(value)) {
      return value.length ? (field.type === "multi_choice" ? value.map(optionLabel) : value).join(", ") : "Not answered";
    }
    return String(value);
  }

  async function go(next: number) {
    backwards = next < current;
    step = entries[next]?.key ?? "review";
    if (stepKey) sessionStorage.setItem(stepKey, step);
    await tick();
    panel?.focus({ preventScroll: true });
    scrollTo({ top: 0 });
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();

    // Enter in a field moves on rather than submitting from the middle of the form.
    if (current < reviewStep) {
      await go(current + 1);
    } else if (!(await onsubmit())) {
      const first = flagged.indexOf(true);

      if (first !== -1) {
        await go(first);
      }
    }
  }
</script>

<!-- The dog walks along the line as the applicant moves through the form. -->
<div class="track" aria-hidden="true" style:--progress={(current + 1) / (reviewStep + 1)}>
  <div class="walked"></div>
  <div class="walker">
    {#key current}<img src={scottylabsDog} alt="" class:backwards />{/key}
  </div>
</div>

<div class="steps">
  <div class="sidebar">
    {@render intro()}
    <label class="mobile-navigation">
      <span class="visually-hidden">Form section</span>
      <select value={current} onchange={(event) => void go(Number(event.currentTarget.value))}>
        {#each sections as section, index (index)}
          <option value={index}>{index + 1}. {section.title}{flagged[index] ? " (needs attention)" : ""}</option>
        {/each}
        <option value={reviewStep}>{reviewStep + 1}. Review {name}</option>
      </select>
    </label>
    <nav aria-label="Form sections">
      <ol>
        {#each sections as section, index (index)}
          <li>
            <button
              type="button"
              class="step"
              class:current={index === current}
              aria-current={index === current ? "step" : undefined}
              onclick={() => go(index)}
            >
              <span class="number">{index + 1}</span>
              <span>{section.title}</span>
              {#if flagged[index]}
                <span class="status-label warning">Needs attention</span>
              {/if}
            </button>
          </li>
        {/each}
        <li>
          <button
            type="button"
            class="step"
            class:current={current === reviewStep}
            aria-current={current === reviewStep ? "step" : undefined}
            onclick={() => go(reviewStep)}
          >
            <span class="number">{reviewStep + 1}</span>
            <span>Review {name}</span>
          </button>
        </li>
      </ol>
    </nav>
  </div>

  <form id="application-step" class="sheet panel" tabindex="-1" bind:this={panel} onsubmit={handleSubmit}>
    {@render notices?.()}
    <div class="panel-head">
      <p class="count">Step {current + 1} of {reviewStep + 1}</p>
      {@render badge?.()}
    </div>
    {#key current}
    <div class="slide" class:backwards>
    {#if current < reviewStep}
      <FormRenderer
        form={{ sections: [sections[current]] }}
        bind:answers
        {errors}
        {hidden}
        {upload}
        {files}
        {fileRules}
        {identity}
        requiredHint={false}
      />
      {#if required}
        <p class="hint"><span class="mark" aria-hidden="true">*</span> Indicates required question</p>
      {/if}
    {:else}
      <h2>Review your {name}</h2>
      <p class="description">Make sure your answers are correct before submitting.</p>
      <ul class="review">
        {#each sections as section, index (index)}
          <li>
            <div class="review-heading">
              <h3>{section.title}</h3>
              <button type="button" class="quiet edit-link" onclick={() => go(index)}>
                Edit<span class="visually-hidden"> {section.title}</span>
              </button>
            </div>
            {#if flagged[index]}
              <span class="status-label warning">Needs attention</span>
            {/if}
            {#if visibleQuestions[index].length}
              <dl class="review-answers">
                {#each visibleQuestions[index] as field (field.id)}
                  <div>
                    <dt>{plainPrompt(field.label)}</dt>
                    <dd>{reviewValue(field)}</dd>
                  </div>
                {/each}
              </dl>
            {:else}
              <p class="description">No questions to answer.</p>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
    </div>
    {/key}
    <div class="step-footer">
      {#if status}<div class="status">{@render status()}</div>{/if}
      <div class="buttons">
        {#if current > 0}
          <button type="button" class="secondary" onclick={() => go(current - 1)}>Back</button>
        {/if}
        {#if current < reviewStep}
          <button type="submit">Next</button>
        {:else}
          {@render submit()}
        {/if}
      </div>
    </div>
  </form>
</div>

<style>
  .track {
    position: relative;
    height: 4.25rem;
    margin-bottom: 2.75rem;
    border-bottom: 1px solid var(--border);
  }

  .walked {
    position: absolute;
    inset: auto 0 -1px;
    height: 2px;
    background: var(--brand-gradient);
    clip-path: inset(0 calc(100% - var(--progress) * 100%) 0 0);
    transition: clip-path 0.8s cubic-bezier(0.5, 0, 0.2, 1);
  }

  /* The walker is as wide as the line, so moving it by its own width keeps the dog at the line's end. */
  .walker {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: flex-end;
    justify-content: flex-end;
    transform: translateX(calc((var(--progress) - 1) * 100%));
    pointer-events: none;
    transition: transform 0.8s cubic-bezier(0.5, 0, 0.2, 1);
  }

  .walker img {
    display: block;
    height: 3.5rem;
  }

  @media (prefers-reduced-motion: no-preference) {
    .walked {
      animation: draw-track 0.9s cubic-bezier(0.5, 0, 0.2, 1);
    }

    .walker {
      animation: walk-in 0.9s cubic-bezier(0.5, 0, 0.2, 1);
    }

    .walker img {
      transform-origin: 50% 100%;
      animation: trot 0.8s ease-in-out;
    }

    .walker img.backwards {
      animation-name: trot-back;
    }

    .slide {
      animation: slide-in 0.45s var(--ease);
    }

    .slide.backwards {
      animation-name: slide-back;
    }
  }

  @keyframes draw-track {
    from {
      clip-path: inset(0 100% 0 0);
    }
  }

  @keyframes walk-in {
    from {
      transform: translateX(-100%);
    }
  }

  @keyframes trot {
    20% {
      transform: translateY(-5px) rotate(-5deg);
    }
    40% {
      transform: translateY(0) rotate(2deg);
    }
    60% {
      transform: translateY(-4px) rotate(-4deg);
    }
    80% {
      transform: translateY(0) rotate(1deg);
    }
  }

  @keyframes trot-back {
    0%,
    80% {
      transform: scaleX(-1);
    }
    20%,
    60% {
      transform: scaleX(-1) translateY(-5px) rotate(-4deg);
    }
    40% {
      transform: scaleX(-1) rotate(2deg);
    }
  }

  @keyframes slide-in {
    from {
      opacity: 0;
      transform: translateX(1.75rem);
    }
  }

  @keyframes slide-back {
    from {
      opacity: 0;
      transform: translateX(-1.75rem);
    }
  }

  .steps {
    display: grid;
    grid-template-columns: minmax(12rem, 16rem) minmax(0, 1fr);
    gap: clamp(2rem, 6vw, 5.5rem);
    align-items: start;
  }

  .sidebar :global(h1) {
    margin: 0;
    font-size: 1.75rem;
  }

  .mobile-navigation {
    display: none;
  }

  .count,
  .hint,
  .description {
    color: var(--text-muted);
  }

  .hint {
    margin: 1.5rem 0 0;
    font-size: 0.875rem;
  }

  .mark {
    color: var(--error);
  }

  .count {
    margin: 0;
    font-size: 0.875rem;
  }

  ol {
    margin: 2rem 0 0;
    padding: 0;
    border-left: 1px solid var(--border);
    list-style: none;
  }

  .step {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.25rem 0.75rem;
    width: 100%;
    padding: 0.5rem 0 0.5rem 1.25rem;
    border: 0;
    border-radius: 0;
    background: none;
    color: var(--text-muted);
    font-weight: 400;
    text-align: left;
  }

  .step:hover:not(:disabled) {
    background: none;
    color: var(--text);
  }

  .step::before {
    position: absolute;
    inset: 0 auto 0 -1px;
    width: 3px;
    background: var(--accent);
    content: "";
    transform: scaleY(0);
    transition: transform 0.35s var(--ease);
  }

  .step.current {
    color: var(--text);
    font-weight: 700;
  }

  .step.current::before {
    transform: scaleY(1);
  }

  .number {
    font-family: var(--font-mono);
    font-size: 0.875rem;
    font-weight: 400;
  }

  .panel {
    min-width: 0;
  }

  .panel:focus {
    outline: none;
  }

  .sidebar + .panel {
    max-width: none;
    padding-top: 0;
  }

  .panel-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    margin-bottom: 0.5rem;
  }

  .panel :global(.form-section) {
    margin: 0;
    padding: 0;
    border: 0;
  }

  h2,
  .panel :global(.form-section h2) {
    margin: 0 0 0.5rem;
    font-size: 2rem;
    font-weight: 700;
  }

  .description {
    margin: 0;
  }

  .review {
    margin: 2rem 0 0;
    padding: 0;
    list-style: none;
  }

  .review li {
    padding: 1.25rem 0;
    border-top: 1px solid var(--border);
  }

  .review-heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
  }

  .review-answers {
    display: grid;
    gap: 1rem;
    margin: 0.75rem 0 0;
    overflow-wrap: anywhere;
  }

  .review-answers dt {
    color: var(--text-muted);
    font-size: 0.875rem;
  }

  .review-answers dd {
    margin: 0;
    white-space: pre-wrap;
  }

  h3 {
    margin: 0;
    font-size: 1.25rem;
    font-weight: 700;
  }

  .review .description {
    margin: 0.25rem 0 0;
    font-size: 0.875rem;
    overflow-wrap: anywhere;
  }

  .edit-link {
    flex: none;
  }

  .step-footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    margin-top: 2.5rem;
    padding-top: 1.25rem;
    border-top: 1px solid var(--border);
  }

  .status {
    font-size: 0.875rem;
  }

  .status :global(p) {
    margin: 0;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 0.75rem;
    margin-left: auto;
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  /* Phones show the track and step count; the review step lists every section. */
  @media (max-width: 48rem) {
    .track {
      height: 3.25rem;
      margin-bottom: 1.75rem;
    }

    .walker img {
      height: 2.75rem;
    }

    .steps {
      grid-template-columns: minmax(0, 1fr);
      gap: 2rem;
    }

    nav {
      display: none;
    }

    .mobile-navigation {
      display: block;
      margin-top: 1rem;
    }

    .mobile-navigation select {
      min-width: 0;
    }
  }
</style>

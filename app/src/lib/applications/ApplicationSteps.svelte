<!-- The application form one section at a time, with a list of sections to jump
     between and a final review step that submits. Shared by the apply page and
     the organizer's full preview. -->
<script lang="ts">
  import { tick, type Snippet } from "svelte";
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
    /** Shown beside the step count, such as the application's status pill. */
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

<div class="steps">
  <div class="sidebar">
    {@render intro()}
    <div class="bar" aria-hidden="true">
      <div style:width="{((current + 1) / (reviewStep + 1)) * 100}%"></div>
    </div>
    <p class="count desktop-count">Step {current + 1} of {reviewStep + 1}</p>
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
                <span class="pill warning">Needs attention</span>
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
              <button type="button" class="secondary edit-link" onclick={() => go(index)}>
                Edit<span class="visually-hidden"> {section.title}</span>
              </button>
            </div>
            {#if flagged[index]}
              <span class="pill warning">Needs attention</span>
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
  .steps {
    display: grid;
    grid-template-columns: minmax(12rem, 17.5rem) minmax(0, 1fr);
    gap: clamp(1.5rem, 3vw, 3rem);
    align-items: start;
  }

  .sidebar :global(h1) {
    font-size: clamp(1.375rem, 2vw, 1.75rem);
    line-height: 1.2;
  }

  .mobile-navigation {
    display: none;
  }

  .bar {
    height: 0.5rem;
    margin-top: 1.5rem;
    overflow: hidden;
    border-radius: 999px;
    background: var(--border);
  }

  .bar div {
    height: 100%;
    border-radius: 999px;
    background: var(--accent);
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
    margin: 0.5rem 0 1rem;
  }

  ol {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .step {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
    width: 100%;
    margin-bottom: 0.125rem;
    padding: 0.5rem 0.75rem;
    border: none;
    border-radius: var(--radius);
    background: transparent;
    color: var(--text);
    font-weight: 400;
    text-align: left;
  }

  .step.current {
    background: var(--surface);
    font-weight: 700;
  }

  .number {
    display: inline-grid;
    flex: none;
    place-items: center;
    width: 2rem;
    height: 2rem;
    border: 1px solid var(--text);
    border-radius: 999px;
    font-weight: 400;
  }

  .current .number {
    border-color: var(--accent);
    background: var(--accent);
    color: var(--on-accent);
  }

  .panel:focus {
    outline: none;
  }

  .panel-head {
    display: flex;
    align-items: center;
    gap: 1rem;
    margin-bottom: 1rem;
  }

  .panel-head .count {
    margin: 0;
  }

  .panel-head :global(.pill) {
    margin-left: auto;
  }

  /* The panel is the card, so the section inside it is not one too. */
  .panel :global(.form-section) {
    margin: 0;
    padding: 0;
    border: none;
    background: none;
  }

  h2 {
    margin: 0 0 0.25rem;
    font-size: 1.5rem;
    font-weight: 500;
  }

  .review {
    margin: 1.5rem 0 0;
    padding: 0;
    list-style: none;
  }

  .review li {
    padding: 1rem 0;
    border-top: 1px solid var(--border);
  }

  .review-heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: .75rem;
  }

  .review-answers {
    display: grid;
    gap: .75rem;
    margin: .75rem 0 0;
    overflow-wrap: anywhere;
  }

  .review-answers dt {
    color: var(--text-muted);
    font-size: .875rem;
  }

  .review-answers dd {
    margin: .125rem 0 0;
    white-space: pre-wrap;
  }

  h3 {
    margin: 0;
    font-size: 1.125rem;
    font-weight: 500;
  }

  .review .description {
    margin: .25rem 0 0;
    font-size: .875rem;
    overflow-wrap: anywhere;
  }

  .edit-link {
    flex: none;
    min-width: 4.5rem;
    border-radius: var(--radius);
  }

  .step-footer {
    display: grid;
    gap: .875rem;
    margin-top: 1.75rem;
    padding-top: 1rem;
    border-top: 1px solid var(--border);
  }

  .status :global(p) {
    margin: 0;
  }

  .buttons {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: .75rem;
  }

  .buttons :global(button:last-child) {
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

  /* Phones show the progress bar and step count; the review step lists every section. */
  @media (max-width: 48rem) {
    .steps {
      grid-template-columns: minmax(0, 1fr);
      gap: 1rem;
    }

    nav,
    .desktop-count {
      display: none;
    }

    .mobile-navigation {
      display: block;
      margin-top: .75rem;
    }

    .mobile-navigation select {
      min-width: 0;
    }

    .review li {
      gap: .75rem;
    }
  }
</style>

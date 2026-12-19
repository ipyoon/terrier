<script lang="ts">
  import { answerText } from "./answers";
  import { plainPrompt } from "./formatted-text";
  import Field from "./Field.svelte";
  import FormattedText from "./FormattedText.svelte";
  import { formFields, hiddenFields, identityValue, type Identity } from "./form";
  import type {
    Answers,
    Field as Question,
    Section,
    AttachedFile,
    FieldErrors,
    FileRules,
    Form,
    Upload,
  } from "./types";

  let {
    form,
    answers = $bindable(),
    errors = {},
    readonly = false,
    upload,
    files = {},
    fileRules = {},
    requiredHint = true,
    hidden,
    identity,
  }: {
    form: Form;
    /** Answers to questions not on the form are kept but not shown. */
    answers: Answers;
    errors?: FieldErrors;
    readonly?: boolean;
    /** Omit to show file questions as unavailable, as in a setup preview. */
    upload?: Upload;
    /** Uploaded files keyed by ID, to name and link the attached file. */
    files?: Record<string, AttachedFile>;
    /** Upload rules keyed by file question `id`. */
    fileRules?: Record<string, FileRules>;
    /** Whether to explain that * marks required questions. Off when the page explains it once elsewhere. */
    requiredHint?: boolean;
    hidden?: ReadonlySet<string>;
    /** The signed-in applicant's account values. Questions linked to one they have are locked. */
    identity?: Identity;
  } = $props();

  function inlineOtherFields(section: Section) {
    const pairs = new Map<string, Question>();
    const ambiguous = new Set<string>();
    const fields = section.rows.flat();
    for (const field of fields) {
      const rule = field.show_when;
      if (field.type !== "text" || !rule?.inline || typeof rule.value !== "string") continue;
      const source = fields.find((candidate) => candidate.id === rule.field_id);
      if (source?.type !== "single_choice" && source?.type !== "dropdown" && source?.type !== "multi_choice") continue;
      const option = source.options?.find((candidate) => candidate.id === rule.value);
      if (!option) continue;
      const key = `${source.id}:${option.id}`;
      if (pairs.has(key)) ambiguous.add(key);
      pairs.set(key, field);
    }
    for (const key of ambiguous) pairs.delete(key);
    return pairs;
  }

  const hiddenIds = $derived(hidden ?? hiddenFields(form, answers));
  const required = $derived(
    formFields(form).some((field) => field.required && !hiddenIds.has(field.id)),
  );
</script>

{#if required && requiredHint}
  <p class="hint"><span class="mark" aria-hidden="true">*</span> Indicates required question</p>
{/if}
{#each form.sections ?? [] as section, sectionIndex (sectionIndex)}
  {@const otherFields = inlineOtherFields(section)}
  {@const inlineIds = new Set([...otherFields.values()].map((field) => field.id))}
  <section class="form-section">
    <h2>{section.title}</h2>
    {#if section.description}
      <p class="description">{section.description}</p>
    {/if}
    {#if section.rows.length && section.rows.every((row) => row.every((field) => hiddenIds.has(field.id)))}
      <p class="description">There are no questions to answer in this section.</p>
    {/if}
    {#each section.rows as row, rowIndex (rowIndex)}
      {@const visibleRow = row.filter((field) => !hiddenIds.has(field.id) && !inlineIds.has(field.id))}
      {#if visibleRow.length}
        <div class="row">
          {#each visibleRow as field (field.id)}
            {#if field.type === "display_text"}
              <div class="inline-text"><FormattedText text={field.label} block /></div>
            {:else}
              {@const locked = identityValue(field, identity) !== null}
              <div>
                <Field
                  {field}
                  bind:value={answers[field.id]}
                  error={errors[field.id]}
                  readonly={readonly || locked}
                  note={locked ? "From your sign-in" : undefined}
                  {upload}
                  {files}
                  rules={fileRules[field.id]}
                >
                  {#snippet optionContent(optionId)}
                    {@const followup = otherFields.get(`${field.id}:${optionId}`)}
                    {#if followup && !hiddenIds.has(followup.id)}
                      {@const errorId = `field-${followup.id}-error`}
                      <div class="other-input">
                        <input
                          id="field-{followup.id}"
                          type="text"
                          aria-label={plainPrompt(followup.label)}
                          aria-required={followup.required}
                          aria-invalid={Boolean(errors[followup.id])}
                          aria-describedby={errors[followup.id] ? errorId : undefined}
                          placeholder="Please specify"
                          autocomplete="off"
                          maxlength="255"
                          readonly={readonly || identityValue(followup, identity) !== null}
                          value={answerText(answers[followup.id])}
                          oninput={(event) => (answers[followup.id] = event.currentTarget.value)}
                        />
                        {#if errors[followup.id]}
                          <p id={errorId} class="mark" role="alert">{errors[followup.id]}</p>
                        {/if}
                      </div>
                    {/if}
                  {/snippet}
                </Field>
              </div>
            {/if}
          {/each}
        </div>
      {/if}
    {/each}
  </section>
{/each}

<style>
  .hint,
  .description {
    color: var(--text-muted);
  }

  .mark {
    color: var(--error);
  }

  section {
    margin-top: 2rem;
    padding-top: 1.5rem;
    border-top: 1px solid var(--border);
  }

  h2 {
    margin: 0 0 0.25rem;
    font-size: 1.5rem;
    font-weight: 700;
  }

  .description {
    margin-top: 0;
  }

  .inline-text {
    grid-column: 1 / -1;
    margin: .25rem 0;
    padding: .125rem 0 .125rem 1.25rem;
    border-left: 2px solid var(--accent);
    color: var(--text);
    line-height: 1.55;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .other-input {
    flex: 1 1 10rem;
    min-width: 0;
  }

  .other-input input {
    margin-top: 0;
  }

  .other-input p {
    margin: .25rem 0 0;
  }

  .row {
    display: grid;
    grid-auto-columns: minmax(0, 1fr);
    grid-auto-flow: column;
    gap: 2rem;
  }

  @media (max-width: 40rem) {
    .row {
      grid-auto-flow: row;
      gap: 0;
    }
  }
</style>

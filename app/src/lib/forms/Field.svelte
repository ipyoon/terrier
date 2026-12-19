<script lang="ts">
  import type { Snippet } from "svelte";
  import LocationInput from "./LocationInput.svelte";
  import PhoneInput from "./PhoneInput.svelte";
  import FormattedText from "./FormattedText.svelte";
  import { answerNumber, answerText } from "./answers";
  import { textAnswerError, wordCount } from "./validation";
  import type {
    Answer,
    AttachedFile,
    Field,
    FileRules,
    Upload,
  } from "./types";

  let {
    field,
    value = $bindable(),
    error: serverError,
    readonly = false,
    upload,
    files = {},
    rules,
    optionContent,
    note,
  }: {
    field: Field;
    value: Answer | null | undefined;
    error?: string;
    readonly?: boolean;
    upload?: Upload;
    files?: Record<string, AttachedFile>;
    rules?: FileRules;
    optionContent?: Snippet<[string]>;
    /** Shown under the input, such as why it cannot be changed */
    note?: string;
  } = $props();

  const id = $derived(`field-${field.id}`);
  const labelId = $derived(`${id}-label`);
  const errorId = $derived(`${id}-error`);
  const hintId = $derived(`${id}-hint`);
  const offered = $derived(new Set((field.options ?? []).map((option) => option.id)));
  const anyType = $derived(rules?.types?.includes("*/*") ?? false);
  const accept = $derived(anyType ? undefined : rules?.types?.join(","));
  const fileHint = $derived(rules ? describeRules(rules) : null);
  const text = $derived(answerText(value));
  const chosen = $derived(Array.isArray(value) ? value : []);
  const attached = $derived(field.type === "file" && text ? (files[text] ?? null) : null);

  let touched = $state(false);
  const error = $derived(serverError ?? (!readonly && touched ? textAnswerError(field, text) : undefined));

  let uploading = $state(false);
  let uploadError = $state<string | null>(null);

  /** Sizes are rounded down, so a file of the size shown is always accepted. */
  function fileSize(bytes: number) {
    return bytes < 1_048_576
      ? `${Math.floor(bytes / 1024)} KB`
      : `${Math.floor(bytes / 104_857.6) / 10} MB`;
  }

  function describeRules(fileRules: FileRules) {
    const kinds = anyType
      ? "Any file type"
      : (fileRules.types ?? [])
        .map((kind) => kind.split("/").at(-1)?.toUpperCase() ?? kind)
        .join(", ");

    return fileRules.max_bytes === undefined
      ? `${kinds}.`
      : `${kinds}, up to ${fileSize(fileRules.max_bytes)}.`;
  }

  async function chooseFile(input: HTMLInputElement) {
    const file = input.files?.[0];

    if (!file || !upload) {
      return;
    }

    if (rules?.max_bytes !== undefined && file.size > rules.max_bytes) {
      uploadError = `Choose a file up to ${fileSize(rules.max_bytes)}.`;
      input.value = "";

      return;
    }

    uploading = true;
    uploadError = null;

    try {
      value = await upload(field, file);
    } catch (failure) {
      uploadError = failure instanceof Error
        ? failure.message
        : "The file could not be uploaded. Try again.";
    } finally {
      uploading = false;
      input.value = "";
    }
  }

  /** Choices for removed options are dropped on the next change, since they cannot be submitted. */
  function toggle(option: string, checked: boolean) {
    const kept = chosen.filter((choice) => choice !== option && offered.has(choice));
    value = checked ? [...kept, option] : kept;
  }

  function readNumber(input: HTMLInputElement) {
    return input.value === "" ? null : input.valueAsNumber;
  }
</script>

{#snippet title()}
  <div><FormattedText text={field.label} block /></div>
  {#if field.required}
    <span class="mark" aria-hidden="true">*</span>
    <span class="visually-hidden"> (required)</span>
  {/if}
{/snippet}

<div class="field">
  {#if field.type === "checkbox"}
    <div class="checkbox-field">
      <input
        {id}
        type="checkbox"
        checked={value === true}
        disabled={readonly}
        aria-labelledby={labelId}
        aria-invalid={Boolean(error)}
        aria-describedby={error ? errorId : undefined}
        onchange={(event) => (value = event.currentTarget.checked)}
      />
      <div id={labelId} class="prompt">{@render title()}</div>
    </div>
  {:else if field.type === "single_choice" || field.type === "multi_choice"}
    <div id={labelId} class="prompt">{@render title()}</div>
    <!-- Radio buttons cannot be marked invalid one by one, so their group is. -->
    <fieldset
      aria-labelledby={labelId}
      role={field.type === "single_choice" ? "radiogroup" : undefined}
      aria-invalid={field.type === "single_choice" ? Boolean(error) : undefined}
      aria-describedby={error ? errorId : undefined}
    >
      {#each field.options ?? [] as option (option.id)}
        <div class="choice">
          <label>
            {#if field.type === "single_choice"}
              <input
                type="radio"
                name={id}
                value={option.id}
                checked={value === option.id}
                disabled={readonly}
                onchange={() => (value = option.id)}
              />
            {:else}
              <input
                type="checkbox"
                value={option.id}
                checked={chosen.includes(option.id)}
                disabled={readonly}
                aria-invalid={Boolean(error)}
                onchange={(event) =>
                toggle(option.id, event.currentTarget.checked)}
              />
            {/if}
            {option.label}
          </label>
          {@render optionContent?.(option.id)}
        </div>
      {/each}
    </fieldset>
  {:else}
    <div id={labelId} class="prompt">{@render title()}</div>
    {#if field.type === "long_text"}
      <textarea
        {id}
        aria-labelledby={labelId}
        rows="5"
        maxlength="10000"
        value={text}
        readonly={readonly}
        aria-invalid={Boolean(error)}
        aria-describedby={[field.max_words || field.max_characters ? hintId : "", error ? errorId : ""].filter(Boolean).join(" ") || undefined}
        onblur={() => (touched = true)}
        oninput={(event) => (value = event.currentTarget.value)}
      ></textarea>
      {#if field.max_words || field.max_characters}
        <p id={hintId} class="hint">
          {#if field.max_words}{wordCount(text)} / {field.max_words} words{/if}
          {#if field.max_words && field.max_characters} · {/if}
          {#if field.max_characters}{Array.from(text).length} / {field.max_characters} characters{/if}
        </p>
      {/if}
    {:else if field.type === "dropdown"}
      <div class="choice dropdown">
        <select
          {id}
          aria-labelledby={labelId}
          value={text}
          disabled={readonly}
          aria-invalid={Boolean(error)}
          aria-describedby={error ? errorId : undefined}
          onchange={(event) => (value = event.currentTarget.value)}
        >
          <option value="">Choose one</option>
          {#each field.options ?? [] as option (option.id)}
            <option value={option.id}>{option.label}</option>
          {/each}
        </select>
        {#if text}{@render optionContent?.(text)}{/if}
      </div>
    {:else if field.type === "location"}
      <LocationInput {id} {labelId} rules={field.location} value={value ?? undefined} {readonly}
        errorId={error ? errorId : undefined}
        onchange={(answer) => (value = answer)}
      />
    {:else if field.type === "phone"}
      <PhoneInput {id} {labelId} {text} {readonly}
        errorId={error ? errorId : undefined}
        onblur={() => (touched = true)}
        onchange={(number) => (value = number)}
      />
    {:else if field.type === "number" || field.type === "integer"}
      <input
        {id}
        aria-labelledby={labelId}
        type="number"
        step={field.type === "integer" ? "1" : "any"}
        inputmode={field.type === "integer" ? "numeric" : "decimal"}
        value={answerNumber(value)}
        readonly={readonly}
        aria-invalid={Boolean(error)}
        aria-describedby={error ? errorId : undefined}
        oninput={(event) => (value = readNumber(event.currentTarget))}
      />
    {:else if field.type === "file"}
      <div class="upload-panel">
        {#if attached}
          <p class="attachment">
            <span>Attached file</span>
            {#if attached.previewHref}
              <a href={attached.previewHref} target="_blank" rel="noopener">{attached.filename}</a>
              <a class="download-link" href={attached.href} download aria-label="Download {attached.filename}">Download</a>
            {:else}
              <a href={attached.href} target="_blank" rel="noopener">{attached.filename}</a>
            {/if}
          </p>
        {:else if text}
          <p class="attachment">A file is attached.</p>
        {/if}
        {#if upload}
          <div class="upload-actions">
            <span class="file-picker" class:disabled={readonly || uploading}>
              <span aria-hidden="true">{uploading ? "Uploading..." : text ? "Replace file" : "Choose file"}</span>
              <input
                {id}
                aria-labelledby={labelId}
                type="file"
                {accept}
                disabled={readonly || uploading}
                aria-invalid={Boolean(error || uploadError)}
                aria-describedby={[
                  fileHint ? hintId : "",
                  error || uploadError ? errorId : "",
                ].join(" ").trim() || undefined}
                onchange={(event) => chooseFile(event.currentTarget)}
              />
            </span>
            {#if fileHint}<p class="file-hint" id={hintId}>{fileHint}</p>{/if}
          </div>
          {#if uploading}<span class="visually-hidden" role="status">Uploading file</span>{/if}
        {:else if !text}
          <p class="file-hint">{readonly ? "No file attached." : "File upload is unavailable here."}</p>
        {/if}
      </div>
    {:else}
      <input
        {id}
        aria-labelledby={labelId}
        type={field.type === "email"
        ? "email"
        : field.type === "url"
        ? "url"
        : field.type === "date"
        ? "date"
        : "text"}
        autocomplete={field.type === "text" ? "off" : undefined}
        maxlength={field.type === "text" ? 255 : undefined}
        value={text}
        readonly={readonly}
        aria-invalid={Boolean(error)}
        aria-describedby={[note ? hintId : "", error ? errorId : ""].filter(Boolean).join(" ") || undefined}
        onblur={() => (touched = true)}
        oninput={(event) => (value = event.currentTarget.value)}
      />
      {#if note}<p id={hintId} class="file-hint">{note}</p>{/if}
    {/if}
  {/if}
  {#if error || uploadError}
    <p id={errorId} class="error" role="alert">{uploadError ?? error}</p>
  {/if}
</div>

<style>
  .field {
    margin-block: 1.5rem;
  }
  .prompt {
    display: flex;
    align-items: baseline;
    gap: .3rem;
    margin-bottom: .125rem;
    font-weight: 500;
  }

  .checkbox-field {
    display: flex;
    align-items: flex-start;
    gap: .5rem;
  }


  .error {
    color: var(--error);
  }
  .choice {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: .375rem .75rem;
    margin-block: .375rem;
  }

  .dropdown select {
    flex: 1 1 10rem;
    min-width: 0;
    width: auto;
    margin-top: 0;
  }

  .choice label {
    display: inline-flex;
    align-items: center;
    gap: .625rem;
  }
  .mark {
    color: var(--error);
  }

  .upload-panel {
    display: grid;
    gap: .75rem;
    margin-top: .5rem;
    padding: 1.25rem;
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius);
    transition: border-color .2s;
  }

  .upload-panel:hover,
  .upload-panel:focus-within {
    border-color: var(--accent);
  }

  .upload-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: .5rem .875rem;
  }

  .file-picker {
    position: relative;
    display: inline-grid;
    place-items: center;
    min-height: 2.5rem;
    padding: 0 1.25rem;
    border: 1px solid var(--action);
    border-radius: 999px;
    font-weight: 500;
    transition: color .2s, border-color .2s;
  }

  .file-picker:not(.disabled):hover {
    border-color: var(--accent);
    color: var(--accent);
  }

  .file-picker:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .file-picker.disabled {
    opacity: .65;
  }

  .file-picker input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }

  .file-picker input:disabled {
    cursor: default;
  }

  .attachment,
  .file-hint {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .attachment span,
  .file-hint {
    color: var(--text-muted);
    font-size: .875rem;
  }

  .attachment span {
    display: block;
  }

  .download-link {
    display: inline-block;
    margin-inline-start: 0.75rem;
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
</style>

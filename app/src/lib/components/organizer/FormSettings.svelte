<!-- Who can fill in a form, when, and what happens to responses. -->
<script lang="ts">
  import { browserTimeZone } from "$lib/datetime";
  import { audienceLabels, audiences, kindLabels, slugify, type FormSettings } from "./form-settings";

  let {
    settings = $bindable(),
    errors = {},
    mode,
  }: {
    settings: FormSettings;
    /** Messages keyed by the API's field names, such as `closes_at`. */
    errors?: Record<string, string>;
    mode: "create" | "edit";
  } = $props();

  let slugEdited = $state(false);

  function suggestSlug() {
    if (mode === "create" && !slugEdited) settings.slug = slugify(settings.title);
  }
</script>

<fieldset>
  <legend>Form settings</legend>
  <div class="field">
    <label for="form-title">Title</label>
    <input id="form-title" bind:value={settings.title} oninput={suggestSlug} maxlength="255" />
    {#if errors.title}<p role="alert">{errors.title}</p>{/if}
  </div>
  <div class="field">
    <label for="slug">Slug</label>
    <input
      id="slug"
      bind:value={settings.slug}
      oninput={() => (slugEdited = true)}
      readonly={mode === "edit"}
      maxlength="80"
      aria-describedby="slug-help"
    />
    <small id="slug-help">The end of the form's link. It can't change after you create the form.</small>
    {#if errors.slug}<p role="alert">{errors.slug}</p>{/if}
  </div>
  <div class="field wide">
    <label for="form-description">Description (optional)</label>
    <textarea id="form-description" bind:value={settings.description} maxlength="1000"></textarea>
    {#if errors.description}<p role="alert">{errors.description}</p>{/if}
  </div>

  <div class="field" role="group" aria-labelledby="audience-label">
    <span id="audience-label" class="group-label">Who can fill it in</span>
    {#each audiences as audience (audience)}
      <label class="check">
        <input type="checkbox" value={audience} bind:group={settings.audience} />
        {audienceLabels[audience]}
      </label>
    {/each}
    {#if errors.audience}<p role="alert">{errors.audience}</p>{/if}
  </div>
  <div class="field">
    <label for="form-kind">Type</label>
    <select id="form-kind" bind:value={settings.kind} aria-describedby="kind-help">
      <option value="information">{kindLabels.information}</option>
      <option value="decision">{kindLabels.decision}</option>
    </select>
    <small id="kind-help">
      {settings.kind === "information"
        ? "Collects answers. There is nothing to decide."
        : "You decide each response, then release the decisions, as with applications."}
      The type can't change once people respond.
    </small>
    <label class="check">
      <input type="checkbox" bind:checked={settings.allowEdits} />
      Allow edits after submission
    </label>
    {#if settings.kind === "decision" && settings.allowEdits}
      <label class="check">
        <input type="checkbox" bind:checked={settings.lockEditsOnDecision} />
        Lock edits when a decision is recorded
      </label>
    {/if}
  </div>

  <div class="field">
    <label for="opens-at">Opens (optional, {browserTimeZone})</label>
    <input id="opens-at" type="datetime-local" bind:value={settings.opensAt} />
    {#if errors.opens_at}<p role="alert">{errors.opens_at}</p>{/if}
  </div>
  <div class="field">
    <label for="closes-at">Closes (optional, {browserTimeZone})</label>
    <input id="closes-at" type="datetime-local" bind:value={settings.closesAt} />
    {#if errors.closes_at}<p role="alert">{errors.closes_at}</p>{/if}
  </div>
</fieldset>

<style>
  .group-label {
    display: block;
    margin-top: 0.75rem;
    font-weight: 500;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    margin-top: 0.5rem;
    font-weight: 400;
    cursor: pointer;
  }

  .check input {
    flex: 0 0 auto;
    width: 1rem;
    min-height: 0;
    height: 1rem;
    margin: 0;
    accent-color: var(--accent);
  }

  small {
    color: var(--text-muted);
  }

  select {
    box-sizing: border-box;
    display: block;
    width: 100%;
    min-height: 2.75rem;
    margin-top: 0.25rem;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text);
    font: inherit;
  }
</style>

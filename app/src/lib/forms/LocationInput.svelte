<script lang="ts">
  import type { Answer, Field } from "./types";

  let { id, labelId, rules, value, readonly, errorId, onchange }: {
    id: string;
    labelId: string;
    rules: Field["location"];
    value: Answer | undefined;
    readonly: boolean;
    errorId?: string;
    onchange: (answer: Answer) => void;
  } = $props();

  let pending = $state("");
  let problem = $state("");
  let open = $state(false);
  let active = $state(-1);
  const inputValue = $derived(rules?.multiple ? pending : typeof value === "string" ? value : "");
  const suggestions = $derived((rules?.suggestions ?? []).filter((suggestion) =>
    suggestion.toLowerCase().includes(inputValue.trim().toLowerCase())
  ));
  const expanded = $derived(open && suggestions.length > 0);
  const locations = $derived(Array.isArray(value) ? value : []);
  const list = $derived(`${id}-suggestions`);
  const localError = $derived(`${id}-location-error`);

  function close() {
    open = false;
    active = -1;
  }

  function select(suggestion: string) {
    if (rules?.multiple) add(suggestion);
    else onchange(suggestion);
    close();
  }

  function keydown(event: KeyboardEvent) {
    if (event.isComposing) return;
    if (event.key === "Escape" && open) {
      event.preventDefault();
      close();
    } else if (suggestions.length && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
      event.preventDefault();
      open = true;
      const direction = event.key === "ArrowDown" ? 1 : -1;
      active = active === -1 && direction === -1
        ? suggestions.length - 1
        : (active + direction + suggestions.length) % suggestions.length;
      requestAnimationFrame(() => {
        document.getElementById(`${list}-${active}`)?.scrollIntoView({ block: "nearest" });
      });
    } else if (event.key === "Enter" && expanded && suggestions[active]) {
      event.preventDefault();
      select(suggestions[active]);
    } else if (event.key === "Enter" && rules?.multiple) {
      event.preventDefault();
      add(pending);
      close();
    }
  }

  function add(input: string) {
    const name = input.trim();
    if (!name) return;
    if (locations.length >= 20) {
      problem = "Add at most 20 locations.";
    } else if (locations.some((item) => item.toLowerCase() === name.toLowerCase())) {
      problem = "This location is already selected.";
    } else {
      onchange([...locations, name]);
      pending = "";
      problem = "";
    }
  }
</script>

{#snippet locationField()}
  <div class="location-field">
    <input {id} aria-labelledby={labelId} aria-invalid={Boolean(problem || errorId)}
      aria-describedby={problem ? localError : errorId}
      role={readonly ? undefined : "combobox"} aria-autocomplete={readonly ? undefined : "list"}
      aria-expanded={readonly ? undefined : expanded}
      aria-controls={expanded ? list : undefined}
      aria-activedescendant={expanded && active >= 0 ? `${list}-${active}` : undefined}
      autocomplete="off" maxlength={255} {readonly} value={inputValue}
      onfocus={() => { if (!readonly) open = true; }}
      onclick={() => { if (!readonly) open = true; }}
      onblur={close}
      onkeydown={(event) => { if (!readonly) keydown(event); }}
      oninput={(event) => {
        const input = event.currentTarget.value;
        if (rules?.multiple) {
          pending = input;
          problem = "";
        } else {
          onchange(input);
        }
        active = -1;
        open = true;
      }}
    />
    {#if expanded}
      <div id={list} class="suggestions" role="listbox" aria-label="Suggested locations">
        {#each suggestions as suggestion, index}
          <button id={`${list}-${index}`} type="button" tabindex="-1" role="option"
            aria-selected={index === active} onmousedown={(event) => event.preventDefault()}
            onclick={() => select(suggestion)}>{suggestion}</button>
        {/each}
      </div>
    {/if}
  </div>
{/snippet}

{#if rules?.multiple}
  {#if locations.length}
    <ul aria-label="Selected locations">
      {#each locations as location (location)}
        <li>
          {location}
          {#if !readonly}
            <button type="button" class="secondary" aria-label="Remove {location}"
              onclick={() => {
                onchange(locations.filter((item) => item !== location));
                problem = "";
              }}>Remove</button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
  {#if !readonly}
    <div class="entry">
      {@render locationField()}
      <button type="button" class="secondary" onclick={() => add(pending)}>Add</button>
    </div>
    {#if problem}<p id={localError} role="alert">{problem}</p>{/if}
  {/if}
{:else}
  {@render locationField()}
{/if}

<style>
  ul, .entry {
    display: flex;
    flex-wrap: wrap;
    gap: .5rem;
  }
  ul {
    padding: 0;
    list-style: none;
    margin: 0 0 .5rem;
  }
  .entry {
    align-items: flex-start;
  }
  li {
    display: flex;
    align-items: center;
    gap: .4rem;
    padding: .15rem 0 .15rem .625rem;
    border-left: 2px solid var(--accent);
  }
  .location-field {
    flex: 1;
    min-width: 0;
  }
  .suggestions {
    margin-top: 0.25rem;
    max-height: 14rem;
    overflow-y: auto;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    box-shadow: var(--shadow);
  }
  .suggestions button {
    display: block;
    width: 100%;
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--text);
    text-align: left;
    overflow-wrap: anywhere;
  }
  .suggestions button:hover:not(:disabled),
  .suggestions button[aria-selected="true"] {
    background: var(--card);
    color: var(--accent);
  }
  p {
    color: var(--error);
  }
</style>

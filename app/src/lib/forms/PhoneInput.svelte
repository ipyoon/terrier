<script lang="ts">
  import { getCountries, getCountryCallingCode, parsePhoneNumberFromString, type CountryCode } from "libphonenumber-js";

  let {
    id,
    labelId,
    text,
    readonly,
    errorId,
    onblur,
    onchange,
  }: {
    id: string;
    labelId: string;
    text: string;
    readonly: boolean;
    errorId?: string;
    onblur: () => void;
    onchange: (value: string) => void;
  } = $props();

  const names = new Intl.DisplayNames(["en"], { type: "region" });
  const countries = getCountries().map((country) => ({
    country,
    name: names.of(country) ?? country,
    code: getCountryCallingCode(country),
  })).sort((a, b) => a.name.localeCompare(b.name));

  let selected = $state<CountryCode | "">("");
  const parsed = $derived(parsePhoneNumberFromString(text));
  const country = $derived(parsed?.country ?? selected);
  const prefix = $derived(country ? `+${getCountryCallingCode(country)}` : "");
  const nationalText = $derived(!readonly && prefix && text.startsWith(prefix)
    ? text.slice(prefix.length).trimStart()
    : text);

  function changeCountry(next: CountryCode | "") {
    const previous = country ? `+${getCountryCallingCode(country)}` : "";
    selected = next;
    if (!next || !text) return;

    const number = parsed?.nationalNumber ??
      (previous && text.startsWith(previous) ? text.slice(previous.length).trim() : text);
    if (!number.startsWith("+")) onchange(`+${getCountryCallingCode(next)} ${number}`);
  }

  function edit(input: string) {
    const number = input.trimStart();
    onchange(country && number && !number.startsWith("+")
      ? `+${getCountryCallingCode(country)} ${number}`
      : input);
  }
</script>

<div class="phone">
  {#if !readonly}
    <div class="country">
      <span aria-hidden="true">{prefix || "Code"}</span>
      <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <path d="m6 9 6 6 6-6" />
      </svg>
      <select aria-label="Phone country code" bind:value={() => country, changeCountry}>
        <option value="">Country code</option>
        {#each countries as { country: option, name, code } (option)}
          <option value={option}>{name} (+{code})</option>
        {/each}
      </select>
    </div>
  {/if}
  <input
    {id}
    type="tel"
    autocomplete={prefix && !readonly ? "tel-national" : "tel"}
    aria-labelledby={labelId}
    aria-invalid={Boolean(errorId)}
    aria-describedby={errorId}
    value={nationalText}
    {readonly}
    {onblur}
    oninput={(event) => edit(event.currentTarget.value)}
  />
</div>

<style>
  .phone {
    display: flex;
    align-items: stretch;
    min-width: 0;
    margin-top: .125rem;
    background:
      var(--focus-gradient) bottom left / 0 2px no-repeat,
      linear-gradient(var(--border-strong), var(--border-strong)) bottom left / 100% 1px no-repeat;
    transition: background-size .35s var(--ease);
  }

  .phone:focus-within {
    background-size: 100% 2px, 100% 1px;
  }

  .country {
    position: relative;
    display: flex;
    align-items: center;
    gap: .35rem;
    padding-inline-end: .75rem;
    margin-inline-end: .75rem;
    border-inline-end: 1px solid var(--border);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .country select {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }

  .phone input {
    flex: 1;
    min-width: 0;
    margin: 0;
    background: none;
  }

  .country:has(select:focus-visible) {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
</style>

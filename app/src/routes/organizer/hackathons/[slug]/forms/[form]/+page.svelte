<script lang="ts">
  import { page } from "$app/state";
  import { untrack } from "svelte";
  import { listForms, type HackathonForm } from "$lib/applications/forms";
  import { normalizeFileFields } from "$lib/components/organizer/form-editor";
  import { saveForm, toForm, toSettings, type FormSettings } from "$lib/components/organizer/form-settings";
  import FormSettingsFields from "$lib/components/organizer/FormSettings.svelte";
  import FormWorkspace, { type FormDraft } from "$lib/components/organizer/FormWorkspace.svelte";
  import type { PageProps } from "./$types";

  type Draft = FormDraft & { settings: FormSettings };

  let { data }: PageProps = $props();
  let list = untrack(() => data.list);
  const slug = page.params.slug ?? "";
  const formSlug = untrack(() => data.form.slug);
  let title = $state(untrack(() => data.form.title));

  function toDraft(form: HackathonForm): Draft {
    return {
      form: structuredClone(form.form_schema),
      fileRules: normalizeFileFields(form.form_schema, form.file_fields),
      settings: toSettings(form),
    };
  }

  async function save(draft: Draft) {
    const form = toForm(draft.settings, { form_schema: draft.form, file_fields: draft.fileRules });
    const { version, problem } = await saveForm(slug, list, formSlug, form);

    if (problem) return { problem };

    const index = list.forms.findIndex((listed) => listed.slug === formSlug);

    list = { ...list, version, forms: list.forms.with(index, { ...data.form, ...form }) };
    title = form.title;

    return { draft: toDraft(form) };
  }

  async function reload() {
    const { data: fresh, error } = await listForms(slug);
    const form = fresh?.forms.find((listed) => listed.slug === formSlug);

    if (!fresh) return { message: error?.message ?? "Couldn't reload. Try again." };
    if (!form) return { message: "This form was deleted." };

    list = fresh;
    title = form.title;

    return { draft: toDraft(form) };
  }
</script>

<p><a href="../">Back to forms</a></p>
<h1>{title}</h1>

<FormWorkspace
  initial={toDraft(untrack(() => data.form))}
  previewKey={`${slug}:${formSlug}`}
  previewHref={`/organizer/hackathons/${slug}/form/preview/?form=${formSlug}`}
  onsave={save}
  onreload={reload}
>
  {#snippet settings(draft, errors)}
    <FormSettingsFields bind:settings={draft.settings} {errors} mode="edit" />
    <h2>Questions</h2>
  {/snippet}
</FormWorkspace>

<style>
  a {
    color: var(--text);
  }
</style>

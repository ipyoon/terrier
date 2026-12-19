<script lang="ts">
  import { untrack } from "svelte";
  import { api } from "$lib/api/client";
  import type { components } from "$lib/api/schema";
  import { normalizeFileFields } from "$lib/components/organizer/form-editor";
  import FormWorkspace, { type FormDraft } from "$lib/components/organizer/FormWorkspace.svelte";
  import type { PageProps } from "./$types";

  type Hackathon = components["schemas"]["Hackathon"];

  let { data }: PageProps = $props();
  const { slug } = untrack(() => data.hackathon);
  let hackathon = untrack(() => data.hackathon);

  function toDraft({ settings }: Hackathon): FormDraft {
    return {
      form: structuredClone(settings.application_schema),
      fileRules: normalizeFileFields(settings.application_schema, settings.file_fields),
    };
  }

  async function save({ form, fileRules }: FormDraft) {
    const { data: result, error, response } = await api.PATCH("/api/hackathons/{slug}", {
      params: { path: { slug } },
      // Send the other settings unchanged so this page only edits the form.
      body: {
        version: hackathon.version,
        settings: { ...hackathon.settings, application_schema: form, file_fields: fileRules },
      },
    });

    if (!result) return { problem: { ...error, status: response.status } };

    hackathon = result;

    return { draft: toDraft(result) };
  }

  async function reload() {
    const { data: fresh, error } = await api.GET("/api/hackathons/{slug}", {
      params: { path: { slug } },
    });

    if (!fresh) return { message: error?.message ?? "Couldn't reload. Try again." };

    hackathon = fresh;

    return { draft: toDraft(fresh) };
  }
</script>

<h1>Application Form Editor</h1>

<FormWorkspace
  initial={toDraft(untrack(() => data.hackathon))}
  previewKey={slug}
  previewHref={`/organizer/hackathons/${slug}/form/preview/`}
  onsave={save}
  onreload={reload}
/>

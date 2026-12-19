<!-- Full participant preview, opened while editing the application form or another form. It skips the
     organizer layout (`@`) and uses the applicant page's renderer, so organizers
     see and fill in the form the way applicants will. -->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import ApplicantPage from "$lib/applications/ApplicantPage.svelte";
  import ApplicationSteps from "$lib/applications/ApplicationSteps.svelte";
  import { normalizeFileFields } from "$lib/components/organizer/form-editor";
  import { openPreviewChannel } from "$lib/components/organizer/preview-channel";
  import type { Answers, AttachedFile, Upload } from "$lib/forms/types";
  import type { PageProps } from "./$types";

  let { data }: PageProps = $props();
  const { hackathon, other } = untrack(() => data);
  const schema = other?.form_schema ?? hackathon.settings.application_schema;
  let title = $state(other?.title ?? `Apply to ${hackathon.settings.name}`);
  let description = $state(other ? other.description : hackathon.settings.description);
  const name = other ? "response" : "application";

  let form = $state(structuredClone(schema));
  let fileRules = $state(normalizeFileFields(schema, other ? other.file_fields : hackathon.settings.file_fields));
  let source = $state<"saved" | "live" | "editor-closed">("saved");

  // Answers stay in this window. Files are kept in the browser, never uploaded:
  // the renderer still checks type and size and shows the attached file.
  let answers = $state<Answers>({});
  let files = $state<Record<string, AttachedFile>>({});

  const previewUpload: Upload = (_field, file) => {
    const id = crypto.randomUUID();
    files[id] = { filename: file.name, href: URL.createObjectURL(file) };

    return Promise.resolve(id);
  };

  onMount(() => {
    const channel = openPreviewChannel(other ? `${hackathon.slug}:${other.slug}` : hackathon.slug, (message) => {
      if (message.type === "draft") {
        form = message.form;
        fileRules = message.fileRules;
        if (message.settings) ({ title, description } = message.settings);
        source = "live";
      } else if (message.type === "closed") {
        source = "editor-closed";
      }
    });

    channel.send({ type: "hello" });

    return () => {
      channel.close();

      for (const file of Object.values(files)) URL.revokeObjectURL(file.href);
    };
  });
</script>

<svelte:head>
  <title>Preview: {other ? title : `${hackathon.settings.name} application`}</title>
</svelte:head>

<div>
  <p class="preview-banner" role="status">
    {#if source === "live"}
      Preview · Updating live from the form editor. Unsaved changes included.
    {:else if source === "editor-closed"}
      Preview · The editor was closed. Showing its last draft.
    {:else}
      Preview · Showing the saved form. Open the form editor to see edits live.
    {/if}
  </p>

  {#snippet intro()}
    <h1>{title}</h1>
    {#if description}<p class="intro">{description}</p>{/if}
  {/snippet}

  <ApplicantPage hackathonName={hackathon.settings.name} wide={(form.sections?.length ?? 0) > 0}>
    {#if !form.sections?.length}
      <div class="sheet">
        {@render intro()}
        <p class="intro">No sections yet.</p>
      </div>
    {:else}
      <ApplicationSteps
        {form}
        {name}
        bind:answers
        upload={previewUpload}
        {files}
        {fileRules}
        onsubmit={() => Promise.resolve(true)}
        {intro}
      >
        {#snippet status()}
          <p class="note">This is a preview. Answers aren't saved and files stay on this computer.</p>
        {/snippet}
        {#snippet submit()}
          <button type="submit" disabled title="Submissions are off in the preview">Submit {name}</button>
        {/snippet}
      </ApplicationSteps>
    {/if}
  </ApplicantPage>
</div>

<style>
  .preview-banner {
    margin: 0;
    padding: 0.5rem 1rem;
    background: var(--surface);
    color: var(--text-muted);
    font-size: 0.875rem;
    text-align: center;
  }

  .intro,
  .note {
    color: var(--text-muted);
  }

  .intro:last-child {
    margin-bottom: 0;
  }
</style>

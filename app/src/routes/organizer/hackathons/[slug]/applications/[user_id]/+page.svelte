<script lang="ts">
  import { page } from "$app/state";
  import ApplicationReview from "$lib/components/organizer/ApplicationReview.svelte";
  import type { PageProps } from "./$types";

  let { data }: PageProps = $props();

  const slug = $derived(page.params.slug ?? "");
  const userId = $derived(page.params.user_id ?? "");
</script>

<p>
  {#if data.other}
    <a href={`../?form=${data.other.slug}`}>Back to {data.other.title} responses</a>
  {:else}
    <a href="../">Back to applications</a>
  {/if}
</p>

{#key `${slug}/${userId}/${data.other?.slug}`}
  <ApplicationReview
    {slug}
    {userId}
    formSlug={data.other?.slug}
    takesDecisions={data.other?.kind !== "information"}
    confirmationDeadline={data.other ? null : data.hackathon.settings.confirmation_deadline}
    allowTravelRequests={data.hackathon.settings.allow_travel_requests ?? false}
  />
{/key}

<style>
  a {
    color: var(--text);
  }
</style>

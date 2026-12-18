<script lang="ts">
  import { page } from "$app/state";
  import ApplicationReview from "$lib/components/organizer/ApplicationReview.svelte";
  import type { PageProps } from "./$types";

  let { data }: PageProps = $props();

  const slug = $derived(page.params.slug ?? "");
  const userId = $derived(page.params.user_id ?? "");
</script>

<p><a href="../">Back to applications</a></p>

{#key `${slug}/${userId}`}
  <ApplicationReview
    {slug}
    {userId}
    confirmationDeadline={data.hackathon.settings.confirmation_deadline}
    allowTravelRequests={data.hackathon.settings.allow_travel_requests ?? false}
  />
{/key}

<style>
  a {
    color: var(--text);
  }
</style>

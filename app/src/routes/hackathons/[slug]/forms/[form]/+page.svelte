<script lang="ts">
  import { page } from "$app/state";
  import FormPage from "$lib/applications/FormPage.svelte";
</script>

{#key page.params.form}
  <FormPage formSlug={page.params.form} />
{/key}

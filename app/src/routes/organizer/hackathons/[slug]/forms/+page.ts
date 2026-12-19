import { loadOrganizerForms } from "$lib/organizer-access";
import type { PageLoad } from "./$types";

export const load: PageLoad = async ({ params, parent }) => {
  await parent();
  return { list: await loadOrganizerForms(params.slug) };
};

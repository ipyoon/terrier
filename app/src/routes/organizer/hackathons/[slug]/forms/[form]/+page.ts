import { loadOrganizerForm } from "$lib/organizer-access";
import type { PageLoad } from "./$types";

export const load: PageLoad = async ({ params, parent }) => {
  await parent();
  return loadOrganizerForm(params.slug, params.form);
};

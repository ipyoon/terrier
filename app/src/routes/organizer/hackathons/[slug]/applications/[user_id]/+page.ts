import { loadOrganizerForm, loadOrganizerHackathon } from "$lib/organizer-access";
import type { PageLoad } from "./$types";

export const load: PageLoad = async ({ params, parent, url }) => {
  await parent();

  const formSlug = url.searchParams.get("form");
  const [{ hackathon }, other] = await Promise.all([
    loadOrganizerHackathon(params.slug),
    formSlug === null ? null : loadOrganizerForm(params.slug, formSlug),
  ]);

  return { hackathon, other: other?.form ?? null };
};

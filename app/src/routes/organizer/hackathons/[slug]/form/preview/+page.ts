import { loadOrganizerForm, loadOrganizerHackathon, requireOrganizer } from "$lib/organizer-access";
import type { PageLoad } from "./$types";

// The preview skips the organizer layout and checks access independently.
export const prerender = false;
export const ssr = false;

export const load: PageLoad = async ({ params, url }) => {
  await requireOrganizer(url, params.slug);

  const formSlug = url.searchParams.get("form");
  const [{ hackathon }, other] = await Promise.all([
    loadOrganizerHackathon(params.slug),
    formSlug === null ? null : loadOrganizerForm(params.slug, formSlug),
  ]);

  return { hackathon, other: other?.form ?? null };
};

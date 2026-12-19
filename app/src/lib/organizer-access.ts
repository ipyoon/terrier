import { error, redirect } from "@sveltejs/kit";
import { api } from "$lib/api/client";
import { listForms } from "$lib/applications/forms";

export async function requireOrganizer(url: URL, slug?: string) {
  const { response } =
    slug === undefined
      ? await api.GET("/api/organizer-access")
      : await api.GET("/api/hackathons/{slug}/organizer-access", {
          params: { path: { slug } },
        });

  if (response.status === 204) return;
  if (response.status === 401) {
    const query = new URLSearchParams({ return_to: url.pathname + url.search });
    redirect(303, `/api/auth/login?${query}`);
  }
  if (response.status === 403) {
    error(403, {
      message: "Access denied",
      detail: "Your account doesn't have permission to open this organizer page.",
    });
  }

  if (response.status === 404) throwMissingHackathon();

  error(500, {
    message: "Couldn't check organizer access",
    detail: "Try again in a moment.",
  });
}

function throwMissingHackathon(): never {
  error(404, {
    message: "Hackathon not found",
    detail: "Check the address. The hackathon may no longer be active.",
  });
}

export async function loadOrganizerHackathon(slug: string) {
  const { data, response } = await api.GET("/api/hackathons/{slug}", {
    params: { path: { slug } },
  });

  if (!data) {
    if (response.status === 404) throwMissingHackathon();
    error(response.status, "Couldn't load this hackathon");
  }

  return { hackathon: data };
}

/** Loads the hackathon's other forms, which include unopened ones for people who can edit them. */
export async function loadOrganizerForms(slug: string) {
  const { data, response } = await listForms(slug);

  if (!data) {
    if (response.status === 404) throwMissingHackathon();
    error(response.status, "Couldn't load this hackathon's forms");
  }

  return data;
}

export async function loadOrganizerForm(slug: string, formSlug: string) {
  const list = await loadOrganizerForms(slug);
  const form = list.forms.find((listed) => listed.slug === formSlug);

  if (!form) {
    error(404, {
      message: "Form not found",
      detail: "It may have been deleted, or your account may not have access to it.",
    });
  }

  return { form, list };
}

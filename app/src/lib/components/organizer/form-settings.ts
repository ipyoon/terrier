import { api } from "$lib/api/client";
import type { Audience, FormKind, HackathonForm, ListedForm } from "$lib/applications/forms";
import { fromLocalInput, toLocalInput } from "$lib/datetime";

export const audienceLabels: Record<Audience, string> = {
  applicants: "Applicants",
  accepted: "Accepted applicants",
  attendees: "Confirmed attendees",
  judges: "Judges",
  sponsors: "Sponsors",
  organizers: "Organizers",
};

export const audiences: Audience[] = [
  "applicants",
  "accepted",
  "attendees",
  "judges",
  "sponsors",
  "organizers",
];

export const kindLabels: Record<FormKind, string> = {
  information: "Information only",
  decision: "Accept, waitlist or reject",
};

/** Everything about a form except its questions, as the settings inputs hold it. */
export type FormSettings = {
  slug: string;
  title: string;
  description: string;
  kind: FormKind;
  audience: Audience[];
  /** Times are `datetime-local` values, or empty when not set. */
  opensAt: string;
  closesAt: string;
  allowEdits: boolean;
  lockEditsOnDecision: boolean;
};

export const emptySettings = (): FormSettings => ({
  slug: "",
  title: "",
  description: "",
  kind: "information",
  audience: [],
  opensAt: "",
  closesAt: "",
  allowEdits: true,
  lockEditsOnDecision: false,
});

export function toSettings(form: HackathonForm): FormSettings {
  return {
    slug: form.slug,
    title: form.title,
    description: form.description ?? "",
    kind: form.kind,
    audience: [...form.audience],
    opensAt: toLocalInput(form.opens_at ?? ""),
    closesAt: toLocalInput(form.closes_at ?? ""),
    allowEdits: form.allow_edits ?? true,
    lockEditsOnDecision: form.lock_edits_on_decision ?? false,
  };
}

export function toForm(
  settings: FormSettings,
  questions: Pick<HackathonForm, "form_schema" | "file_fields">,
): HackathonForm {
  return {
    slug: settings.slug.trim(),
    title: settings.title.trim(),
    description: settings.description.trim(),
    kind: settings.kind,
    audience: settings.audience,
    opens_at: settings.opensAt === "" ? null : fromLocalInput(settings.opensAt),
    closes_at: settings.closesAt === "" ? null : fromLocalInput(settings.closesAt),
    allow_edits: settings.allowEdits,
    lock_edits_on_decision: settings.lockEditsOnDecision,
    ...questions,
  };
}

/** The saved part of a listed form, without the caller's own response. */
function definition(listed: ListedForm): HackathonForm {
  return {
    slug: listed.slug,
    title: listed.title,
    description: listed.description,
    kind: listed.kind,
    audience: listed.audience,
    opens_at: listed.opens_at,
    closes_at: listed.closes_at,
    allow_edits: listed.allow_edits,
    lock_edits_on_decision: listed.lock_edits_on_decision,
    form_schema: listed.form_schema,
    file_fields: listed.file_fields,
  };
}

/**
 * Adds `form`, replaces the saved form with its slug, or with `null` deletes the form `formSlug`.
 * Field errors are keyed relative to the form, such as `title`.
 */
export async function saveForm(
  slug: string,
  saved: { forms: ListedForm[]; version: number },
  formSlug: string,
  form: HackathonForm | null,
) {
  const forms = saved.forms.map((listed) => definition(listed));
  const found = forms.findIndex((other) => other.slug === formSlug);
  const index = found === -1 ? forms.length : found;

  forms.splice(index, 1, ...(form === null ? [] : [form]));

  const { data, error, response } = await api.PATCH("/api/hackathons/{slug}", {
    params: { path: { slug } },
    body: { version: saved.version, forms },
  });

  if (data) return { version: data.version, problem: null };

  const prefix = `forms[${index}].`;

  return {
    version: null,
    problem: {
      status: response.status,
      code: error?.code,
      message: error?.message,
      fields: Object.fromEntries(
        Object.entries(error?.fields ?? {}).map(([key, message]) => [
          key.startsWith(prefix) ? key.slice(prefix.length) : key,
          message,
        ]),
      ),
    },
  };
}

/** A link name made from a title, such as `travel-form` for "Travel form". */
export function slugify(title: string) {
  return title
    .normalize("NFKD")
    .toLowerCase()
    .replaceAll(/[\u0300-\u036F]/gu, "")
    .replaceAll(/[^a-z0-9]+/gu, "-")
    .slice(0, 80)
    .replaceAll(/^-|-$/gu, "");
}

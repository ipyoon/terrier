import { api } from "$lib/api/client";
import type { components } from "$lib/api/schema";
import type { FileRules, Form } from "$lib/forms/types";

type Schemas = components["schemas"];

export type HackathonForm = Schemas["HackathonForm"];

export type ListedForm = Schemas["ListedForm"];

export type Audience = Schemas["Audience"];

export type FormKind = Schemas["FormKind"];

/** The rules for filling in the hackathon application or one of its other forms. */
export type FillableForm = {
  schema: Form;
  fileRules: Record<string, FileRules>;
  opensAt: string | null;
  closesAt: string | null;
  allowEdits: boolean;
  /** Whether the signed-in person is in the form's audience. */
  invited: boolean;
};

/** The rules for `other`, or for the hackathon application when it is `null`. */
export function fillableForm(settings: Schemas["Settings"], other: ListedForm | null) {
  return other === null ? applicationForm(settings) : otherForm(other);
}

export function applicationForm(settings: Schemas["Settings"]): FillableForm {
  return {
    schema: settings.application_schema,
    fileRules: settings.file_fields ?? {},
    opensAt: null,
    closesAt: settings.application_deadline,
    allowEdits: settings.allow_application_edits !== false,
    invited: true,
  };
}

export function otherForm(form: ListedForm): FillableForm {
  return {
    schema: form.form_schema,
    fileRules: form.file_fields ?? {},
    opensAt: form.opens_at ?? null,
    closesAt: form.closes_at ?? null,
    allowEdits: form.allow_edits !== false,
    invited: form.invited,
  };
}

/** Whether a form accepts answers from the signed-in person at `now`. */
export function isOpen(form: Pick<FillableForm, "opensAt" | "closesAt" | "invited">, now: number) {
  return (
    form.invited &&
    (form.opensAt === null || Date.parse(form.opensAt) <= now) &&
    (form.closesAt === null || Date.parse(form.closesAt) > now)
  );
}

/** Whether the signed-in person can change their saved `application`, or start one when it is `null`. */
export function isEditable(
  form: FillableForm,
  application: Schemas["Application"] | null,
  now: number,
) {
  const status = application?.status ?? null;
  const canResubmit = status === "pending" && form.allowEdits && application?.edits_locked !== true;

  return isOpen(form, now) && (status === null || canResubmit);
}

/** Whether a listed form concerns the signed-in person. Organizers also get forms meant only for others. */
export function concernsMe(form: ListedForm, now: number) {
  const opened =
    form.opens_at === null || form.opens_at === undefined || Date.parse(form.opens_at) <= now;

  return Boolean(form.response) || (form.invited && opened);
}

export function listForms(slug: string) {
  return api.GET("/api/hackathons/{slug}/forms", { params: { path: { slug } } });
}

type Answered = { status?: string | null; attendance_status?: string | null };

/** The label and style for where a saved application or response stands. */
export function statusLabel({ status, attendance_status: attendance }: Answered, kind: FormKind) {
  switch (status ?? null) {
    case null:
      return { label: "Draft", kind: "neutral" };
    case "pending":
      return kind === "information"
        ? { label: "Submitted", kind: "success" }
        : { label: "Under review", kind: "warning" };
    case "withdrawn":
      return { label: "Withdrawn", kind: "neutral" };
    case "accepted":
      if (attendance === "confirmed") return { label: "Attendance confirmed", kind: "success" };
      if (attendance === "declined") return { label: "Offer declined", kind: "neutral" };
      return { label: "Accepted", kind: "success" };
    case "waitlisted":
      return { label: "Waitlisted", kind: "" };
    case "rejected":
      return { label: "Rejected", kind: "rejected" };
    default:
      return { label: status ?? "", kind: "neutral" };
  }
}

import type { components } from "../api/schema.d.ts";

type Application = components["schemas"]["Application"];

/** Replaces the matching applications in place. Applications that aren't listed are ignored. */
export function updateApplications(applications: Application[], changed: Application[]) {
  const byId = new Map(changed.map((application) => [application.id, application]));
  return applications.map((application) => byId.get(application.id) ?? application);
}

/** Applications with the given status, or all of them when it is empty. */
export function withStatus(applications: Application[], status: string) {
  return status
    ? applications.filter((application) => application.status === status)
    : applications;
}

const decisions = new Set(["accepted", "waitlisted", "rejected"]);

/** Whether the applicant can see the decision. */
export function isReleased(application: Application) {
  return typeof application.decision_released_at === "string";
}

/** A recorded decision the applicant can't see yet. */
export function isPreliminary(application: Application) {
  return decisions.has(application.status ?? "") && !isReleased(application);
}

/** Applications that can take a new decision: not withdrawn and not confirmed attendees. */
export function decidable(applications: Application[]) {
  return applications.filter(
    (application) =>
      application.status !== "withdrawn" && application.attendance_status !== "confirmed",
  );
}

/** Whether giving `status` to these applications changes a released acceptance or rejection. */
export function needsReason(applications: Application[], status: string) {
  return applications.some(
    (application) =>
      isReleased(application) &&
      application.status !== status &&
      (application.status === "accepted" || application.status === "rejected"),
  );
}

/** How many applications have each status, such as "2 accepted, 1 rejected". */
export function describeStatuses(applications: Application[]) {
  const counts = new Map<string, number>();
  for (const application of applications) {
    const status = application.status ?? "draft";
    counts.set(status, (counts.get(status) ?? 0) + 1);
  }
  return [...counts].map(([status, count]) => `${count} ${status}`).join(", ");
}

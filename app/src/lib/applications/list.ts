import type { components } from "../api/schema.d.ts";

type Application = components["schemas"]["Application"];

/** Replaces the matching applications in place. Applications that aren't listed are ignored. */
export function updateApplications(applications: Application[], changed: Application[]) {
  const byId = new Map(changed.map((application) => [application.id, application]));
  return applications.map((application) => {
    const update = byId.get(application.id);
    return update ? { ...application, ...update } : application;
  });
}

/** A recorded decision the applicant can't see yet. */
export function isPreliminary(application: Application) {
  return typeof application.published_status === "string";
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
  return applications.some((application) => {
    const published = application.published_status ?? application.status;
    return (
      application.status !== status &&
      published !== status &&
      (published === "accepted" || published === "rejected")
    );
  });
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

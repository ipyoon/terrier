import assert from "node:assert/strict";
import { test } from "node:test";
import {
  decidable,
  describeStatuses,
  isPreliminary,
  needsReason,
  setChecked,
  updateApplications,
} from "./list.ts";
import { applyView, emptyView } from "./table-view.ts";

const application = (id: string, status: string, released = false) => ({
  id,
  status,
  user_id: `user-${id}`,
  applicant: { display_name: id, email: `${id}@example.com` },
  data: {},
  files: [],
  version: 1,
  published_status:
    !released && ["accepted", "rejected", "waitlisted"].includes(status) ? "pending" : null,
  decision_released_at: released ? "2026-12-08T00:00:00Z" : null,
});
const showOnly = (applications: Parameters<typeof applyView>[0], status: string) =>
  applyView(applications, [], { ...emptyView(), statuses: status ? [status] : null });
const ids = (applications: { id: string }[]) => applications.map(({ id }) => id);

const listed = [
  application("a", "pending"),
  application("b", "pending"),
  application("c", "pending"),
];

void test("updates applications in place when unfiltered", () => {
  const updated = showOnly(
    updateApplications(listed, [application("b", "accepted"), application("c", "rejected")]),
    "",
  );

  assert.deepEqual(ids(updated), ["a", "b", "c"]);
  assert.equal(updated[1].status, "accepted");
  assert.equal(updated[2].status, "rejected");
  assert.equal(listed[1].status, "pending");
});

void test("hides an application that leaves the filter and restores its position when it returns", () => {
  const accepted = listed.map(({ id }) => application(id, "accepted"));
  const rejected = updateApplications(accepted, [application("b", "rejected")]);
  assert.deepEqual(ids(showOnly(rejected, "accepted")), ["a", "c"]);

  const restored = updateApplications(rejected, [application("b", "accepted")]);
  assert.deepEqual(ids(showOnly(restored, "accepted")), ["a", "b", "c"]);
});

void test("ignores an application that isn't listed", () => {
  assert.deepEqual(updateApplications(listed, [application("d", "accepted")]), listed);
});

void test("only unreleased decisions are preliminary", () => {
  assert.equal(isPreliminary(application("a", "accepted")), true);
  assert.equal(isPreliminary(application("a", "waitlisted")), true);
  assert.equal(isPreliminary(application("a", "accepted", true)), false);
  assert.equal(
    isPreliminary({ ...application("a", "accepted", true), published_status: "waitlisted" }),
    true,
  );
  assert.equal(isPreliminary(application("a", "pending")), false);
  assert.equal(isPreliminary(application("a", "withdrawn")), false);
});

void test("skips withdrawn applications and confirmed attendees", () => {
  const confirmed = { ...application("c", "accepted", true), attendance_status: "confirmed" };

  assert.deepEqual(
    ids(decidable([application("a", "pending"), application("b", "withdrawn"), confirmed])),
    ["a"],
  );
});

void test("asks for a reason only to change a released acceptance or rejection", () => {
  assert.equal(needsReason([application("a", "accepted")], "rejected"), false);
  assert.equal(needsReason([application("a", "waitlisted", true)], "accepted"), false);
  assert.equal(needsReason([application("a", "accepted", true)], "accepted"), false);
  assert.equal(
    needsReason([application("a", "pending"), application("b", "rejected", true)], "accepted"),
    true,
  );
});

void test("summarizes statuses", () => {
  assert.equal(
    describeStatuses([
      application("a", "accepted"),
      application("b", "rejected"),
      application("c", "accepted"),
    ]),
    "2 accepted, 1 rejected",
  );
});

void test("decision filters prioritize the new unpublished decision", () => {
  const rows = [
    application("undecided", "pending"),
    application("released", "waitlisted", true),
    { ...application("staged", "accepted", true), published_status: "waitlisted" },
  ];
  assert.deepEqual(ids(applyView(rows, [], { ...emptyView(), decisions: ["Not released"] })), [
    "staged",
  ]);
});

void test("checking rows keeps rows hidden by a search checked", () => {
  const checked = setChecked(["user-a"], ["user-b"], true);
  assert.deepEqual(checked, ["user-a", "user-b"]);
  assert.deepEqual(setChecked(checked, ["user-a"], true), ["user-a", "user-b"]);
});

void test("unchecking shown rows leaves hidden checked rows alone", () => {
  assert.deepEqual(setChecked(["user-a", "user-b", "user-c"], ["user-b", "user-c"], false), [
    "user-a",
  ]);
});

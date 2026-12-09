import assert from "node:assert/strict";
import { test } from "node:test";
import type { components } from "../api/schema.d.ts";
import {
  applyView,
  choiceValues,
  displayAnswer,
  emptyView,
  matchesFilter,
  nextSort,
  type Question,
  restoreView,
  serializeView,
  type TableView,
  toggleValue,
} from "./table-view.ts";

type Application = components["schemas"]["Application"];

const travel: Question = {
  id: "travel",
  label: "Travel reimbursement",
  type: "single_choice",
  required: false,
  options: [
    { id: "yes", label: "Yes, please" },
    { id: "no", label: "No thanks" },
  ],
};
const diet: Question = {
  id: "diet",
  label: "Diet",
  type: "multi_choice",
  required: false,
  options: [
    { id: "vegan", label: "Vegan" },
    { id: "halal", label: "Halal" },
  ],
};
const age: Question = { id: "age", label: "Age", type: "integer", required: false };
const school: Question = { id: "school", label: "School", type: "text", required: false };
const minor: Question = { id: "minor", label: "Under 18", type: "checkbox", required: false };
const questions = [travel, diet, age, school, minor];

function application(
  name: string,
  status: string,
  submitted: string,
  data: Application["data"] = {},
): Application {
  return {
    id: name,
    user_id: name,
    applicant: { display_name: name, email: `${name.toLowerCase()}@example.com` },
    status,
    submitted_at: submitted,
    data,
    files: [],
    version: 1,
  };
}

const applications = [
  application("Carol", "accepted", "2026-01-03T00:00:00Z", {
    travel: "yes",
    age: 21,
    school: "CMU",
  }),
  application("alice", "pending", "2026-01-01T00:00:00Z", {
    travel: "no",
    age: "19",
    diet: ["vegan"],
  }),
  application("Bob", "rejected", "2026-01-02T00:00:00Z", { diet: ["vegan", "halal"], minor: true }),
];

const names = (list: Application[]) => list.map((item) => item.applicant.display_name);
const view = (changes: Partial<TableView>): TableView => ({ ...emptyView(), ...changes });

const sortedBy = (column: "name" | "status" | "submitted", direction: "asc" | "desc") =>
  names(applyView(applications, questions, view({ sort: { column, direction } })));

const sortedByAnswer = (id: string, direction: "asc" | "desc") =>
  names(
    applyView(
      applications,
      questions,
      view({ columns: [id], sort: { column: `field:${id}`, direction } }),
    ),
  );

const range = (min: number | null, max: number | null) => ({ kind: "range" as const, min, max });

void test("cycles a column through ascending, descending and default order", () => {
  assert.deepEqual(nextSort(null, "name"), { column: "name", direction: "asc" });
  assert.deepEqual(nextSort({ column: "name", direction: "asc" }, "name"), {
    column: "name",
    direction: "desc",
  });
  assert.equal(nextSort({ column: "name", direction: "desc" }, "name"), null);
  assert.deepEqual(nextSort({ column: "name", direction: "desc" }, "email"), {
    column: "email",
    direction: "asc",
  });
});

void test("keeps the server order without a sort", () => {
  assert.deepEqual(names(applyView(applications, questions, emptyView())), [
    "Carol",
    "alice",
    "Bob",
  ]);
});

void test("sorts built-in columns", () => {
  assert.deepEqual(sortedBy("name", "asc"), ["alice", "Bob", "Carol"]);
  assert.deepEqual(sortedBy("name", "desc"), ["Carol", "Bob", "alice"]);
  assert.deepEqual(sortedBy("status", "asc"), ["alice", "Carol", "Bob"]);
  assert.deepEqual(sortedBy("submitted", "desc"), ["Carol", "Bob", "alice"]);
});

void test("sorts answers by label or number and keeps blanks last", () => {
  assert.deepEqual(sortedByAnswer("travel", "asc"), ["alice", "Carol", "Bob"]);
  assert.deepEqual(sortedByAnswer("travel", "desc"), ["Carol", "alice", "Bob"]);
  assert.deepEqual(sortedByAnswer("age", "asc"), ["alice", "Carol", "Bob"]);
  assert.deepEqual(sortedByAnswer("age", "desc"), ["Carol", "alice", "Bob"]);
  assert.deepEqual(sortedByAnswer("minor", "desc"), ["Bob", "Carol", "alice"]);
});

void test("shows option labels instead of option IDs", () => {
  assert.equal(displayAnswer(travel, "yes"), "Yes, please");
  assert.equal(displayAnswer(diet, ["vegan", "halal"]), "Vegan, Halal");
  assert.equal(displayAnswer(diet, ["removed"]), "removed");
  assert.equal(displayAnswer(minor, null), "No");
  assert.equal(displayAnswer(age, 21), "21");
  assert.equal(displayAnswer(school, null), "");
});

void test("filters by status", () => {
  const shown = applyView(applications, questions, view({ statuses: ["pending", "rejected"] }));
  assert.deepEqual(names(shown), ["alice", "Bob"]);
  assert.deepEqual(applyView(applications, questions, view({ statuses: [] })), []);
});

void test("filters choices, including unanswered questions", () => {
  assert.equal(matchesFilter(travel, "yes", { kind: "choices", values: ["yes"] }), true);
  assert.equal(matchesFilter(travel, undefined, { kind: "choices", values: ["yes"] }), false);
  assert.equal(matchesFilter(travel, undefined, { kind: "choices", values: [""] }), true);
  assert.equal(
    matchesFilter(diet, ["vegan", "halal"], { kind: "choices", values: ["halal"] }),
    true,
  );
  assert.equal(matchesFilter(diet, [], { kind: "choices", values: [""] }), true);
  assert.equal(matchesFilter(minor, undefined, { kind: "choices", values: ["false"] }), true);
  assert.equal(matchesFilter(minor, true, { kind: "choices", values: ["false"] }), false);
});

void test("filters text by a case-insensitive substring of the shown answer", () => {
  assert.equal(matchesFilter(school, "Carnegie Mellon", { kind: "text", query: " mellon " }), true);
  assert.equal(matchesFilter(school, undefined, { kind: "text", query: "mellon" }), false);
  assert.equal(matchesFilter(school, undefined, { kind: "text", query: "" }), true);
  assert.equal(matchesFilter(travel, "yes", { kind: "text", query: "please" }), true);
});

void test("filters numbers by an inclusive range", () => {
  assert.equal(matchesFilter(age, 21, range(18, 21)), true);
  assert.equal(matchesFilter(age, "19", range(20, null)), false);
  assert.equal(matchesFilter(age, 30, range(null, 25)), false);
  assert.equal(matchesFilter(age, undefined, range(18, null)), false);
  assert.equal(matchesFilter(age, undefined, range(null, null)), true);
});

void test("applies only filters on shown columns", () => {
  const filters = { travel: { kind: "choices" as const, values: ["yes"] } };

  assert.deepEqual(
    names(applyView(applications, questions, view({ columns: ["travel"], filters }))),
    ["Carol"],
  );
  assert.equal(applyView(applications, questions, view({ filters })).length, 3);
});

void test("toggles checkbox values and returns null once all are selected", () => {
  const all = ["a", "b", "c"];

  assert.deepEqual(toggleValue(null, "b", all), ["a", "c"]);
  assert.deepEqual(toggleValue(["c"], "a", all), ["a", "c"]);
  assert.equal(toggleValue(["a", "c"], "b", all), null);
});

void test("restores a saved view", () => {
  const saved: TableView = {
    columns: ["travel", "age", "school"],
    sort: { column: "field:age", direction: "desc" },
    statuses: ["pending"],
    decisions: ["Released"],
    filters: {
      travel: { kind: "choices", values: ["yes", ""] },
      age: { kind: "range", min: 18, max: null },
      school: { kind: "text", query: "cmu" },
    },
  };

  assert.deepEqual(restoreView(serializeView(saved), questions), saved);
});

void test("drops saved columns, filters and sorts for questions no longer on the form", () => {
  const saved = serializeView({
    columns: ["gone", "travel", "travel"],
    sort: { column: "field:gone", direction: "asc" },
    statuses: ["pending", "unknown"],
    decisions: null,
    filters: {
      gone: { kind: "text", query: "x" },
      travel: { kind: "choices", values: ["yes", "old"] },
    },
  });

  assert.deepEqual(restoreView(saved, questions), {
    columns: ["travel"],
    sort: null,
    statuses: ["pending"],
    decisions: null,
    filters: { travel: { kind: "choices", values: ["yes"] } },
  });
});

void test("drops saved filters that no longer fit the question", () => {
  const saved = serializeView({
    columns: ["travel", "age", "school"],
    sort: null,
    statuses: ["pending", "accepted", "waitlisted", "rejected", "withdrawn"],
    decisions: null,
    filters: {
      travel: { kind: "text", query: "yes" },
      age: { kind: "range", min: null, max: null },
      school: { kind: "text", query: "  " },
    },
  });

  assert.deepEqual(restoreView(saved, questions), view({ columns: ["travel", "age", "school"] }));
});

void test("starts from the default view when nothing readable was saved", () => {
  assert.deepEqual(restoreView(null, questions), emptyView());
  assert.deepEqual(restoreView("not json", questions), emptyView());
  assert.deepEqual(restoreView("[1, 2]", questions), emptyView());
  assert.deepEqual(
    restoreView('{"columns": "travel", "sort": {"column": "name"}}', questions),
    emptyView(),
  );
});

void test("keeps historical choices on a current question and restores their filters", () => {
  const old = {
    ...application("Old", "pending", "2026-01-01", {
      travel: "old",
      retired: "yes",
    }),
    submitted_choice_labels: {
      travel: { old: "Old travel option" },
      retired: { yes: "Yes" },
    },
  };
  const renamed = {
    ...application("Renamed", "pending", "2026-01-02", { travel: "yes" }),
    submitted_choice_labels: { travel: { yes: "Original yes" } },
  };
  const rows = [old, renamed];
  assert.equal(
    displayAnswer(travel, old.data.travel, old.submitted_choice_labels.travel),
    "Old travel option",
  );
  assert.equal(
    displayAnswer(travel, renamed.data.travel, renamed.submitted_choice_labels.travel),
    "Original yes",
  );
  assert.ok(
    choiceValues(travel, rows).some(
      ({ value, label }) => value === "old" && label === "Old travel option",
    ),
  );

  const saved = serializeView(
    view({
      columns: ["travel", "retired"],
      filters: { travel: { kind: "choices", values: ["old"] } },
    }),
  );
  const restored = restoreView(saved, [travel], rows);
  assert.deepEqual(restored.columns, ["travel"]);
  assert.deepEqual(names(applyView(rows, [travel], restored)), ["Old"]);
});

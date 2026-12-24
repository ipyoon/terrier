import assert from "node:assert/strict";
import { test } from "node:test";
import { emptyView, type Question, type TableView } from "./table-view.ts";
import { restoreView, serializeView } from "./table-view-storage.ts";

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
const age: Question = { id: "age", label: "Age", type: "integer", required: false };
const school: Question = { id: "school", label: "School", type: "text", required: false };
const questions = [travel, age, school];

const view = (changes: Partial<TableView>): TableView => ({ ...emptyView(), ...changes });

void test("restores a saved view", () => {
  const saved: TableView = {
    columns: ["travel", "age", "school"],
    sort: { column: "field:age", direction: "desc" },
    statuses: ["pending"],
    decisions: ["Released"],
    attendance: ["confirmed", ""],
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
    attendance: null,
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
    attendance: null,
    filters: { travel: { kind: "choices", values: ["yes"] } },
  });
});

void test("restores a view saved before the attendance column existed", () => {
  const saved = JSON.stringify({
    columns: [],
    sort: { column: "status", direction: "asc" },
    statuses: ["accepted"],
    decisions: null,
    filters: {},
  });

  assert.deepEqual(
    restoreView(saved, questions),
    view({ sort: { column: "status", direction: "asc" }, statuses: ["accepted"] }),
  );
  assert.deepEqual(
    restoreView(
      '{"attendance": ["confirmed", "unknown"], "sort": {"column": "attendance", "direction": "desc"}}',
      questions,
    ),
    view({ attendance: ["confirmed"], sort: { column: "attendance", direction: "desc" } }),
  );
});

void test("drops saved filters that no longer fit the question", () => {
  const saved = serializeView({
    columns: ["travel", "age", "school"],
    sort: null,
    statuses: ["pending", "accepted", "waitlisted", "rejected", "withdrawn"],
    decisions: null,
    attendance: null,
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

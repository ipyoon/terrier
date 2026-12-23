import assert from "node:assert/strict";
import { test } from "node:test";
import type { components } from "../api/schema.d.ts";
import { setColumns } from "./table-columns.ts";
import {
  applyView,
  choiceValues,
  displayApplicationAnswer,
  emptyView,
  type Question,
  type TableView,
} from "./table-view.ts";

type Application = components["schemas"]["Application"];

const resume: Question = { id: "resume", label: "Resume", type: "file", required: false };

function application(name: string, filename?: string): Application {
  const files =
    filename === undefined
      ? []
      : [
          {
            id: `${name}-file`,
            field: "resume",
            filename,
            content_type: "application/pdf",
            size: 1,
            uploaded_at: "2026-01-01T00:00:00Z",
            submitted: true,
          },
        ];
  return {
    id: name,
    user_id: name,
    applicant: { display_name: name, email: `${name}@example.com` },
    status: "pending",
    submitted_at: "2026-01-01T00:00:00Z",
    data: filename === undefined ? {} : { resume: `${name}-file` },
    files,
    version: 1,
  };
}

const rows = [application("Ada", "zeta.pdf"), application("Bob", "alpha.pdf"), application("Cy")];
const names = (list: Application[]) => list.map((item) => item.applicant.display_name);
const view = (changes: Partial<TableView>): TableView => ({
  ...emptyView(),
  columns: ["resume"],
  ...changes,
});

void test("file columns show the uploaded filename", () => {
  assert.equal(displayApplicationAnswer(resume, rows[0]), "zeta.pdf");
  assert.equal(displayApplicationAnswer(resume, rows[2]), "");
});

void test("file columns filter by whether a file was uploaded", () => {
  assert.deepEqual(
    choiceValues(resume).map(({ value }) => value),
    ["uploaded", ""],
  );
  const missing = view({ filters: { resume: { kind: "choices", values: [""] } } });
  const uploaded = view({ filters: { resume: { kind: "choices", values: ["uploaded"] } } });
  assert.deepEqual(names(applyView(rows, [resume], missing)), ["Cy"]);
  assert.deepEqual(names(applyView(rows, [resume], uploaded)), ["Ada", "Bob"]);
});

void test("file columns sort by filename with missing files last", () => {
  const sorted = view({ sort: { column: "field:resume", direction: "asc" } });
  assert.deepEqual(names(applyView(rows, [resume], sorted)), ["Bob", "Ada", "Cy"]);
});

void test("setColumns adds only missing columns and keeps columns outside the list", () => {
  const shown = setColumns(
    view({ columns: ["resume", "school"] }),
    ["age", "resume", "year"],
    true,
  );
  assert.deepEqual(shown.columns, ["resume", "school", "age", "year"]);
});

void test("setColumns hides columns with their filters and sort", () => {
  const before = view({
    columns: ["resume", "school"],
    filters: { resume: { kind: "choices", values: [""] }, school: { kind: "text", query: "cmu" } },
    sort: { column: "field:resume", direction: "asc" },
  });
  const hidden = setColumns(before, ["resume"], false);
  assert.deepEqual(hidden.columns, ["school"]);
  assert.deepEqual(Object.keys(hidden.filters), ["school"]);
  assert.equal(hidden.sort, null);
  const kept = setColumns(view({ sort: { column: "name", direction: "asc" } }), ["resume"], false);
  assert.deepEqual(kept.sort, { column: "name", direction: "asc" });
});

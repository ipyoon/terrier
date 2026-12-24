import type { components } from "../api/schema.d.ts";
import { choiceValues } from "./table-answers.ts";
import {
  attendanceStatuses,
  decisionStates,
  emptyView,
  type FieldFilter,
  filterKind,
  type Question,
  type SortColumn,
  statuses,
  type TableView,
} from "./table-view.ts";

type Application = components["schemas"]["Application"];

export const viewStorageKey = (slug: string) => `terrier.applications-view.${slug}`;

export const serializeView = (view: TableView) => JSON.stringify(view);

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const isSortColumn = (column: unknown, columns: string[]): column is SortColumn =>
  column === "name" ||
  column === "email" ||
  column === "status" ||
  column === "attendance" ||
  column === "submitted" ||
  (typeof column === "string" &&
    column.startsWith("field:") &&
    columns.includes(column.slice("field:".length)));

const isNumberOrNull = (value: unknown): value is number | null =>
  value === null || (typeof value === "number" && Number.isFinite(value));

function restoreFilter(
  question: Question,
  saved: unknown,
  applications: Application[],
): FieldFilter | null {
  if (!isRecord(saved) || saved.kind !== filterKind(question.type)) return null;

  switch (saved.kind) {
    case "choices": {
      const savedValues: unknown = saved.values;
      if (!Array.isArray(savedValues)) return null;

      const known = choiceValues(question, applications).map((choice) => choice.value);
      const values = known.filter((value) => savedValues.includes(value));
      return values.length === known.length ? null : { kind: "choices", values };
    }
    case "text":
      return typeof saved.query === "string" && saved.query.trim() !== ""
        ? { kind: "text", query: saved.query }
        : null;
    case "range":
      return isNumberOrNull(saved.min) &&
        isNumberOrNull(saved.max) &&
        (saved.min !== null || saved.max !== null)
        ? { kind: "range", min: saved.min, max: saved.max }
        : null;
    default:
      return null;
  }
}

function restoreSelection(saved: unknown, options: string[]) {
  if (!Array.isArray(saved)) return null;
  const shown = options.filter((option) => saved.includes(option));
  return shown.length === options.length ? null : shown;
}

/**
 * Reads a view saved by {@link serializeView}. Columns for questions no longer on the form are
 * dropped with their filters and sort, and anything unreadable starts from the default view.
 */
export function restoreView(
  saved: string | null,
  questions: Question[],
  applications: Application[] = [],
): TableView {
  const view = emptyView();
  if (saved === null) return view;

  let parsed: unknown;
  try {
    parsed = JSON.parse(saved);
  } catch {
    return view;
  }
  if (!isRecord(parsed)) return view;

  const byId = new Map(questions.map((question) => [question.id, question]));

  if (Array.isArray(parsed.columns)) {
    view.columns = [...new Set(parsed.columns)].filter(
      (id): id is string => typeof id === "string" && byId.has(id),
    );
  }

  view.statuses = restoreSelection(parsed.statuses, statuses);
  view.decisions = restoreSelection(parsed.decisions, decisionStates);
  view.attendance = restoreSelection(parsed.attendance, attendanceStatuses);

  if (isRecord(parsed.filters)) {
    for (const id of view.columns) {
      const filter = restoreFilter(byId.get(id)!, parsed.filters[id], applications);
      if (filter) view.filters[id] = filter;
    }
  }

  const sort = parsed.sort;
  if (
    isRecord(sort) &&
    isSortColumn(sort.column, view.columns) &&
    (sort.direction === "asc" || sort.direction === "desc")
  ) {
    view.sort = { column: sort.column, direction: sort.direction };
  }

  return view;
}

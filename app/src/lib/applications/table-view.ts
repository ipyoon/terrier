import {
  answerValues,
  choiceValues,
  displayAnswer,
  displayApplicationAnswer,
} from "./table-answers.ts";
export { choiceValues, displayAnswer, displayApplicationAnswer } from "./table-answers.ts";
import { isPreliminary } from "./list.ts";
import type { components } from "../api/schema.d.ts";

type Application = components["schemas"]["Application"];
type Answer = components["schemas"]["Answer"];
export type Question = components["schemas"]["Field"];

export const decisionStates = ["Released", "Not released", "Undecided"];

export function decisionState(application: Application) {
  if (isPreliminary(application)) return "Not released";
  return typeof application.decision_released_at === "string" ? "Released" : "Undecided";
}

export const statuses = ["pending", "accepted", "waitlisted", "rejected", "withdrawn"];

/** A built-in column, or `field:` followed by the ID of an added question column. */
export type SortColumn = "name" | "email" | "status" | "submitted" | `field:${string}`;

export type Sort = { column: SortColumn; direction: "asc" | "desc" };

/** `choices` lists the values to show; `""` stands for no answer. */
export type FieldFilter =
  | { kind: "choices"; values: string[] }
  | { kind: "text"; query: string }
  | { kind: "range"; min: number | null; max: number | null };

export type TableView = {
  /** Question IDs shown as columns, in order. */
  columns: string[];
  sort: Sort | null;
  /** Statuses to show, or `null` for all of them. */
  statuses: string[] | null;
  decisions: string[] | null;
  /** Filters keyed by the ID of an added question column. */
  filters: Record<string, FieldFilter>;
};

export const emptyView = (): TableView => ({
  columns: [],
  sort: null,
  statuses: null,
  decisions: null,
  filters: {},
});

const choiceTypes = new Set<Question["type"]>([
  "single_choice",
  "dropdown",
  "multi_choice",
  "checkbox",
]);

export function filterKind(type: Question["type"]): FieldFilter["kind"] {
  if (choiceTypes.has(type)) return "choices";
  return type === "number" || type === "integer" ? "range" : "text";
}

function answerNumber(answer: Answer | undefined) {
  if (typeof answer === "number") return answer;
  if (typeof answer !== "string" || answer.trim() === "") return null;

  const value = Number(answer);
  return Number.isFinite(value) ? value : null;
}

export function isFilterActive(filter: FieldFilter) {
  if (filter.kind === "text") return filter.query.trim() !== "";
  if (filter.kind === "range") return filter.min !== null || filter.max !== null;
  return true;
}

export function matchesFilter(question: Question, answer: Answer | undefined, filter: FieldFilter) {
  if (filter.kind === "choices") {
    return answerValues(question, answer).some((value) => filter.values.includes(value));
  }
  if (filter.kind === "text") {
    return displayAnswer(question, answer)
      .toLowerCase()
      .includes(filter.query.trim().toLowerCase());
  }
  if (!isFilterActive(filter)) return true;

  const value = answerNumber(answer);
  return (
    value !== null &&
    (filter.min === null || value >= filter.min) &&
    (filter.max === null || value <= filter.max)
  );
}

/**
 * Checks or unchecks `value` in a list of selected values, where `null` means all of `all` are
 * selected. Returns `null` again once every value is selected.
 */
export function toggleValue(selected: string[] | null, value: string, all: string[]) {
  const current = selected ?? all;
  const next = current.includes(value)
    ? current.filter((item) => item !== value)
    : all.filter((item) => item === value || current.includes(item));

  return next.length === all.length ? null : next;
}

/** Ascending, then descending, then back to the default order. */
export function nextSort(sort: Sort | null, column: SortColumn): Sort | null {
  if (sort?.column !== column) return { column, direction: "asc" };
  return sort.direction === "asc" ? { column, direction: "desc" } : null;
}

function sortValue(application: Application, column: SortColumn, questions: Map<string, Question>) {
  switch (column) {
    case "name":
      return application.applicant.display_name;
    case "email":
      return application.applicant.email;
    case "status": {
      const index = statuses.indexOf(application.status ?? "");
      return index === -1 ? null : index;
    }
    case "submitted":
      return typeof application.submitted_at === "string"
        ? Date.parse(application.submitted_at)
        : null;
  }

  const id = column.slice("field:".length);
  const question = questions.get(id);
  if (!question) return null;

  const answer = application.data[id];
  if (question.type === "checkbox") return answer === true ? 1 : 0;
  if (filterKind(question.type) === "range") return answerNumber(answer);
  return displayApplicationAnswer(question, application) || null;
}

function compare(
  a: string | number | null,
  b: string | number | null,
  direction: Sort["direction"],
) {
  // Blanks stay at the bottom in both directions, as in a spreadsheet.
  if (a === null || b === null) return a === b ? 0 : a === null ? 1 : -1;

  const order =
    typeof a === "number" && typeof b === "number"
      ? a - b
      : String(a).localeCompare(String(b), undefined, { numeric: true, sensitivity: "base" });

  return direction === "asc" ? order : -order;
}

/** The applications the view shows, in its order. Without a sort the given order is kept. */
export function applyView(applications: Application[], questions: Question[], view: TableView) {
  const byId = new Map(questions.map((question) => [question.id, question]));
  const filters = view.columns.flatMap((id) => {
    const question = byId.get(id);
    const filter = view.filters[id];
    return question === undefined || filter === undefined ? [] : [{ id, question, filter }];
  });

  const visible = applications.filter(
    (application) =>
      (view.statuses === null || view.statuses.includes(application.status ?? "")) &&
      (view.decisions === null || view.decisions.includes(decisionState(application))) &&
      filters.every(({ id, question, filter }) =>
        matchesFilter(question, application.data[id], filter),
      ),
  );

  const sort = view.sort;
  if (sort === null) return visible;

  return visible.toSorted((a, b) =>
    compare(sortValue(a, sort.column, byId), sortValue(b, sort.column, byId), sort.direction),
  );
}

export const viewStorageKey = (slug: string, formSlug?: string) =>
  `terrier.applications-view.${slug}${formSlug === undefined ? "" : `.${formSlug}`}`;

export const serializeView = (view: TableView) => JSON.stringify(view);

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const isSortColumn = (column: unknown, columns: string[]): column is SortColumn =>
  column === "name" ||
  column === "email" ||
  column === "status" ||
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

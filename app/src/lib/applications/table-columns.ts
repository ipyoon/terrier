import type { TableView } from "./table-view.ts";

/**
 * Shows or hides the columns for `ids`, keeping other columns. New columns go at the end in the
 * given order. Hiding a column also clears its filter and its sort.
 */
export function setColumns(view: TableView, ids: string[], on: boolean): TableView {
  const columns = on
    ? [...view.columns, ...ids.filter((id) => !view.columns.includes(id))]
    : view.columns.filter((id) => !ids.includes(id));
  const filters = Object.fromEntries(
    Object.entries(view.filters).filter(([id]) => columns.includes(id)),
  );
  const sortedColumn =
    view.sort !== null && view.sort.column.startsWith("field:")
      ? view.sort.column.slice("field:".length)
      : null;
  const sort = sortedColumn !== null && !columns.includes(sortedColumn) ? null : view.sort;
  return { ...view, columns, filters, sort };
}

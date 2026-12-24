<script lang="ts">
  import { page } from "$app/state";
  import { api } from "$lib/api/client";
  import type { components } from "$lib/api/schema";
  import {
    decidable,
    describeStatuses,
    isPreliminary,
    needsReason,
    setChecked,
    updateApplications,
  } from "$lib/applications/list";
  import { plainPrompt } from "$lib/forms/formatted-text";
  import {
    applyView,
    attendanceStatus,
    attendanceStatuses,
    choiceValues,
    displayApplicationAnswer,
    decisionState,
    decisionStates,
    emptyView,
    type FieldFilter,
    filterKind,
    isFilterActive,
    nextSort,
    type Question,
    type SortColumn,
    statuses,
    type TableView,
    toggleValue,
  } from "$lib/applications/table-view";
  import { restoreView, serializeView, viewStorageKey } from "$lib/applications/table-view-storage";
  import { setColumns } from "$lib/applications/table-columns";
  import ApplicationReview from "$lib/components/organizer/ApplicationReview.svelte";

  import DecisionEmailSettings from "$lib/components/organizer/DecisionEmailSettings.svelte";

  type Application = components["schemas"]["Application"];

  let applications = $state<Application[] | null>(null);
  let canManage = $state(false);
  let failure = $state<string | null>(null);

  const slug = $derived(page.params.slug ?? "");

  const messages: Record<number, string> = {
    401: "Sign in to view applications.",
    403: "You don't have access to this hackathon's applications.",
    404: "This hackathon doesn't exist or is no longer active.",
  };

  async function load(slug: string) {
    checked = [];
    applications = null;
    canManage = false;
    failure = null;

    try {
      const { data, response } = await api.GET("/api/hackathons/{slug}/applications", {
        params: { path: { slug } },
      });

      if (slug !== page.params.slug) return;
      if (data) {
        applications = data.applications;
        canManage = data.can_manage;
      }
      else failure = messages[response.status] ?? "Couldn't load applications. Try again.";
    } catch {
      if (slug !== page.params.slug) return;
      failure = "Couldn't reach the server. Check your connection and try again.";
    }
  }

  // Questions organizers can add as table columns, which exports include.
  let eventName = $state<string | null>(null);
  let emailDialog = $state<HTMLDialogElement>();
  let emailOpen = $state(false);
  let search = $state("");
  let questions = $state<Question[]>([]);
  let questionsError = $state<string | null>(null);
  let allowTravelRequests = $state(false);
  let confirmationDeadline = $state<string | null>(null);
  let recordedTravelRequestsOnly = $state(false);
  let confirmationWindowDays = $state<number | null>(null);
  let timeZone = $state("America/New_York");
  let view = $state<TableView>(emptyView());
  let viewSaving = $state(false);
  let viewError = $state<string | null>(null);

  $effect(() => {
    const current = slug;
    const initialLoad = load(current);
    questions = [];
    search = "";
    columnSearch = "";
    eventName = null;
    emailDialog?.close();
    questionsError = null;
    allowTravelRequests = false;
    confirmationDeadline = null;
    confirmationWindowDays = null;
    recordedTravelRequestsOnly = false;
    timeZone = "America/New_York";
    view = emptyView();
    viewSaving = false;
    viewError = null;

    void api
      .GET("/api/hackathons/{slug}", { params: { path: { slug: current } } })
      .then(async ({ data }) => {
        await initialLoad;
        if (current !== slug) return;
        if (!data) {
          questionsError = "Couldn't load the form questions. Reload to add answer columns or export answers.";
          return;
        }

        eventName = data.settings.name;
        recordedTravelRequestsOnly = data.settings.travel_request_question === "";
        allowTravelRequests = data.settings.allow_travel_requests ?? false;
        confirmationDeadline = data.settings.confirmation_deadline ?? null;
        confirmationWindowDays = data.settings.confirmation_window_days ?? null;
        timeZone = data.settings.time_zone ?? "America/New_York";
        questions = (data.settings.application_schema.sections ?? [])
          .flatMap((section) => section.rows.flat())
          .filter((field) => field.type !== "display_text");

        try {
          view = restoreView(localStorage.getItem(viewStorageKey(current)), questions, applications ?? []);
          viewSaving = true;
        } catch {
          viewError = "Your browser blocked saving table views, so changes last only until you leave this page.";
        }
      })
      .catch(() => {
        if (current !== slug) return;
        questionsError = "Couldn't reach the server to load the form questions.";
      });
  });

  $effect(() => {
    if (!viewSaving) return;

    const saved = serializeView(view);
    try {
      localStorage.setItem(viewStorageKey(slug), saved);
    } catch {
      viewError = "Couldn't save this table view in your browser, so changes last only until you leave this page.";
    }
  });

  const columns = $derived(
    view.columns.flatMap((id) => questions.filter((question) => question.id === id)),
  );
  const searchQuery = $derived(search.trim().toLowerCase());
  const visible = $derived.by(() => {
    const matching = (applications ?? []).filter(({ applicant }) =>
      applicant.display_name.toLowerCase().includes(searchQuery) ||
      applicant.email.toLowerCase().includes(searchQuery),
    );
    return applyView(matching, questions, view);
  });
  const fieldFiltered = $derived(Object.values(view.filters).some(isFilterActive));

  let statusFilter: HTMLButtonElement | undefined = $state();
  let reviewDialog: HTMLDialogElement | undefined = $state();
  let selected = $state<string | null>(null);
  let deciding = $state(false);
  let pressedBackdrop = false;

  function openReview(event: MouseEvent, userId: string) {
    // Let modified clicks open the full page in a new tab or window.
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;

    event.preventDefault();
    selected = userId;
    reviewDialog?.showModal();
  }

  function closeReview() {
    if (!deciding) reviewDialog?.close();
  }

  function reviewClosed() {
    // The close event arrives late, so the dialog may already show another applicant.
    if (reviewDialog?.open) return;

    // The browser returns focus to the applicant's link unless the filters now hide it.
    if (!visible.some((application) => application.user_id === selected)) {
      statusFilter?.focus({ preventScroll: true });
    }

    selected = null;
  }

  function sortBy(column: SortColumn) {
    view.sort = nextSort(view.sort, column);
  }

  function ariaSort(column: SortColumn) {
    if (view.sort?.column !== column) return undefined;
    return view.sort.direction === "asc" ? "ascending" : "descending";
  }

  function toggleColumn(question: Question) {
    view = setColumns(view, [question.id], !view.columns.includes(question.id));
  }

  let columnSearch = $state("");
  const columnMatches = $derived.by(() => {
    const query = columnSearch.trim().toLowerCase();
    return questions.filter((question) => plainPrompt(question.label).toLowerCase().includes(query));
  });
  const matchesShown = $derived(columnMatches.filter((question) => view.columns.includes(question.id)).length);

  function setFilter(id: string, filter: FieldFilter | null) {
    if (filter) view.filters[id] = filter;
    else delete view.filters[id];
  }

  function toggleChoice(question: Question, value: string) {
    const current = view.filters[question.id];
    const all = choiceValues(question, applications ?? []).map((choice) => choice.value);
    const values = toggleValue(current?.kind === "choices" ? current.values : null, value, all);
    setFilter(question.id, values && { kind: "choices", values });
  }

  function setBound(id: string, bound: "min" | "max", value: number) {
    const current = view.filters[id];
    const range = current?.kind === "range" ? current : { kind: "range" as const, min: null, max: null };
    setFilter(id, { ...range, [bound]: Number.isFinite(value) ? value : null });
  }

  function clearFilters() {
    search = "";
    view.statuses = null;
    view.decisions = null;
    view.attendance = null;
    view.filters = {};
  }

  // Popovers open in the top layer, so line each one up under the button that opened it.
  function place(event: ToggleEvent) {
    if (event.newState !== "open") return;

    const menu = event.currentTarget as HTMLElement;
    const button = document.querySelector(`[popovertarget="${menu.id}"]`);
    if (!button) return;

    const rect = button.getBoundingClientRect();
    menu.style.top = `${Math.max(8, Math.min(rect.bottom + 4, window.innerHeight - menu.offsetHeight - 8))}px`;
    menu.style.left = `${Math.max(8, Math.min(rect.left, window.innerWidth - menu.offsetWidth - 8))}px`;
  }

  let exporting = $state(false);
  let exportError = $state<string | null>(null);

  const fileColumns = $derived(columns.filter((question) => question.type === "file"));

  // Exports the rows the table shows, in its order, with its answer columns.
  async function exportTable() {
    exporting = true;
    exportError = null;
    const archive = fileColumns.length > 0;

    try {
      const { data, error, response } = await api.POST("/api/hackathons/{slug}/applications/export", {
        params: { path: { slug } },
        body: {
          fields: columns.map((question) => question.id),
          user_ids: visible.map((application) => application.user_id),
        },
        parseAs: "blob",
      });

      if (data) {
        const link = document.createElement("a");
        link.href = URL.createObjectURL(data);
        link.download = `${slug}-applications.${archive ? "zip" : "csv"}`;
        link.click();
        setTimeout(() => URL.revokeObjectURL(link.href));
      } else if (response.status === 422) {
        exportError = "The form or applications changed since this page loaded. Reload and try again.";
      } else {
        exportError =
          response.status === 403
            ? "Only application managers and admins can export applications."
            : (error?.message ?? "Couldn't export. Try again.");
      }
    } catch {
      exportError = archive
        ? "The download didn't finish. Check your connection and try again."
        : "Couldn't reach the server. Check your connection and try again.";
    } finally {
      exporting = false;
    }
  }

  const capitalize = (text: string) => text[0].toUpperCase() + text.slice(1);

  const formatTime = (iso: string) =>
    new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
  // User IDs of the rows checked for a bulk action.
  let checked = $state<string[]>([]);
  const checkedRows = $derived(new Set(checked));
  const selectedRows = $derived(applications?.filter((application) => checkedRows.has(application.user_id)) ?? []);
  const visibleChecked = $derived(visible.filter((application) => checkedRows.has(application.user_id)).length);
  const allChecked = $derived(visibleChecked > 0 && visibleChecked === visible.length);
  const hiddenChecked = $derived(selectedRows.length - visibleChecked);
  const unreleased = $derived(applications?.filter(isPreliminary) ?? []);
  const acceptClosed = $derived(
    confirmationDeadline != null && new Date(confirmationDeadline).getTime() <= Date.now(),
  );

  function checkAll(event: Event) {
    const on = (event.currentTarget as HTMLInputElement).checked;
    checked = setChecked(checked, visible.map((application) => application.user_id), on);
  }

  const decisions = [
    { status: "accepted", label: "Accept" },
    { status: "waitlisted", label: "Waitlist" },
    { status: "rejected", label: "Reject" },
  ];

  type BulkAction = { kind: "decide"; status: string } | { kind: "release" } | { kind: "release-all" };

  let bulkDialog: HTMLDialogElement | undefined = $state();
  let action = $state<BulkAction | null>(null);
  let bulkReason = $state("");
  let bulkError = $state<{ text: string; stale: boolean } | null>(null);
  let working = $state(false);
  let notice = $state<string | null>(null);

  const targets = $derived.by(() => {
    if (action?.kind === "decide") return decidable(selectedRows);
    if (action?.kind === "release") return selectedRows.filter(isPreliminary);
    return unreleased;
  });
  const skipped = $derived(action?.kind === "release-all" ? 0 : selectedRows.length - targets.length);
  const reasonNeeded = $derived(action?.kind === "decide" && needsReason(targets, action.status));
  const applicants = (count: number) => (count === 1 ? "1 applicant" : `${count} applicants`);

  function startBulk(next: BulkAction) {
    action = next;
    bulkReason = "";
    bulkError = null;
    notice = null;
    bulkDialog?.showModal();
  }

  function closeBulk() {
    if (!working) bulkDialog?.close();
  }

  async function confirmBulk() {
    if (!action || !applications) return;

    if (reasonNeeded && !bulkReason.trim()) {
      bulkError = { text: "Give a reason for changing released decisions.", stale: false };

      return;
    }

    const current = action;
    const count = targets.length;
    const path = { path: { slug } };
    working = true;
    bulkError = null;

    try {
      const { data, error, response } =
        current.kind === "decide"
          ? await api.POST("/api/hackathons/{slug}/applications/decisions", {
              params: path,
              body: {
                status: current.status,
                applications: targets.map(({ user_id, version }) => ({ user_id, version })),
                reason: bulkReason.trim() || null,
              },
            })
          : current.kind === "release"
            ? await api.POST("/api/hackathons/{slug}/applications/release", {
                params: path,
                body: { applications: targets.map(({ user_id, version }) => ({ user_id, version })) },
              })
            : await api.POST("/api/hackathons/{slug}/applications/release-all", {
                params: path,
                body: { applications: targets.map(({ user_id, version }) => ({ user_id, version })) },
              });

      if (data) {
        applications = updateApplications(applications ?? [], data.applications);
        notice =
          current.kind === "decide"
            ? `Marked ${applicants(count)} as ${current.status}.`
            : `Released decisions to ${applicants(data.applications.length)}.`;
        bulkDialog?.close();
      } else if (response.status === 403) {
        bulkError = { text: "Only application managers and admins can decide applications.", stale: false };
      } else {
        bulkError = {
          text: error?.fields?.reason ?? error?.message ?? "Couldn't save the change. Try again.",
          stale: response.status === 409,
        };
      }
    } catch {
      bulkError = { text: "Couldn't reach the server. Check your connection and try again.", stale: false };
    } finally {
      working = false;
    }
  }

  function reloadAfterConflict() {
    bulkDialog?.close();
    void load(slug);
  }
</script>

{#snippet sortButton(column: SortColumn, label: string)}
  <button type="button" class="sort" class:sorted={view.sort?.column === column} onclick={() => sortBy(column)}>
    <span>{label}</span>
    <svg class="arrow" class:desc={view.sort?.column === column && view.sort.direction === "desc"} viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
      <path d="M8 3l5 6H3z" fill="currentColor" />
    </svg>
  </button>
{/snippet}

{#snippet filterIcon()}
  <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
    <path d="M2 3h12l-4.5 5.5V13l-3-1.5v-3z" fill="currentColor" />
  </svg>
{/snippet}

{#snippet menuButton(menu: string, label: string, active: boolean)}
  <button type="button" class="icon" class:active popovertarget={menu} aria-label="Filter {label}" title="Filter {label}">
    {@render filterIcon()}
  </button>
{/snippet}

<div class="applications-heading">
  <h1>Applications</h1>
  {#if canManage && eventName}
    <button type="button" class="secondary" onclick={() => {
      emailOpen = true;
      emailDialog?.showModal();
    }}>Decision emails</button>
  {/if}
</div>

<dialog class="email-dialog" aria-label="Decision emails" bind:this={emailDialog} onclose={() => {
  if (!emailDialog?.open) emailOpen = false;
}}>
  <button type="button" class="secondary email-close" onclick={() => emailDialog?.close()}>Close</button>
  {#if emailOpen && eventName}
    <DecisionEmailSettings
      {slug}
      name={eventName}
      {confirmationDeadline}
      {confirmationWindowDays}
      {recordedTravelRequestsOnly}
      {timeZone}
      applications={applications ?? []}
    />
  {/if}
</dialog>

{#if questionsError}<p role="alert">{questionsError}</p>{/if}
{#if viewError}<p role="alert">{viewError}</p>{/if}

{#if notice}<p role="status" class="notice">{notice}</p>{/if}

{#if canManage && applications}
  <div class="bulk" role="group" aria-label="Bulk actions">
    <span>{selectedRows.length} selected{hiddenChecked > 0 ? ` (${hiddenChecked} hidden by filters)` : ""}</span>
    {#each decisions as decision (decision.status)}
      <button
        type="button"
        class="secondary"
        disabled={decidable(selectedRows).length === 0 || (decision.status === "accepted" && acceptClosed)}
        title={decision.status === "accepted" && acceptClosed
          ? "The confirmation deadline in Settings has passed."
          : undefined}
        onclick={() => startBulk({ kind: "decide", status: decision.status })}
      >
        {decision.label}
      </button>
    {/each}
    <button
      type="button"
      disabled={!selectedRows.some(isPreliminary)}
      onclick={() => startBulk({ kind: "release" })}
    >
      Release selected
    </button>
    <button type="button" disabled={unreleased.length === 0} onclick={() => startBulk({ kind: "release-all" })}>
      Release all ({unreleased.length})
    </button>
  </div>
{/if}

{#if failure}
  <p role="alert">{failure}</p>
{:else if applications === null}
  <p role="status">Loading applications...</p>
{:else if applications.length === 0}
  <p role="status">No submitted applications yet.</p>
{:else}
  <div class="summary">
    <input class="application-search" type="search" bind:value={search}
      aria-label="Search applicants by name or email" placeholder="Search name or email" />
    <span role="status">Showing {visible.length} of {applications.length} applications.</span>
    {#if view.statuses !== null || view.decisions !== null || view.attendance !== null || fieldFiltered || searchQuery !== ""}
      <button type="button" class="secondary" onclick={clearFilters}>Clear filters</button>
    {/if}
    <button type="button" class="secondary" popovertarget="add-column-menu">Answer columns</button>
    {#if canManage}
      <button type="button" class="secondary" popovertarget="export-menu">Export</button>
      <div id="export-menu" class="menu" popover="auto" ontoggle={place}>
        <p>
          Downloads the {applicants(visible.length)} shown, in table order, with name, email, status, decision,
          attendance, submission time{columns.length > 0 ? " and the answer columns" : ""}.
        </p>
        {#if fileColumns.length > 0}
          <p>
            Uploaded files for {fileColumns.map((question) => plainPrompt(question.label)).join(", ")} are included,
            so the download is a ZIP file with the spreadsheet and a folder of files for each question.
          </p>
        {:else}
          <p>Add a file question as a column to include uploaded files.</p>
        {/if}
        {#if exportError}<p role="alert">{exportError}</p>{/if}
        <button type="button" disabled={exporting || visible.length === 0} onclick={exportTable}>
          {exporting ? "Exporting..." : fileColumns.length > 0 ? "Download ZIP" : "Download CSV"}
        </button>
      </div>
    {/if}
    <div id="add-column-menu" class="menu" popover="auto" ontoggle={place}>
      {#if questions.length === 0}
        <p>No form questions to add.</p>
      {:else}
        <fieldset>
          <legend>Answer columns</legend>
          <input type="search" bind:value={columnSearch} aria-label="Search questions" placeholder="Search questions" />
          {#if columnMatches.length === 0}
            <p>No questions match.</p>
          {:else}
            <label class="check select-all">
              <input
                type="checkbox"
                checked={matchesShown === columnMatches.length}
                indeterminate={matchesShown > 0 && matchesShown < columnMatches.length}
                onchange={(event) => {
                  view = setColumns(view, columnMatches.map(({ id }) => id), event.currentTarget.checked);
                }}
              />
              Select all{columnSearch.trim() ? " shown" : ""}
              <span>({matchesShown} of {columnMatches.length})</span>
            </label>
            {#each columnMatches as question (question.id)}
              <label class="check">
                <input
                  type="checkbox"
                  checked={view.columns.includes(question.id)}
                  onchange={() => toggleColumn(question)}
                />
                {plainPrompt(question.label)}
              </label>
            {/each}
          {/if}
        </fieldset>
      {/if}
    </div>
  </div>

  <!-- svelte-ignore a11y_no_noninteractive_tabindex (Allow keyboard scrolling of the table.) -->
  <div class="table" class:selectable={canManage} tabindex="0" role="region" aria-label="Applicants table">
    <table>
      <thead>
        <tr>
          {#if canManage}
            <th scope="col" class="select">
              <input
                type="checkbox"
                aria-label="Select all shown applicants"
                disabled={visible.length === 0}
                checked={allChecked}
                indeterminate={visibleChecked > 0 && !allChecked}
                onchange={checkAll}
              />
            </th>
          {/if}
          <th scope="col" class="name" aria-sort={ariaSort("name")}>{@render sortButton("name", "Name")}</th>
          <th scope="col" aria-sort={ariaSort("email")}>{@render sortButton("email", "Email")}</th>
          <th scope="col" aria-sort={ariaSort("status")}>
            <div class="heading">
              {@render sortButton("status", "Status")}
              <button
                bind:this={statusFilter}
                type="button"
                class="icon"
                class:active={view.statuses !== null}
                popovertarget="status-menu"
                aria-label="Filter Status"
                title="Filter Status"
              >
                {@render filterIcon()}
              </button>
            </div>
            <div id="status-menu" class="menu" popover="auto" ontoggle={place}>
              <fieldset>
                <legend>Show statuses</legend>
                {#each statuses as option (option)}
                  <label class="check">
                    <input
                      type="checkbox"
                      checked={view.statuses?.includes(option) ?? true}
                      onchange={() => (view.statuses = toggleValue(view.statuses, option, statuses))}
                    />
                    {capitalize(option)}
                  </label>
                {/each}
              </fieldset>
              <button type="button" class="secondary" disabled={view.statuses === null} onclick={() => (view.statuses = null)}>
                Show all
              </button>
            </div>
          </th>
          <th scope="col">
            <div class="heading">
              Decision
              {@render menuButton("decision-menu", "Decision", view.decisions !== null)}
            </div>
            <div id="decision-menu" class="menu" popover="auto" ontoggle={place}>
              <fieldset>
                <legend>Filter by decision</legend>
                {#each decisionStates as option (option)}
                  <label class="check">
                    <input type="checkbox"
                      checked={view.decisions?.includes(option) ?? true}
                      onchange={() => (view.decisions = toggleValue(view.decisions, option, decisionStates))}
                    />
                    {option}
                  </label>
                {/each}
              </fieldset>
              <button type="button" class="secondary" disabled={view.decisions === null}
                onclick={() => (view.decisions = null)}>Show all</button>
            </div>
          </th>
          <th scope="col" aria-sort={ariaSort("attendance")}>
            <div class="heading">
              {@render sortButton("attendance", "Attendance")}
              {@render menuButton("attendance-menu", "Attendance", view.attendance !== null)}
            </div>
            <div id="attendance-menu" class="menu" popover="auto" ontoggle={place}>
              <fieldset>
                <legend>Show attendance</legend>
                {#each attendanceStatuses as option (option)}
                  <label class="check">
                    <input type="checkbox"
                      checked={view.attendance?.includes(option) ?? true}
                      onchange={() => (view.attendance = toggleValue(view.attendance, option, attendanceStatuses))}
                    />
                    {option === "" ? "No offer" : capitalize(option)}
                  </label>
                {/each}
              </fieldset>
              <button type="button" class="secondary" disabled={view.attendance === null}
                onclick={() => (view.attendance = null)}>Show all</button>
            </div>
          </th>
          <th scope="col" aria-sort={ariaSort("submitted")}>{@render sortButton("submitted", "Submitted")}</th>
          {#each columns as question, index (question.id)}
            {@const filter = view.filters[question.id]}
            {@const kind = filterKind(question.type)}
            {@const menu = `column-menu-${index}`}
            {@const label = plainPrompt(question.label)}
            <th scope="col" class="answer" aria-sort={ariaSort(`field:${question.id}`)}>
              <div class="heading">
                {@render sortButton(`field:${question.id}`, label)}
                {@render menuButton(menu, label, filter !== undefined && isFilterActive(filter))}
              </div>
              <div id={menu} class="menu" popover="auto" ontoggle={place}>
                {#if kind === "choices"}
                  <fieldset>
                    <legend>Show answers</legend>
                    {#each choiceValues(question, applications ?? []) as choice (choice.value)}
                      <label class="check">
                        <input
                          type="checkbox"
                          checked={filter?.kind !== "choices" || filter.values.includes(choice.value)}
                          onchange={() => toggleChoice(question, choice.value)}
                        />
                        {choice.label}
                      </label>
                    {/each}
                  </fieldset>
                {:else if kind === "range"}
                  <fieldset>
                    <legend>Show answers from</legend>
                    <label>
                      Minimum
                      <input
                        type="number"
                        value={filter?.kind === "range" ? (filter.min ?? "") : ""}
                        onchange={(event) => setBound(question.id, "min", event.currentTarget.valueAsNumber)}
                      />
                    </label>
                    <label>
                      Maximum
                      <input
                        type="number"
                        value={filter?.kind === "range" ? (filter.max ?? "") : ""}
                        onchange={(event) => setBound(question.id, "max", event.currentTarget.valueAsNumber)}
                      />
                    </label>
                  </fieldset>
                {:else}
                  <label>
                    Answer contains
                    <input
                      type="search"
                      value={filter?.kind === "text" ? filter.query : ""}
                      oninput={(event) => setFilter(question.id, { kind: "text", query: event.currentTarget.value })}
                    />
                  </label>
                {/if}
                <div class="actions">
                  <button type="button" class="secondary" disabled={!filter} onclick={() => setFilter(question.id, null)}>
                    Clear filter
                  </button>
                  <button type="button" class="secondary" onclick={() => toggleColumn(question)}>Remove column</button>
                </div>
              </div>
            </th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#each visible as application (application.id)}
          <tr class:checked={checkedRows.has(application.user_id)}>
            {#if canManage}
              <td class="select">
                <input
                  type="checkbox"
                  aria-label="Select {application.applicant.display_name}"
                  checked={checkedRows.has(application.user_id)}
                  onchange={(event) => (checked = setChecked(checked, [application.user_id], event.currentTarget.checked))}
                />
              </td>
            {/if}
            <td class="name">
              <a href="{application.user_id}/" onclick={(event) => openReview(event, application.user_id)}>
                {application.applicant.display_name}
              </a>
            </td>
            <td><span class="email">{application.applicant.email}</span></td>
            <td class="status">{application.status}</td>
            <td>
              {#if isPreliminary(application)}
                <span class="preliminary">Not released{application.decision_released_at ? ` (${application.published_status})` : ""}</span>
              {:else}
                {decisionState(application)}
              {/if}
            </td>
            <td class="status">{attendanceStatus(application)}</td>
            <td>{application.submitted_at ? formatTime(application.submitted_at) : ""}</td>
            {#each columns as question (question.id)}
              <td class="answer">{displayApplicationAnswer(question, application)}</td>
            {/each}
          </tr>
        {:else}
          <tr>
            <td colspan={(canManage ? 7 : 6) + columns.length}>No applications match these filters.</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

<dialog
  bind:this={bulkDialog}
  class="confirm"
  aria-labelledby="bulk-title"
  oncancel={(event) => {
    if (working) event.preventDefault();
  }}
>
  {#if action?.kind === "decide"}
    <h2 id="bulk-title">Mark {applicants(targets.length)} as {action.status}?</h2>
    <p>
      Applicants keep seeing their current status until you release the new decision.
    </p>
    {#if skipped > 0}
      <p>{applicants(skipped)} withdrew or confirmed attendance and will be skipped.</p>
    {/if}
    {#if reasonNeeded}
      <label for="bulk-reason">Reason for changing released decisions</label>
      <textarea id="bulk-reason" bind:value={bulkReason} maxlength="1000"></textarea>
    {/if}
  {:else if action}
    <h2 id="bulk-title">Release decisions to {applicants(targets.length)}?</h2>
    <p>
      {targets.length === 1 ? "This applicant" : "These applicants"} will see their decisions now: {describeStatuses(
        targets,
      )}.
      {#if targets.some((application) => application.status === "accepted")}
        Accepted applicants' confirmation deadlines start now.
      {/if}
    </p>
    {#if action.kind === "release-all" && targets.length > visible.filter(isPreliminary).length}
      <p>This includes applicants hidden by the current filters.</p>
    {/if}
    {#if skipped > 0}
      <p>{applicants(skipped)} selected {skipped === 1 ? "has" : "have"} no unreleased decision and won't change.</p>
    {/if}
  {/if}
  {#if action && action.kind !== "release-all" && hiddenChecked > 0}
    <p>{applicants(hiddenChecked)} selected {hiddenChecked === 1 ? "is" : "are"} hidden by the current filters.</p>
  {/if}
  {#if bulkError}<p role="alert">{bulkError.text}</p>{/if}
  <div class="buttons">
    {#if bulkError?.stale}
      <button type="button" class="secondary" onclick={reloadAfterConflict}>Reload applications</button>
    {/if}
    <button type="button" class="secondary" disabled={working} onclick={closeBulk}>Cancel</button>
    <button type="button" disabled={working || targets.length === 0} onclick={confirmBulk}>
      {#if working}
        Saving...
      {:else if action?.kind === "decide"}
        Mark as {action.status}
      {:else}
        Release {targets.length === 1 ? "decision" : "decisions"}
      {/if}
    </button>
  </div>
</dialog>

<!-- Only a click that starts on the backdrop closes the dialog, so selecting text past its edge doesn't. -->
<dialog
  bind:this={reviewDialog}
  class="review"
  aria-label="Application review"
  oncancel={(event) => {
    if (deciding) event.preventDefault();
  }}
  onclose={reviewClosed}
  onpointerdown={(event) => {
    pressedBackdrop = event.target === reviewDialog;
  }}
  onclick={(event) => {
    if (pressedBackdrop && event.target === reviewDialog) closeReview();
  }}
>
  <div class="panel">
    {#if selected}
      <div class="review-bar">
        <a href="{selected}/">Open full page</a>
        <button type="button" class="secondary" disabled={deciding} onclick={closeReview}>Close</button>
      </div>
      {#key selected}
        <ApplicationReview
          {slug}
          userId={selected}
          heading="h2"
          {confirmationDeadline}
          {allowTravelRequests}
          bind:deciding
          onchange={(changed) => {
            if (applications) applications = updateApplications(applications, [changed]);
          }}
        />
      {/key}
    {/if}
  </div>
</dialog>

<style>
  .applications-heading {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
  }

  .email-dialog {
    box-sizing: border-box;
    width: min(58rem, calc(100% - 2rem));
    max-height: calc(100% - 2rem);
    border: 1px solid var(--line);
    border-radius: 1rem;
    padding: clamp(1rem, 3vw, 1.5rem);
    background: var(--surface, white);
  }

  .email-dialog::backdrop {
    background: rgb(0 0 0 / 35%);
  }

  .email-close {
    float: right;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    font-weight: 400;
  }

  .check input {
    width: auto;
    min-height: 0;
    margin: 0;
  }

  .application-search {
    width: min(100%, 18rem);
  }

  .summary {
    margin-block: 1rem;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 1rem;
  }

  .bulk {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    margin: 0 0 1rem;
  }

  .bulk span {
    margin-right: 0.5rem;
    color: var(--text-muted);
  }

  .notice {
    margin: 0 0 1rem;
  }

  .table {
    --select-width: 2.75rem;
    --name-offset: 0rem;
    max-height: clamp(16rem, 54dvh, 42rem);
    overflow: auto;
    scroll-padding-top: 7rem;
    scroll-padding-left: calc(var(--name-offset) + 10rem);
    border-radius: var(--radius-lg);
    background: var(--card);
  }

  .table.selectable {
    --name-offset: var(--select-width);
  }

  table {
    width: 100%;
    border-collapse: separate;
    border-spacing: 0;
  }

  th,
  td {
    padding: 0.5rem 0.75rem;
    border-bottom: 1px solid var(--border);
    text-align: left;
  }

  tbody tr:last-child td {
    border-bottom: none;
  }

  th {
    position: sticky;
    top: 0;
    z-index: 3;
    background: var(--card);
    color: var(--text-muted);
    font-weight: 600;
    white-space: nowrap;
  }

  td {
    font-variant-numeric: tabular-nums;
  }

  tbody tr {
    --row-background: var(--card);
  }

  tbody tr:hover,
  tbody tr.checked {
    --row-background: var(--border);
  }

  td {
    background: var(--row-background);
  }

  td a {
    color: var(--text);
    font-weight: 600;
  }

  .select,
  .name {
    position: sticky;
    z-index: 1;
  }

  th.select,
  th.name {
    z-index: 4;
  }

  .name {
    left: var(--name-offset);
    min-width: 8rem;
    max-width: 12rem;
    overflow-wrap: anywhere;
    border-right: 1px solid var(--border);
  }

  .answer {
    min-width: 8rem;
    max-width: 20rem;
    overflow-wrap: anywhere;
  }

  th.answer {
    min-width: 15rem;
    white-space: normal;
  }

  .answer .sort {
    min-width: 0;
    text-align: left;
  }

  .answer .sort span {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .heading .icon,
  .sort .arrow {
    flex-shrink: 0;
  }

  .select {
    left: 0;
    width: var(--select-width);
    min-width: var(--select-width);
    padding-inline: 0;
    text-align: center;
  }

  .select input {
    width: auto;
    min-height: 0;
    margin: 0;
  }

  .preliminary {
    color: var(--text-muted);
    font-style: italic;
  }

  .status {
    text-transform: capitalize;
  }

  .heading {
    display: flex;
    align-items: center;
    gap: 0.25rem;
  }

  .sort {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    padding: 0;
    border-radius: var(--radius);
    background: none;
    color: inherit;
  }

  .sort.sorted {
    color: var(--accent);
  }

  .arrow {
    visibility: hidden;
  }

  .sort:hover .arrow {
    visibility: visible;
    opacity: 0.4;
  }

  .sorted .arrow,
  .sorted:hover .arrow {
    visibility: visible;
    opacity: 1;
  }

  .arrow.desc {
    transform: rotate(180deg);
  }

  .icon {
    display: inline-grid;
    place-items: center;
    width: 1.75rem;
    height: 1.75rem;
    padding: 0;
    border-radius: var(--radius);
    background: none;
    color: inherit;
  }

  .icon:hover,
  .icon.active {
    background: var(--accent-soft);
    color: var(--accent);
  }

  .menu {
    position: fixed;
    inset: auto;
    width: max-content;
    min-width: 12rem;
    max-width: min(20rem, calc(100vw - 3rem));
    max-height: 60dvh;
    margin: 0;
    padding: 1rem;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    color: var(--text);
    box-shadow: 0 0.5rem 1.5rem rgb(0 0 0 / 0.15);
    font-weight: 400;
    white-space: normal;
  }

  /* The organizer layout styles fieldsets as two-column cards, which menus don't use. */
  .menu fieldset {
    display: grid;
    grid-template-columns: 1fr;
    gap: 0.5rem;
    margin: 0;
    padding: 0;
    border-radius: 0;
    background: none;
  }

  .menu legend {
    margin-bottom: 0.25rem;
    font-family: inherit;
    font-size: 1rem;
    font-weight: 600;
  }

  .menu label {
    overflow-wrap: anywhere;
    margin-top: 0;
  }

  .menu p {
    margin-top: 0;
  }

  .select-all {
    font-weight: 600;
  }

  .select-all span {
    font-weight: 400;
    color: var(--text-muted);
  }

  .menu > button,
  .actions {
    margin-top: 1rem;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  .confirm {
    box-sizing: border-box;
    width: min(32rem, calc(100vw - 2rem));
    padding: 1.5rem;
    border: none;
    border-radius: var(--radius-lg);
    background: var(--bg);
    color: var(--text);
  }

  .confirm::backdrop {
    background: var(--backdrop);
  }

  .confirm h2 {
    margin-top: 0;
  }

  .confirm textarea {
    width: 100%;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0.5rem;
    margin-top: 1rem;
  }

  /* The panel scrolls and fills the dialog, so clicks on the dialog itself are on the backdrop. */
  .review {
    box-sizing: border-box;
    width: min(56rem, calc(100vw - 2rem));
    max-width: none;
    max-height: none;
    padding: 0;
    overflow: hidden;
    border: none;
    border-radius: var(--radius-lg);
    background: var(--bg);
    color: var(--text);
  }

  .review::backdrop {
    background: var(--backdrop);
  }

  .panel {
    box-sizing: border-box;
    max-height: calc(100dvh - 2rem);
    padding: 2rem;
    overflow-y: auto;
  }

  .review-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
  }

  .review-bar a {
    color: var(--text);
  }

  /* Keep the table's scroll position while the pop-up is open. */
  :global(html:has(dialog.review[open])) {
    overflow: hidden;
  }

  @media (max-width: 40rem) {
    .panel {
      padding: 1rem;
    }
  }
</style>

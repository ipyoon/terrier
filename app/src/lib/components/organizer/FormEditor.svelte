<!-- should use same imported types later -->
<script lang="ts">
    import { onDestroy, tick } from "svelte";
    import { allowedLinkHosts } from "$lib/forms/validation";
    import RichTextEditor from "./RichTextEditor.svelte";
    import { plainPrompt } from "$lib/forms/formatted-text";
    import { identityChoices, identityLabels, isDisplayContent } from "$lib/forms/form";
    import type { Form, Field, FieldType, FileField, FileFields, Section } from "./form-editor";
    import { FILE_TYPES, BYTES_PER_MIB, DEFAULT_FILE_SIZE, MAX_FILE_SIZE,
            isChoiceType, validateForm, visibilityChoices } from "./form-editor";
    import { canMoveQuestion, moveQuestion, type QuestionDrop } from "./question-reorder";
    import { edgeScrollDelta } from "./drag-scroll";

    let {
        schema = $bindable(),
        fileFields = $bindable(),
    }: {
        schema: Form;
        fileFields: FileFields;
    } = $props();

    let sections = $derived(schema.sections ?? []);
    const fieldTypes: Record<FieldType, string> = {
        text: "Short text",
        long_text: "Long text",
        email: "Email",
        phone: "Phone number",
        date: "Date",
        location: "Location",
        url: "URL",
        integer: "Whole number",
        number: "Decimal number",
        single_choice: "Single choice",
        dropdown: "Dropdown",
        multi_choice: "Checkboxes",
        checkbox: "Checkbox",
        file: "File upload",
        display_text: "Text block",
    };

    let editingQuestionId = $state<string | null>(null);
    let movingQuestionId = $state<string | null>(null);
    let draggedQuestionId = $state<string | null>(null);
    type DragPlacement = {
        target: QuestionDrop;
        x: number;
        y: number;
        width: number;
        height: number;
    };
    let dragPlacement = $state<DragPlacement | null>(null);
    let activeQuestionId = $derived(draggedQuestionId ?? movingQuestionId);
    let movingDragItem = $derived(
        sections.flatMap((section) => section.rows.flat()).find((field) => field.id === draggedQuestionId),
    );
    let movingQuestion = $derived(
        sections.flatMap((section) => section.rows.flat()).find((field) => field.id === movingQuestionId),
    );
    let moveSectionIndex = $state<number | undefined>();
    let movePosition = $state<number | undefined>();
    let positionSelect = $state<HTMLSelectElement>();
    let destinations = $derived(getDestinations(moveSectionIndex, movingQuestionId));
    let sectionsElement: HTMLDivElement | undefined;
    let scrollFrame: number | undefined;
    let dragPointer: { x: number; y: number; at: number } | undefined;

    function stopAutoScroll() {
        if (scrollFrame !== undefined) cancelAnimationFrame(scrollFrame);
        scrollFrame = undefined;
        dragPointer = undefined;
    }

    function scrollDrag() {
        scrollFrame = undefined;
        if (draggedQuestionId === null || dragPointer === undefined ||
            performance.now() - dragPointer.at > 500) return;

        const { y } = dragPointer;
        const vertical = edgeScrollDelta(y, 0, window.innerHeight);
        if (vertical !== 0) window.scrollBy(0, vertical);

        if (vertical !== 0) {
            dragPlacement = validDragPlacement(dragPointer.x, y);
            scrollFrame = requestAnimationFrame(scrollDrag);
        }
    }

    function findDragPlacement(x: number, y: number): DragPlacement | null {
        const section = document.elementFromPoint(x, y)?.closest<HTMLElement>(".section");
        if (!section || !sectionsElement?.contains(section)) return null;

        const sectionIndex = Number(section.dataset.sectionIndex);
        const rows = [...section.querySelectorAll<HTMLElement>(".row")];
        for (const [rowIndex, row] of rows.entries()) {
            const bounds = row.getBoundingClientRect();
            const edge = Math.min(12, bounds.height / 4);
            if (y < bounds.top + edge) {
                return {
                    target: { kind: "row", sectionIndex, rowIndex },
                    x: bounds.left,
                    y: bounds.top - 5,
                    width: bounds.width,
                    height: 3,
                };
            }
            const textRow = schema.sections?.[sectionIndex].rows[rowIndex]
                .some((field) => isDisplayContent(field.type));
            if (textRow || (movingDragItem && isDisplayContent(movingDragItem.type))) {
                if (y >= bounds.bottom) continue;
                const after = y >= bounds.top + bounds.height / 2;
                return {
                    target: { kind: "row", sectionIndex, rowIndex: rowIndex + Number(after) },
                    x: bounds.left,
                    y: after ? bounds.bottom + 3 : bounds.top - 5,
                    width: bounds.width,
                    height: 3,
                };
            }
            if (y >= bounds.bottom - edge) continue;

            const questions = [...row.querySelectorAll<HTMLElement>(".question")];
            for (const [fieldIndex, card] of questions.entries()) {
                const box = card.getBoundingClientRect();
                if (y < box.top || y > box.bottom) continue;
                const lastInLine = !questions[fieldIndex + 1] ||
                    questions[fieldIndex + 1].getBoundingClientRect().top > box.top + 1;
                if (!lastInLine && x > box.right) continue;
                const after = x >= box.left + box.width / 2;
                return {
                    target: { kind: "column", sectionIndex, rowIndex, fieldIndex: fieldIndex + Number(after) },
                    x: after ? box.right + 3 : box.left - 5,
                    y: box.top,
                    width: 3,
                    height: box.height,
                };
            }
        }

        const bounds = rows.at(-1)?.getBoundingClientRect() ??
            section.querySelector<HTMLElement>(".section-header")?.getBoundingClientRect();
        if (!bounds) return null;
        return {
            target: { kind: "row", sectionIndex, rowIndex: rows.length },
            x: bounds.left,
            y: bounds.bottom + 3,
            width: bounds.width,
            height: 3,
        };
    }

    function validDragPlacement(x: number, y: number): DragPlacement | null {
        if (draggedQuestionId === null) return null;
        const placement = findDragPlacement(x, y);
        return placement && canMoveQuestion(schema, draggedQuestionId, placement.target)
            ? placement
            : null;
    }

    function trackDrag(event: DragEvent) {
        if (draggedQuestionId === null || !event.dataTransfer) return;
        const { clientX: x, clientY: y } = event;
        dragPlacement = validDragPlacement(x, y);
        if (dragPlacement) {
            event.preventDefault();
        }
        event.dataTransfer.dropEffect = dragPlacement ? "move" : "none";
        dragPointer = { x, y, at: performance.now() };
        if (scrollFrame === undefined) scrollFrame = requestAnimationFrame(scrollDrag);
    }

    function endDrag() {
        draggedQuestionId = null;
        dragPlacement = null;
        stopAutoScroll();
    }

    function dropDraggedQuestion(event: DragEvent) {
        if (draggedQuestionId === null) return;
        event.preventDefault();
        const placement = validDragPlacement(event.clientX, event.clientY);
        if (placement) moveQuestion(schema, draggedQuestionId, placement.target);
        endDrag();
    }

    onDestroy(stopAutoScroll);

    function startDrag(event: DragEvent, fieldId: string) {
        if (!event.dataTransfer) return;
        movingQuestionId = null;
        draggedQuestionId = fieldId;
        event.dataTransfer.effectAllowed = "move";
        event.dataTransfer.setData("text/plain", fieldId);
    }

    function itemName(field: Field | undefined) {
        const label = field ? plainPrompt(field.label).trim() : "";
        if (!label) return field && isDisplayContent(field.type) ? fieldTypes[field.type] : "Untitled question";
        return label.slice(0, 70);
    }

    function getDestinations(sectionIndex: number | undefined, fieldId: string | null) {
        if (sectionIndex === undefined || fieldId === null) return [];
        const section = sections[sectionIndex];
        if (!section) return [];

        const options: { target: QuestionDrop; label: string }[] = [];
        for (const [rowIndex, row] of section.rows.entries()) {
            const first = itemName(row[0]);
            options.push({
                target: { kind: "row", sectionIndex, rowIndex },
                label: `New row above "${first}"`,
            });
            for (const [fieldIndex, field] of row.entries()) {
                options.push({
                    target: { kind: "column", sectionIndex, rowIndex, fieldIndex },
                    label: `Beside "${itemName(field)}" (before)`,
                });
            }
            options.push({
                target: { kind: "column", sectionIndex, rowIndex, fieldIndex: row.length },
                label: `Beside "${itemName(row.at(-1))}" (after)`,
            });
        }
        options.push({
            target: { kind: "row", sectionIndex, rowIndex: section.rows.length },
            label: section.rows.length ? "New row at end of section" : "First row",
        });
        return options.filter(({ target }) => canMoveQuestion(schema, fieldId, target));
    }

    async function toggleMoving(fieldId: string, sectionIndex: number) {
        if (movingQuestionId === fieldId) {
            await finishMoving();
            return;
        }
        moveSectionIndex = sectionIndex;
        movePosition = undefined;
        movingQuestionId = fieldId;
        await tick();
        positionSelect?.focus({ preventScroll: true });
    }

    function selectHandle(event: KeyboardEvent, fieldId: string, sectionIndex: number) {
        if (event.key !== "Enter" && event.key !== " ") return;
        event.preventDefault();
        void toggleMoving(fieldId, sectionIndex);
    }

    function jumpToSection(index: string) {
        const section = document.getElementById(`form-section-${index}`);
        section?.scrollIntoView({ block: "start" });
        section?.focus({ preventScroll: true });
    }

    function cancelMove(event: KeyboardEvent) {
        if (event.key !== "Escape" || movingQuestionId === null || event.defaultPrevented) return;
        event.preventDefault();
        void finishMoving();
    }

    async function finishMoving() {
        const fieldId = movingQuestionId;
        movingQuestionId = null;
        if (fieldId === null) return;

        await tick();
        sectionsElement?.querySelector<HTMLElement>(
            `[data-question-grip="${CSS.escape(fieldId)}"]`,
        )?.focus();
    }

    function placeQuestion(target: QuestionDrop) {
        if (activeQuestionId) moveQuestion(schema, activeQuestionId, target);
        void finishMoving();
        draggedQuestionId = null;
        dragPlacement = null;
        stopAutoScroll();
    }

    function generateId(prefix: string = "q") {
        return prefix + "_" + crypto.randomUUID().replaceAll("-", "");
    }

    async function addSection() {
        schema.sections ??= [];
        const index = schema.sections.length;
        schema.sections.push({ title: "", rows: [] });
        await tick();
        const settings = sectionsElement?.querySelector<HTMLDetailsElement>(
            `#form-section-${index} .section-settings`,
        );
        if (!settings) return;
        settings.open = true;
        settings.querySelector("input")?.focus();
    }

    function removeSection(index: number) {
        const count = sections[index].rows.flat().length;

        if (
            count > 0 &&
            !window.confirm(`Remove this section and its ${count === 1 ? "question" : `${count} questions`}?`)
        ) {
            return;
        }

        sections.splice(index, 1);
        movingQuestionId = null;
    }

    function moveSection(index: number, direction: -1 | 1) {
        const [section] = sections.splice(index, 1);
        sections.splice(index + direction, 0, section);
    }

    function setDescription(section: Section, description: string) {
        if (description.trim() === "") {
            delete section.description;
        } else {
            section.description = description;
        }
    }

    function newField(type: FieldType = "text"): Field {
        return {
            id: generateId(),
            label: "",
            type,
            required: false,
        };
    }

    async function addField(section: Section, type: FieldType = "text") {
        const field = newField(type);
        section.rows.push([field]);
        editingQuestionId = field.id;
        await tick();
        sectionsElement?.querySelector<HTMLElement>(".question-settings [data-rich-editor]")?.focus();
    }

    async function addFieldToRow(row: Field[]) {
        const field = newField();
        row.push(field);
        editingQuestionId = field.id;
        await tick();
        sectionsElement?.querySelector<HTMLElement>(".question-settings [data-rich-editor]")?.focus();
    }

    /** Removes the question at `index` in the row, and the row if it is left empty. */
    function takeField(section: Section, rowIndex: number, index: number) {
        const row = section.rows[rowIndex];
        const [field] = row.splice(index, 1);

        if (movingQuestionId === field.id) movingQuestionId = null;

        if (row.length === 0) {
            section.rows.splice(rowIndex, 1);
        }

        return field;
    }

    /** Moves a row up or down, into the neighboring section at the edges. */
    function moveRow(sectionIndex: number, rowIndex: number, direction: -1 | 1) {
        const rows = sections[sectionIndex].rows;
        const target = rowIndex + direction;

        if (target >= 0 && target < rows.length) {
            [rows[rowIndex], rows[target]] = [rows[target], rows[rowIndex]];
            return;
        }

        const [row] = rows.splice(rowIndex, 1);
        const neighbor = sections[sectionIndex + direction].rows;

        if (direction === -1) {
            neighbor.push(row);
        } else {
            neighbor.unshift(row);
        }
    }

    function changeFieldType(field: Field, type: FieldType) {
        const previousType = field.type;

        field.type = type;
        if (type !== "text" && field.show_when) delete field.show_when.inline;

        if (type !== "location") delete field.location;
        if (type !== "url") delete field.link_rules;
        if (type !== "long_text") {
            delete field.max_words;
            delete field.max_characters;
        }

        // Rules on this question's options keep working after it becomes short text, matching the option's text
        if (type === "text") {
            for (const dependent of questionOrder) {
                const rule = dependent.show_when;
                if (rule?.field_id !== field.id || typeof rule.value !== "string") continue;
                rule.value = field.options?.find((option) => option.id === rule.value)?.label ?? rule.value;
                delete rule.inline;
            }
        }

        if (isChoiceType(type)) {
            if (field.options === undefined) {
                field.options = [];
            }
        } else {
            delete field.options;
        }

        if (field.identity && !identityChoices(type).includes(field.identity)) {
            delete field.identity;
        }

        if (type === "file" && fileFields[field.id] === undefined) {
            fileFields[field.id] = {
                types: ["application/pdf"],
                max_bytes: DEFAULT_FILE_SIZE,
            };
        } else if (previousType === "file" && type !== "file") {
            delete fileFields[field.id];
        }
    }

    function addOption(field: Field) {
        if (!isChoiceType(field.type)) {
            return;
        }

        if (field.options === undefined) {
            field.options = [];
        }

        field.options.push({
            id: generateId("opt"),
            label: "",
        });
    }

    function addOther(section: Section, rowIndex: number, field: Field) {
        const option = { id: generateId("opt"), label: "Other" };
        (field.options ??= []).push(option);
        section.rows.splice(rowIndex + 1, 0, [{
            ...newField(),
            label: "Please specify",
            required: true,
            show_when: { field_id: field.id, value: option.id, inline: true },
        }]);
    }

    function setLinkRules(field: Field, httpsRequired: boolean, domains: string) {
        const hostnames = [...new Set(domains.split(",").map((domain) => domain.trim().toLowerCase()).filter(Boolean))];
        if (httpsRequired || hostnames.length) {
            field.link_rules = { https_required: httpsRequired, hostnames };
        } else {
            delete field.link_rules;
        }
    }

    function removeOption(field: Field, optionId: string) {
        if (field.options === undefined) {
            return;
        }

        field.options = field.options.filter(
            (option) => option.id !== optionId
        );
    }

    function toggleFileType(config: FileField, type: string) {
        if (config.types.includes(type)) {
            config.types = config.types.filter(
                (value) => value !== type
            );
        } else if (type === "*/*") {
            config.types = ["*/*"];
        } else {
            config.types = [
                ...config.types.filter((value) => value !== "*/*"),
                type,
            ];
        }
    }

    function changeFileSize(config: FileField, size: number) {
        config.max_bytes = Number.isFinite(size)
            ? Math.round(size * BYTES_PER_MIB)
            : 0;
    }

    const questionOrder = $derived(sections.flatMap((section) => section.rows.flat()));

    function visibilitySources(field: Field) {
        const index = questionOrder.findIndex((candidate) => candidate.id === field.id);
        return questionOrder.slice(0, index).filter((source) =>
            source.type === "text" || visibilityChoices(source).length > 0);
    }

    function setVisibilitySource(field: Field, sourceId: string) {
        const source = visibilitySources(field).find((candidate) => candidate.id === sourceId);
        if (source) {
            field.show_when = { field_id: source.id, value: "" };
        } else {
            delete field.show_when;
        }
    }

    let errors = $derived(validateForm(schema, fileFields));
</script>

<svelte:window ondragover={trackDrag} ondrop={dropDraggedQuestion} onkeydown={cancelMove} />

{#if dragPlacement}
    <div
        class="insertion-line"
        aria-hidden="true"
        style:left="{dragPlacement.x}px"
        style:top="{dragPlacement.y}px"
        style:width="{dragPlacement.width}px"
        style:height="{dragPlacement.height}px"
    ></div>
{/if}

{#if movingQuestionId}
    <div class="move-controls">
        <p role="status">Moving <strong>{itemName(movingQuestion)}</strong></p>
        <div class="move-fields">
            <label>
                Section
                <select bind:value={moveSectionIndex} onchange={() => movePosition = undefined}>
                    {#each sections as section, index (index)}
                        <option value={index}>{section.title.trim() || `Untitled section ${index + 1}`}</option>
                    {/each}
                </select>
            </label>
            <label>
                Position
                <select bind:this={positionSelect} bind:value={movePosition}>
                    <option value={undefined}>{destinations.length ? "Choose a position" : "No other positions here"}</option>
                    {#each destinations as destination, index (index)}
                        <option value={index}>{destination.label}</option>
                    {/each}
                </select>
            </label>
            <button
                type="button"
                disabled={movePosition === undefined}
                onclick={() => {
                    if (movePosition !== undefined && destinations[movePosition]) {
                        placeQuestion(destinations[movePosition].target);
                    }
                }}
            >{movingQuestion && isDisplayContent(movingQuestion.type) ? "Move content" : "Move question"}</button>
        </div>
        <p class="move-hint">Select the same grip again or press Escape to exit.</p>
    </div>
{/if}

<div class="editor-layout">
<nav class="section-nav" aria-label="Form sections">
    <div class="section-links">
        {#each sections as section, index (index)}
            <a href="#form-section-{index}">{section.title.trim() || `Untitled section ${index + 1}`}</a>
        {/each}
    </div>
    {#if sections.length > 0}
        <select class="section-jump" aria-label="Jump to section" onchange={(event) => {
            jumpToSection(event.currentTarget.value);
            event.currentTarget.selectedIndex = 0;
        }}>
            <option value="" disabled selected>Jump to section</option>
            {#each sections as section, index (index)}
                <option value={index}>{section.title.trim() || `Untitled section ${index + 1}`}</option>
            {/each}
        </select>
    {/if}
    <button type="button" onclick={addSection}>Add section</button>
</nav>
<div class="sections" bind:this={sectionsElement}>
{#each sections as section, sectionIndex (sectionIndex)}
    <section class="section" id="form-section-{sectionIndex}" data-section-index={sectionIndex} tabindex="-1" aria-label="Section {sectionIndex + 1}">
        <div class="section-header">
            <h2>{section.title.trim() || "Untitled section"}</h2>
            <details class="section-settings">
                <summary>Section settings</summary>

        <label>
            Title:
            <input type="text" bind:value={section.title} placeholder="Personal information" />
        </label>
        <label>
            Description (optional):
            <input
                type="text"
                value={section.description ?? ""}
                placeholder="Tell us a little about yourself"
                oninput={(event) => setDescription(section, event.currentTarget.value)}
            />
        </label>
        <div class="section-actions">
            <button
                type="button"
                onclick={() => moveSection(sectionIndex, -1)}
                disabled={sectionIndex === 0}
            >
                Move section up
            </button>
            <button
                type="button"
                onclick={() => moveSection(sectionIndex, 1)}
                disabled={sectionIndex === sections.length - 1}
            >
                Move section down
            </button>
            <button type="button" class="danger" onclick={() => removeSection(sectionIndex)}>
                Remove section
            </button>
        </div>
            </details>
        </div>

        {#each errors.filter(
            (error) => error.sectionIndex === sectionIndex &&
                error.rowIndex === undefined
        ) as error}
            <p>{error.message}</p>
        {/each}

        {#each section.rows as row, rowIndex (rowIndex)}
            <div class="row" role="group" aria-label="Row {rowIndex + 1}">
                <div class="row-head">
                    <details class="row-settings">
                    <summary>Row {rowIndex + 1} options</summary>
                    <div class="row-actions">
                    <button
                        type="button"
                        onclick={() => moveRow(sectionIndex, rowIndex, -1)}
                        disabled={sectionIndex === 0 && rowIndex === 0}
                    >
                        Move row up
                    </button>
                    <button
                        type="button"
                        onclick={() => moveRow(sectionIndex, rowIndex, 1)}
                        disabled={sectionIndex === sections.length - 1 &&
                            rowIndex === section.rows.length - 1}
                    >
                        Move row down
                    </button>
                    {#if !row.some((field) => isDisplayContent(field.type))}
                        <button type="button" onclick={() => addFieldToRow(row)}>
                            Add side-by-side question
                        </button>
                    {/if}
                    </div>
                    </details>
                </div>

                {#each errors.filter(
                    (error) => error.sectionIndex === sectionIndex &&
                        error.rowIndex === rowIndex
                ) as error}
                    <p>{error.message}</p>
                {/each}

                <div class="questions">
                {#each row as field, index (field.id)}
                    <div class="question" class:moving={activeQuestionId === field.id} class:editing={editingQuestionId === field.id}>
                        <div class="question-header">
                        <span
                            class="drag-handle"
                            data-question-grip={field.id}
                            draggable="true"
                            role="button"
                            tabindex="0"
                            aria-label="Move {isDisplayContent(field.type) ? fieldTypes[field.type].toLowerCase() : 'question'} {itemName(field)}"
                            aria-pressed={movingQuestionId === field.id}
                            title="Drag or select to move this question"
                            onclick={() => toggleMoving(field.id, sectionIndex)}
                            onkeydown={(event) => selectHandle(event, field.id, sectionIndex)}
                            ondragstart={(event) => startDrag(event, field.id)}
                            ondragend={endDrag}
                        >
                            <svg viewBox="0 0 12 18" aria-hidden="true" focusable="false">
                                <circle cx="3" cy="3" r="1.5" />
                                <circle cx="9" cy="3" r="1.5" />
                                <circle cx="3" cy="9" r="1.5" />
                                <circle cx="9" cy="9" r="1.5" />
                                <circle cx="3" cy="15" r="1.5" />
                                <circle cx="9" cy="15" r="1.5" />
                            </svg>
                        </span>
                        <button
                            type="button"
                            class="question-toggle"
                            aria-expanded={editingQuestionId === field.id}
                            onclick={() => editingQuestionId = editingQuestionId === field.id ? null : field.id}
                        >
                            <strong>{itemName(field)}</strong>
                            <span>{fieldTypes[field.type]}{field.required ? " · Required" : ""}{field.show_when ? " · Conditional" : ""}{field.identity ? " · From sign-in" : ""}</span>
                        </button>
                        </div>
                        {#if editingQuestionId === field.id}
                        <fieldset class="question-settings" aria-label={isDisplayContent(field.type) ? "Content settings" : "Question settings"}>
                        {#if field.type === "display_text"}
                            <span>Text</span>
                            <RichTextEditor label="Text" bind:value={field.label} />
                        {:else}
                            <span>Question</span>
                            <RichTextEditor label="Question" bind:value={field.label} />
                        <label>
                            Input type:
                            <select
                                value={field.type}
                                onchange={(event) =>
                                    changeFieldType(field, event.currentTarget.value as FieldType)}
                            >
                                <option value="text">Short text</option>
                                <option value="long_text">Long text</option>
                                <option value="email">Email</option>
                                <option value="phone">Phone number</option>
                                <option value="date">Date</option>
                                <option value="location">Location</option>
                                <option value="url">URL</option>
                                <option value="integer">Integer (whole number)</option>
                                <option value="number">Number (decimal allowed)</option>
                                <option value="single_choice">Single choice (select one)</option>
                                <option value="dropdown">Dropdown (select one from a list)</option>
                                <option value="multi_choice">Checkboxes (select multiple)</option>
                                <option value="checkbox">Checkbox</option>
                                <option value="file">File upload</option>
                            </select>
                        </label>

                        {#if identityChoices(field.type).length}
                            <label>
                                Fill from sign-in:
                                <select
                                    value={field.identity ?? ""}
                                    onchange={(event) => {
                                        const choice = event.currentTarget.value as NonNullable<Field["identity"]> | "";
                                        if (choice) field.identity = choice;
                                        else delete field.identity;
                                    }}
                                >
                                    <option value="">Don't fill</option>
                                    {#each identityChoices(field.type) as choice (choice)}
                                        <option value={choice}>{identityLabels[choice]}</option>
                                    {/each}
                                </select>
                            </label>
                        {/if}

                        {#if field.type === "long_text"}
                            <label>Maximum words <input type="number" min="1" max="10000" bind:value={field.max_words} /></label>
                            <label>Maximum characters <input type="number" min="1" max="10000" bind:value={field.max_characters} /></label>
                        {:else if field.type === "location"}
                            <label>
                                <input type="checkbox" checked={field.location?.multiple ?? false}
                                    onchange={(event) => field.location = { ...field.location, multiple: event.currentTarget.checked }} />
                                Allow multiple locations
                            </label>
                            <label>
                                Suggested cities or regions (one per line)
                                <textarea rows="4" value={field.location?.suggestions?.join("\n") ?? ""}
                                    onchange={(event) => field.location = {
                                        ...field.location,
                                        suggestions: event.currentTarget.value.split("\n").map((line) => line.trim()).filter(Boolean),
                                    }}></textarea>
                            </label>
                        {:else if field.type === "url"}
                            <label>
                                <input type="checkbox" checked={field.link_rules?.https_required ?? false}
                                    onchange={(event) => setLinkRules(field, event.currentTarget.checked, allowedLinkHosts(field.link_rules).join(", "))} />
                                Require HTTPS
                            </label>
                            <label>
                                Allowed domains (comma-separated)
                                <input type="text" placeholder="github.com, gitlab.com" value={allowedLinkHosts(field.link_rules).join(", ")}
                                    onchange={(event) => setLinkRules(field, field.link_rules?.https_required ?? false, event.currentTarget.value)} />
                            </label>
                        {/if}

                        {#if isChoiceType(field.type)}
                            <div class="options">
                                <h4>Options</h4>

                                {#each field.options ?? [] as option, optionIndex (option.id)}
                                    <div class="option">
                                        <label>
                                            Option {optionIndex + 1}:
                                            <input
                                                type="text"
                                                bind:value={option.label}
                                                placeholder="Enter an option"
                                            />
                                        </label>

                                        <button
                                            type="button"
                                            class="quiet"
                                            onclick={() => removeOption(field, option.id)}
                                        >
                                            Remove option
                                        </button>

                                        {#each errors.filter(
                                            (error) => error.fieldId === field.id &&
                                                error.optionIndex === optionIndex
                                        ) as error}
                                            <p>{error.message}</p>
                                        {/each}
                                    </div>
                                {/each}

                                <button
                                    type="button"
                                    onclick={() => addOption(field)}
                                >
                                    + Add option
                                </button>
                                {#if !field.options?.some((option) => option.label.trim().toLowerCase() === "other")}
                                    <button type="button" onclick={() => addOther(section, rowIndex, field)}>+ Add Other with text input</button>
                                {/if}
                            </div>
                        {/if}

                        {#if field.type === "file"}
                            {@const config = fileFields[field.id]}

                            {#if config !== undefined}
                                <div class="file-settings">
                                    <h4 id="formats-{field.id}">Accepted formats</h4>
                                    <div class="file-formats" role="group" aria-labelledby="formats-{field.id}">
                                    {#each FILE_TYPES as fileType (fileType.value)}
                                        <label>
                                            <input
                                                type="checkbox"
                                                checked={config.types.includes(fileType.value)}
                                                onchange={() =>
                                                    toggleFileType(config, fileType.value)}
                                            />
                                            {fileType.label}
                                        </label>
                                    {/each}
                                    </div>
                                    <label class="file-size">
                                        Maximum file size
                                        <span class="file-size-control">
                                        <input
                                            type="number"
                                            min={1 / BYTES_PER_MIB}
                                            max={MAX_FILE_SIZE / BYTES_PER_MIB}
                                            step="any"
                                            value={config.max_bytes === 0
                                                ? ""
                                                : config.max_bytes / BYTES_PER_MIB}
                                            oninput={(event) =>
                                                changeFileSize(config, event.currentTarget.valueAsNumber)}
                                        />
                                        <span>MiB</span>
                                        </span>
                                    </label>
                                </div>
                            {:else}
                                <button
                                    type="button"
                                    onclick={() => changeFieldType(field, "file")}
                                >
                                    Initialize file settings
                                </button>
                            {/if}
                        {/if}

                        <label>
                            <input type="checkbox" bind:checked={field.required} />
                            Required
                        </label>

                        {/if}
                        {@render visibilitySettings(field, section)}
                        <button type="button" class="danger" onclick={() => takeField(section, rowIndex, index)}>
                            {isDisplayContent(field.type) ? "Remove content" : "Remove question"}
                        </button>
                        </fieldset>
                        {/if}
                        {#each errors.filter(
                            (error) => error.fieldId === field.id &&
                                (editingQuestionId !== field.id || error.optionIndex === undefined)
                        ) as error}
                            <p class="field-error">{error.message}</p>
                        {/each}
                    </div>
                {/each}
                </div>
            </div>
        {/each}


        <div class="section-actions">
            <button type="button" onclick={() => addField(section)}>
                Add question
            </button>
            <button type="button" onclick={() => addField(section, "display_text")}>Add text</button>
        </div>
    </section>
{/each}
</div>
</div>

{#snippet visibilitySettings(field: Field, section: Section)}
    {@const sources = visibilitySources(field)}
    {@const source = sources.find((candidate) => candidate.id === field.show_when?.field_id)}
    {#if sources.length || field.show_when}
        <div class="visibility-settings">
            <label>
                Show only when
                <select value={field.show_when?.field_id ?? ""} onchange={(event) =>
                    setVisibilitySource(field, event.currentTarget.value)}>
                    <option value="">Always show</option>
                    {#if field.show_when && !source}
                        <option value={field.show_when.field_id} disabled>Earlier question unavailable</option>
                    {/if}
                    {#each sources as candidate (candidate.id)}
                        <option value={candidate.id}>{itemName(candidate)}</option>
                    {/each}
                </select>
            </label>
            {#if field.show_when && source}
                {@const rule = field.show_when}
                {#if source.type === "text"}
                    <label>
                        Answer is
                        <input type="text" maxlength="255" placeholder="Carnegie Mellon University"
                            value={typeof rule.value === "string" ? rule.value : ""}
                            oninput={(event) => (rule.value = event.currentTarget.value)} />
                    </label>
                {:else}
                    <label>
                        {source.type === "multi_choice" ? "Includes answer" : "Answer is"}
                        <select value={rule.value} onchange={(event) => {
                            const choice = visibilityChoices(source).find(
                                ({ value }) => String(value) === event.currentTarget.value,
                            );
                            if (choice) rule.value = choice.value;
                        }}>
                            {#if !visibilityChoices(source).some(({ value }) => value === rule.value)}
                                <option value={rule.value} disabled>Choose an answer</option>
                            {/if}
                            {#each visibilityChoices(source) as choice (choice.value)}
                                <option value={choice.value}>{choice.label}</option>
                            {/each}
                        </select>
                    </label>
                {/if}
                {#if field.type === "text" && isChoiceType(source.type) && typeof rule.value === "string" && rule.value &&
                    section.rows.some((row) => row.some((candidate) => candidate.id === source.id))}
                    <label>
                        <input type="checkbox" checked={rule.inline ?? false} onchange={(event) => {
                            if (event.currentTarget.checked) rule.inline = true;
                            else delete rule.inline;
                        }} />
                        Show text box beside the selected option
                    </label>
                {/if}
            {/if}
        </div>
    {/if}
{/snippet}

<style>
    .visibility-settings {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr));
        gap: 0.75rem;
    }


    .move-controls {
        position: sticky;
        top: 0;
        z-index: 1;
        margin: 0 0 1rem;
        padding: .75rem 0 .75rem 1.25rem;
        border-left: 2px solid var(--accent);
        background: var(--bg);
    }

    .move-controls p {
        margin: 0;
    }

    .move-fields {
        display: grid;
        grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto;
        align-items: end;
        gap: .5rem;
    }

    .move-fields label,
    .move-fields select {
        min-width: 0;
    }

    .move-controls .move-hint {
        margin-top: .5rem;
        color: var(--text-muted);
        font-size: .875rem;
    }

    .editor-layout {
        display: grid;
        grid-template-columns: minmax(10rem, 13rem) minmax(0, 1fr);
        align-items: start;
        gap: clamp(1rem, 3vw, 2.5rem);
    }

    .section-nav {
        position: sticky;
        top: 1rem;
        display: grid;
        gap: .25rem;
    }

    .section-links {
        display: grid;
        max-height: min(55vh, 30rem);
        overflow-y: auto;
    }

    .section-nav .section-jump {
        display: none;
    }

    .section-links {
        border-left: 1px solid var(--border);
    }

    .section-nav a {
        padding: .5rem 0 .5rem 1.25rem;
        color: var(--text-muted);
        overflow-wrap: anywhere;
        text-decoration: none;
        transition: color .2s;
    }

    .section-nav a:hover {
        color: var(--text);
    }

    .section-nav button {
        justify-self: start;
        margin-top: .75rem;
    }

    .sections {
        display: grid;
        gap: 3.5rem;
        min-width: 0;
    }

    .section {
        min-width: 0;
        scroll-margin-top: 1rem;
    }

    .section h2 {
        margin: 0;
        font-size: 1.5rem;
        overflow-wrap: anywhere;
    }

    .section-header {
        display: grid;
        gap: .5rem;
        margin-bottom: 1rem;
    }

    summary {
        width: fit-content;
        cursor: pointer;
        color: var(--text-muted);
        font-size: .875rem;
    }

    .row {
        margin-bottom: .75rem;
    }

    .row-head {
        margin-bottom: .25rem;
    }

    .row-actions,
    .section-actions {
        display: flex;
        flex-wrap: wrap;
        gap: .5rem;
        margin-top: .5rem;
    }

    .questions {
        display: flex;
        flex-wrap: wrap;
        align-items: start;
        gap: .5rem;
    }

    .question {
        flex: 1 1 10rem;
        min-width: 0;
        border: 1px solid var(--border);
        border-radius: var(--radius);
        background: var(--surface);
        transition: border-color .2s;
    }

    .question:hover {
        border-color: var(--border-strong);
    }

    .question.editing {
        flex-basis: 100%;
        border-color: var(--accent);
    }

    .question.moving {
        outline: 2px solid var(--accent);
        outline-offset: -2px;
    }

    .question-header {
        display: flex;
        align-items: center;
        padding: .25rem;
    }

    .question-header .question-toggle {
        display: grid;
        gap: .125rem;
        flex: 1;
        min-width: 0;
        text-align: left;
        background: transparent;
        border: 0;
        border-radius: 0;
        overflow-wrap: anywhere;
    }

    .question-header .question-toggle:active {
        transform: none;
    }

    .option {
        display: flex;
        flex-wrap: wrap;
        align-items: end;
        gap: 0 1.25rem;
    }

    .option label {
        flex: 1 1 12rem;
    }

    .option p {
        flex-basis: 100%;
        margin: .375rem 0 0;
        color: var(--error);
        font-size: .875rem;
    }

    .options > button {
        margin: 1.25rem .5rem 0 0;
    }

    .file-settings {
        margin-top: 1.25rem;
    }

    .file-settings h4 {
        margin: 0 0 .5rem;
    }

    .file-formats {
        display: flex;
        flex-wrap: wrap;
        gap: .5rem;
    }

    .file-formats label {
        min-height: 2.75rem;
        margin: 0;
        padding: .375rem .625rem;
        border: 1px solid var(--border);
        border-radius: var(--radius);
        cursor: pointer;
    }

    .file-formats label:has(:checked) {
        border-color: var(--accent);
        background: var(--accent-soft);
    }

    .file-size-control {
        display: flex;
        align-items: center;
        gap: .5rem;
    }

    .file-size-control input {
        max-width: 8rem;
    }

    .file-size-control span {
        color: var(--text-muted);
        font-size: .875rem;
    }

    .question-toggle span {
        color: var(--text-muted);
        font-size: .875rem;
        font-weight: normal;
    }

    .question .question-settings {
        padding: 1.25rem;
        border-top: 1px solid var(--border);
    }

    .section > p,
    .row > p {
        margin: .375rem 0 .75rem;
        color: var(--error);
        font-size: .875rem;
    }

    .field-error {
        margin: 0 .75rem .5rem;
        color: var(--error);
        font-size: .875rem;
    }

    .drag-handle {
        display: grid;
        place-items: center;
        flex: 0 0 2.75rem;
        height: 2.75rem;
        border-radius: var(--radius);
        color: var(--text-muted);
        cursor: grab;
    }

    @media (max-width: 46rem) {
        .editor-layout {
            grid-template-columns: minmax(0, 1fr);
        }

        .section-nav {
            position: static;
            grid-template-columns: minmax(0, 1fr) auto;
            align-items: center;
        }

        .section-links {
            display: none;
        }

        .section-nav .section-jump {
            display: block;
            min-width: 0;
        }

        .move-fields {
            grid-template-columns: minmax(0, 1fr);
        }

        .move-fields button {
            justify-self: start;
        }

        .section-nav button {
            margin-top: 0;
        }
    }

    .drag-handle:hover,
    .drag-handle[aria-pressed="true"] {
        background: var(--accent-soft);
        color: var(--accent);
    }

    .drag-handle:active {
        cursor: grabbing;
    }

    .drag-handle svg {
        width: 0.75rem;
        height: 1.125rem;
        fill: currentColor;
    }

    .insertion-line {
        position: fixed;
        z-index: 5;
        pointer-events: none;
        border-radius: 3px;
        background: var(--brand-gradient);
    }
</style>

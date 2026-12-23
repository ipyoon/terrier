import type { components } from "../api/schema.d.ts";
import type { Question } from "./table-view.ts";

type Application = components["schemas"]["Application"];
type Answer = components["schemas"]["Answer"];

/** The values a `choices` filter offers for the question, with their labels. */
export function choiceValues(question: Question, applications: Application[] = []) {
  if (question.type === "file") {
    return [
      { value: "uploaded", label: "Uploaded" },
      { value: "", label: "No file" },
    ];
  }
  if (question.type === "checkbox") {
    return [
      { value: "true", label: "Yes" },
      { value: "false", label: "No" },
    ];
  }

  const labels = new Map((question.options ?? []).map(({ id, label }) => [id, new Set([label])]));
  for (const application of applications) {
    for (const [id, label] of Object.entries(
      application.submitted_choice_labels?.[question.id] ?? {},
    )) {
      const names = labels.get(id);
      if (names) names.add(label);
      else labels.set(id, new Set([label]));
    }
  }
  return [
    ...Array.from(labels, ([value, names]) => ({ value, label: [...names].join(" / ") })),
    { value: "", label: "No answer" },
  ];
}

// An unchecked checkbox may be stored as false or left out, so both read as "false".
export function answerValues(question: Question, answer: Answer | undefined) {
  if (question.type === "checkbox") return [answer === true ? "true" : "false"];
  if (question.type === "file")
    return [typeof answer === "string" && answer !== "" ? "uploaded" : ""];
  if (Array.isArray(answer)) return answer.length > 0 ? answer : [""];
  if (typeof answer === "string") return [answer];
  return [""];
}

/** The answer as shown in the table, with option labels in place of option IDs. */
export function displayAnswer(
  question: Question,
  answer: Answer | undefined,
  submittedLabels?: Record<string, string>,
  inlineAnswers?: Record<string, string>,
) {
  if (question.type === "checkbox") return answer === true ? "Yes" : "No";
  if (answer === undefined || answer === null || typeof answer === "boolean") {
    return "";
  }

  if (inlineAnswers || submittedLabels || question.options) {
    const labels = new Map((question.options ?? []).map((option) => [option.id, option.label]));
    const ids = Array.isArray(answer) ? answer : [String(answer)];
    return ids
      .map((id) => inlineAnswers?.[id] ?? submittedLabels?.[id] ?? labels.get(id) ?? id)
      .join(", ");
  }

  return Array.isArray(answer) ? answer.join(", ") : String(answer);
}

export function displayApplicationAnswer(question: Question, application: Application) {
  const id = question.id;
  if (question.type === "file") {
    return application.files.find((file) => file.id === application.data[id])?.filename ?? "";
  }
  return displayAnswer(
    question,
    application.data[id],
    application.submitted_choice_labels?.[id],
    application.submitted_inline_answers?.[id],
  );
}

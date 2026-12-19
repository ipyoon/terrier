import { merge } from "$lib/forms/answers";
import type { Answer, Answers } from "$lib/forms/types";

/** Answers kept in this tab while signed out, with the saved copy they started from. */
export type Unsaved = { base: Answers; answers: Answers };

function isString(value: unknown): value is string {
  return value?.constructor === String;
}

// Checks each value's kind only; the server checks answers against the form when they are saved.
function isAnswer(value: unknown): value is Answer {
  return (
    value === null ||
    isString(value) ||
    Number.isFinite(value) ||
    value === true ||
    value === false ||
    (Array.isArray(value) && value.every((item) => isString(item)))
  );
}

function isAnswers(value: unknown): value is Answers {
  return (
    value instanceof Object &&
    !Array.isArray(value) &&
    Object.values(value).every((answer) => isAnswer(answer))
  );
}

function isUnsaved(value: unknown): value is Unsaved {
  return (
    value instanceof Object &&
    "base" in value &&
    "answers" in value &&
    isAnswers(value.base) &&
    isAnswers(value.answers)
  );
}

/** Keeps answers in session storage, which lasts until the tab closes and survives signing in again. */
export function keepUnsaved(key: string, unsaved: Unsaved) {
  sessionStorage.setItem(key, JSON.stringify(unsaved));
}

export function unsavedKey(slug: string, userId: string, formSlug?: string) {
  const key = `terrier:apply:${slug}:${userId}`;

  return formSlug === undefined ? key : `${key}:${formSlug}`;
}

/** Removes answers kept by {@link keepUnsaved} and merges them with `saved`, with a message saying what happened. */
export function restoreUnsaved(key: string, saved: Answers) {
  const unsaved = takeUnsaved(key);

  if (unsaved === "unreadable") {
    return { answers: saved, info: "Answers kept on this device could not be restored." };
  }

  if (unsaved === null) {
    return { answers: saved, info: null };
  }

  return {
    answers: merge(unsaved.base, unsaved.answers, saved).merged,
    info: "Your answers from before you signed in again were restored.",
  };
}

/** Removes and returns answers kept by {@link keepUnsaved}: `null` when there are none, `"unreadable"` when they cannot be read. */
function takeUnsaved(key: string) {
  const stored = sessionStorage.getItem(key);

  if (stored === null) {
    return null;
  }

  sessionStorage.removeItem(key);

  try {
    const parsed: unknown = JSON.parse(stored);

    return isUnsaved(parsed) ? parsed : "unreadable";
  } catch {
    return "unreadable";
  }
}

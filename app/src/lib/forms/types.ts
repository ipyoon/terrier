import type { components } from "$lib/api/schema";

export type Form = components["schemas"]["Form"];

export type Section = components["schemas"]["Section"];

export type Field = components["schemas"]["Field"];

export type Answer = components["schemas"]["Answer"];

/** Answers keyed by field `id`. */
export type Answers = components["schemas"]["SaveApplication"]["data"];

/** Error messages keyed by field `id`. */
export type FieldErrors = Record<string, string>;

/** Accepted types and size for a `file` question. */
export type FileRules = components["schemas"]["FileField"];

/** An uploaded file, keyed by its ID in {@link Answers}. */
export type AttachedFile = { filename: string; href: string; previewHref?: string };

/** Uploads a file for a `file` field and resolves to the file ID to store as its answer. */
export type Upload = (field: Field, file: File) => Promise<string>;

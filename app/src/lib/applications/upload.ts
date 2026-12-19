import type { components } from "$lib/api/schema";

type ErrorResponse = components["schemas"]["ErrorResponse"];

type FileInfo = components["schemas"]["FileInfo"];

// These check only the fields this module reads; the API's OpenAPI definition documents the rest.
function isFileInfo(value: unknown): value is FileInfo {
  return value instanceof Object && "id" in value;
}

function isErrorResponse(value: unknown): value is ErrorResponse {
  return value instanceof Object && "message" in value;
}

/** Explains a failed upload whose response is not an API error, such as a proxy's size limit. */
function failure(status: number) {
  return status === 413
    ? "This file is too large to upload."
    : "The file could not be uploaded. Try again.";
}

/**
 * Uploads `file` for the question `field` of the signed-in person's application, or of their response
 * to the form `formSlug`. The generated client cannot send multipart bodies, so this uses fetch and sends the CSRF token itself.
 */
export async function uploadFile(
  slug: string,
  userId: string,
  field: string,
  file: File,
  csrfToken: string,
  formSlug?: string,
) {
  const form = new FormData();

  form.append("file", file);

  const query = new URLSearchParams({ field });

  if (formSlug !== undefined) query.set("form", formSlug);

  const response = await fetch(
    `/api/hackathons/${encodeURIComponent(slug)}/applications/${userId}/files?${query}`,
    { method: "POST", body: form, headers: { "x-csrf-token": csrfToken } },
  );

  // A proxy in front of the API, such as one enforcing a size limit, can answer with a body that is not JSON.
  const body: unknown = await response.json().catch(() => null);

  if (response.ok && isFileInfo(body)) {
    return { status: response.status, id: body.id, message: null };
  }

  if (!response.ok && isErrorResponse(body)) {
    const fields = body.fields ?? {};

    return {
      status: response.status,
      id: null,
      message: fields.file ?? fields.field ?? body.message,
    };
  }

  return { status: response.status, id: null, message: failure(response.status) };
}

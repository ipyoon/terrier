import type { components } from "../api/schema.d.ts";

type Decision = components["schemas"]["TravelDecision"];
type Request = components["schemas"]["TravelReimbursement"];

export function travelDraft(request: Request | null) {
  return {
    requested: false,
    status: request?.status ?? "",
    message: request?.partial_message ?? "",
    amount: request?.approved_amount ?? "",
    currency: request?.currency ?? "",
  };
}

export function travelEmailMessage(request: Request | null, requested = false) {
  const noTravelFunding = "You will not receive a travel reimbursement.";
  if (request === null) return requested ? noTravelFunding : null;
  switch (request.status) {
    case "partial":
      return request.partial_message?.trim() ?? null;
    case "approved":
    case "paid":
      return typeof request.approved_amount === "string" && typeof request.currency === "string"
        ? `Your travel reimbursement request was approved for ${request.approved_amount} ${request.currency}.`
        : "Your travel reimbursement request was approved.";
    case "pending":
      return noTravelFunding;
    case "denied":
    case "rejected":
      return "Your travel reimbursement request was denied.";
    default:
      return null;
  }
}

export function travelDecision(
  draft: ReturnType<typeof travelDraft>,
  applicationVersion: number,
  request: Request | null,
): { body: Decision } | { error: string } {
  if (!request && !draft.requested) {
    return { error: "Confirm that the applicant requested travel funding." };
  }
  const body = {
    application_version: applicationVersion,
    ...(request ? { version: request.version } : { requested: true }),
    status: draft.status,
  };
  switch (draft.status) {
    case "partial": {
      const message = draft.message.trim();
      if (!message) return { error: "Enter the offer to include in the acceptance email." };
      return { body: { ...body, partial_message: message } };
    }
    case "approved": {
      const amount = draft.amount.trim();
      const currency = draft.currency.trim().toUpperCase();
      if (!/^\d+(?:\.\d+)?$/u.test(amount))
        return { error: "Enter a nonnegative amount, such as 125.50." };
      if (!/^[A-Z]{3}$/u.test(currency))
        return { error: "Enter a three-letter currency code, such as USD." };
      return { body: { ...body, approved_amount: amount, currency } };
    }
    case "denied":
      return { body };
    default:
      return { error: "Choose a travel funding decision." };
  }
}

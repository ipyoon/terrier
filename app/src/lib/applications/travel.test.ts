import assert from "node:assert/strict";
import { test } from "node:test";
import { travelDecision, travelDraft, travelEmailMessage } from "./travel.ts";

const partial = { version: 4, status: "partial", partial_message: "Half your train fare." };

void test("travel outcomes add decision text to acceptance email previews", () => {
  assert.equal(travelEmailMessage(partial), partial.partial_message);
  assert.equal(
    travelEmailMessage({ ...partial, partial_message: "  Train fare.\nBus fare. " }),
    "Train fare.\nBus fare.",
  );
  for (const status of ["approved", "paid"]) {
    assert.equal(
      travelEmailMessage({ ...partial, status, approved_amount: "75", currency: "USD" }),
      "Your travel reimbursement request was approved for 75 USD.",
    );
  }
  for (const status of ["denied", "rejected"]) {
    assert.equal(
      travelEmailMessage({ ...partial, status }),
      "Your travel reimbursement request was denied.",
    );
  }
  assert.equal(
    travelEmailMessage({ ...partial, status: "pending" }, true),
    "You will not receive a travel reimbursement.",
  );
  assert.equal(travelEmailMessage({ ...partial, status: "pending" }, false), null);
  assert.equal(travelEmailMessage(null, true), null);
  assert.equal(travelEmailMessage({ ...partial, status: "withdrawn" }, true), null);
  assert.equal(travelEmailMessage(null), null);
});

void test("a new request requires confirmation, a decision and a nonblank partial offer", () => {
  const draft = travelDraft(null);
  assert.ok("error" in travelDecision(draft, 3, null));
  draft.requested = true;
  assert.ok("error" in travelDecision(draft, 3, null));
  draft.status = "partial";
  for (const message of ["", " \t\n "]) {
    draft.message = message;
    assert.ok("error" in travelDecision(draft, 3, null));
  }
  draft.message = "  Half your train fare. ";
  draft.requested = false;
  assert.ok("error" in travelDecision(draft, 3, null));
  draft.requested = true;
  assert.deepEqual(travelDecision(draft, 3, null), {
    body: {
      application_version: 3,
      requested: true,
      status: "partial",
      partial_message: partial.partial_message,
    },
  });
});

void test("restores a saved offer and sends both revisions when editing", () => {
  const draft = travelDraft(partial);
  assert.equal(draft.message, partial.partial_message);
  draft.message = "One bus ticket.";
  assert.deepEqual(travelDecision(draft, 9, partial), {
    body: {
      application_version: 9,
      version: 4,
      status: "partial",
      partial_message: "One bus ticket.",
    },
  });
  assert.equal(travelDraft(null).message, "");
});

void test("switching decisions sends only the relevant funding fields", () => {
  const draft = travelDraft(partial);
  draft.status = "approved";
  draft.currency = "usd";
  for (const amount of ["", "-5", "1e3", "1.2.3"]) {
    draft.amount = amount;
    assert.ok("error" in travelDecision(draft, 8, partial));
  }
  draft.amount = "125.50";
  assert.deepEqual(travelDecision(draft, 8, partial), {
    body: {
      application_version: 8,
      version: 4,
      status: "approved",
      approved_amount: "125.50",
      currency: "USD",
    },
  });
  draft.currency = "US";
  assert.ok("error" in travelDecision(draft, 8, partial));
  draft.status = "denied";
  assert.deepEqual(travelDecision(draft, 8, partial), {
    body: { application_version: 8, version: 4, status: "denied" },
  });
});

import { untrack } from "svelte";
import { api } from "$lib/api/client";
import type { components } from "$lib/api/schema";
import type { Session } from "$lib/auth";
import { canonicalAnswers, merge, restoreRemovedAnswers } from "$lib/forms/answers";
import { applyIdentity } from "$lib/forms/form";
import type { Answers } from "$lib/forms/types";
import { answerErrors, fetchApplication, OFFLINE } from "./requests";
import { keepUnsaved, restoreUnsaved, unsavedKey } from "./unsaved";

type Schemas = components["schemas"];

/** One applicant's application to one hackathon: the answers on the page, autosaving, and submitting. */
export class ApplicationEditor {
  hackathon: Schemas["Hackathon"];
  application = $state<Schemas["Application"] | null>(null);
  answers = $state<Answers>({});
  signedOut = $state(false);
  saveState = $state<"saved" | "unsaved" | "saving" | "failed">("saved");
  /** Why the last save failed. */
  notice = $state<string | null>(null);
  /** Why the last submission failed. Later autosaves do not clear it; a successful submission does. */
  submitNotice = $state<string | null>(null);
  info = $state<string | null>(null);
  now = $state(Date.now());
  /** Each message is shown until its question's answer changes. */
  errors = $state<Record<string, { message: string; answer: string }>>({});

  status = $derived(this.application?.status ?? null);
  get editable() {
    const { allow_application_edits, application_deadline } = this.hackathon.settings;
    const { edits_locked: locked } = this.application ?? {};
    const open = Date.parse(application_deadline) > this.now;
    const canEdit = this.status === "pending" && allow_application_edits !== false;
    return open && (this.status === null || (canEdit && locked !== true));
  }

  readonly slug: string;
  readonly session: Session;
  /** A plain copy of the saved working copy that `application.version` holds. Never `answers` itself. */
  #base: Answers = {};
  #timer: ReturnType<typeof setTimeout> | undefined;
  #queue = Promise.resolve(true);
  readonly #unsavedKey: string;

  constructor(
    slug: string,
    session: Session,
    hackathon: Schemas["Hackathon"],
    application: Schemas["Application"] | null,
  ) {
    this.slug = slug;
    this.session = session;
    this.#unsavedKey = unsavedKey(slug, session.user.id);
    this.hackathon = $state.raw(hackathon);
    this.application = application;
    this.#base = $state.snapshot(application?.draft_data ?? {});
    this.answers = $state.snapshot(this.#base);
  }

  /** Brings back answers kept in this tab before signing in again. */
  restoreUnsaved() {
    const restored = restoreUnsaved(this.#unsavedKey, this.#base);

    this.answers = $state.snapshot(restored.answers);
    this.info = restored.info;
    this.#restoreRemovedAnswers();
    applyIdentity(this.hackathon.settings.application_schema, this.answers, this.session.user);
  }

  /** Saves shortly after the answers change. Run it in an effect, which reruns it on every change. */
  autosave() {
    const current = canonicalAnswers(this.answers);

    if (!untrack(() => this.editable)) {
      return;
    }

    if (this.signedOut) {
      keepUnsaved(this.#unsavedKey, { base: this.#base, answers: $state.snapshot(this.answers) });

      return;
    }

    if (current !== canonicalAnswers(this.#base)) {
      this.saveState = "unsaved";
      clearTimeout(this.#timer);
      this.#timer = setTimeout(() => void this.persist(false), 800);
    }
  }

  /** Sends saves one at a time, so a slow response cannot overwrite newer answers. */
  persist(asSubmission: boolean) {
    clearTimeout(this.#timer);
    this.#queue = this.#queue.then(() => this.#send(asSubmission));

    return this.#queue;
  }

  /** Loads changes saved elsewhere, after saves already queued. */
  sync() {
    this.#queue = this.#queue.then(() => this.#refresh());

    return this.#queue;
  }

  signOut() {
    this.signedOut = true;
    this.saveState = "failed";
    this.notice =
      "You were signed out. Your answers are kept on this device. Sign in again to keep saving.";
    keepUnsaved(this.#unsavedKey, { base: this.#base, answers: $state.snapshot(this.answers) });
  }

  #settle() {
    this.saveState =
      canonicalAnswers(this.answers) === canonicalAnswers(this.#base) ? "saved" : "unsaved";
  }

  /** Puts back the saved answer to each removed question, since the server keeps only unchanged ones. */
  #restoreRemovedAnswers() {
    const form = this.hackathon.settings.application_schema;
    const restored = restoreRemovedAnswers($state.snapshot(this.answers), this.#base, form);

    if (restored.removed.length === 0) {
      return false;
    }

    // A copy, so later edits cannot change the saved copy the restored answers came from.
    this.answers = structuredClone(restored.answers);
    this.errors = Object.fromEntries(
      Object.entries(this.errors).filter(([key]) => !restored.removed.includes(key)),
    );
    this.info =
      "This form was updated. A question you answered was removed, so that answer was not saved.";

    return true;
  }

  async #send(asSubmission: boolean) {
    if (this.signedOut) {
      return false;
    }

    const body = $state.snapshot(this.answers);
    const unchanged = canonicalAnswers(body) === canonicalAnswers(this.#base);

    if (!asSubmission && this.application && unchanged && this.saveState !== "failed") {
      this.saveState = "saved";

      return true;
    }

    this.saveState = "saving";

    try {
      const result = await api.PUT("/api/hackathons/{slug}/applications/{user_id}", {
        params: { path: { slug: this.slug, user_id: this.session.user.id } },
        body: { data: body, submit: asSubmission, version: this.application?.version },
      });

      if (result.error) {
        return await this.#rejected(result.response.status, result.error, body, asSubmission);
      }

      this.application = result.data;
      this.#base = $state.snapshot(result.data.draft_data ?? body);
      this.notice = null;

      if (asSubmission) {
        this.errors = {};
        this.info = null;
        this.submitNotice = null;
      }

      this.#settle();

      return true;
    } catch {
      this.saveState = "failed";
      this.notice = OFFLINE;

      return false;
    }
  }

  async #rejected(
    httpStatus: number,
    error: Schemas["ErrorResponse"],
    sent: Answers,
    asSubmission: boolean,
  ) {
    if (httpStatus === 401) {
      this.signOut();
    } else if (httpStatus === 409) {
      // Another tab saved first, or the application was decided or closed meanwhile.
      if (!(await this.#refresh())) {
        this.saveState = "failed";
      }

      if (error.code !== "stale_revision") {
        this.notice = error.message;
        this.saveState = "failed";
      } else if (asSubmission) {
        this.submitNotice =
          "This application changed in another tab or window. Review your answers and submit again.";
      }
    } else if (httpStatus === 422) {
      await this.#invalid(error, sent, asSubmission);
    } else {
      this.notice = error.message;
      this.saveState = "failed";
    }

    return false;
  }

  async #invalid(error: Schemas["ErrorResponse"], sent: Answers, asSubmission: boolean) {
    if (asSubmission) {
      this.errors = {};
      this.submitNotice = "Some answers need attention before you can submit.";
    } else {
      this.notice = "Some answers could not be saved. Fix the highlighted questions.";
    }

    const rejected = answerErrors(error, sent);

    Object.assign(this.errors, rejected);

    // The form may have changed since this page loaded it, which the page cannot otherwise tell.
    // The saved draft has not, since an outdated save fails as stale before its answers are checked.
    await this.#refresh();

    const remaining = Object.keys(rejected).filter((field) => field in this.errors);
    const removed = remaining.length < Object.keys(rejected).length;

    if (removed && remaining.length === 0) {
      this.notice = null;

      if (asSubmission) {
        this.submitNotice = "This form was updated. Review your answers and submit again.";
      }
    }

    // A rejected submission saves nothing, and restored answers can now be saved, so keep the draft current.
    if (asSubmission || (removed && remaining.length === 0)) {
      this.#settle();

      if (this.saveState === "unsaved") {
        void this.persist(false);
      }
    } else {
      this.saveState = "failed";
    }
  }

  /** Loads the latest form and saved application, keeping this tab's unsaved changes on top. */
  async #refresh() {
    if (this.signedOut) {
      return false;
    }

    const latest = await fetchApplication(this.slug, this.session.user.id);

    this.now = Date.now();

    if (latest.status === 401) {
      this.signOut();

      return false;
    }

    if (latest.hackathon === null) {
      this.notice = latest.message;

      return false;
    }

    const theirs = $state.snapshot(latest.application?.draft_data ?? {});

    if (canonicalAnswers(theirs) !== canonicalAnswers(this.#base)) {
      const { merged, overlapping } = merge(this.#base, $state.snapshot(this.answers), theirs);

      this.answers = $state.snapshot(merged);
      this.info =
        overlapping.length === 0
          ? "Changes saved in another tab or window are shown here."
          : "Changes saved in another tab or window are shown here. Where both changed the same question, this tab's answer was kept.";
    }

    this.hackathon = latest.hackathon;
    applyIdentity(latest.hackathon.settings.application_schema, this.answers, this.session.user);
    this.application = latest.application;
    this.#base = theirs;
    this.#restoreRemovedAnswers();
    this.#settle();

    return true;
  }
}

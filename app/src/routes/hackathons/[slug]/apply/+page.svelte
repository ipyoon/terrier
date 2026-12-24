<script lang="ts">
  import { page } from "$app/state";
  import { onMount, tick } from "svelte";
  import { api } from "$lib/api/client";
  import type { components } from "$lib/api/schema";
  import { ApplicationEditor } from "$lib/applications/editor.svelte";
  import { fetchApplication, fetchHackathon, OFFLINE } from "$lib/applications/requests";
  import ApplicantPage from "$lib/applications/ApplicantPage.svelte";
  import ApplicationSteps from "$lib/applications/ApplicationSteps.svelte";
  import { uploadFile } from "$lib/applications/upload";
  import { loadSession, loginUrl } from "$lib/auth";
  import { canonicalAnswer, canonicalAnswers } from "$lib/forms/answers";
  import { hiddenFields } from "$lib/forms/form";
  import FormRenderer from "$lib/forms/FormRenderer.svelte";
  import type { AttachedFile, Field } from "$lib/forms/types";

  let loading = $state(true);
  let problem = $state<string | null>(null);

  /** Set when nobody was signed in on load. Signing out later is tracked by the editor. */
  let signedOut = $state(false);
  let signedOutSettings = $state<components["schemas"]["Settings"]>();
  let editor = $state<ApplicationEditor | null>(null);
  let submitting = $state(false);
  let receipt = $state<"submitted" | "updated" | null>(null);
  let receiptHeading = $state<HTMLHeadingElement>();
  let startAtReview = $state(false);
  let uploadsInFlight = $state(0);
  let signingIn = false;
  let signingOut = $state(false);
  let signOutError = $state<string | null>(null);
  let confirmWithdrawal = $state(false);
  let withdrawing = $state(false);
  let withdrawalError = $state<string | null>(null);
  let responding = $state(false);
  let confirmDecline = $state(false);
  let attendanceError = $state<string | null>(null);

  const settings = $derived(editor?.hackathon.settings ?? signedOutSettings);
  const contactEmail = $derived(settings?.contact_email.trim());
  const application = $derived(editor?.application ?? null);
  const status = $derived(editor?.status ?? null);
  const travel = $derived(application?.travel_reimbursement);
  const decided = $derived(status !== null && status !== "pending");

  // Reviewers see the submitted revision, so a locked application shows it rather than the draft.
  const lockedAnswers = $derived(status === null ? (application?.draft_data ?? {}) : (application?.data ?? {}));

  const unsubmittedChanges = $derived.by(() => {
    if (!editor || status !== "pending") return false;
    const hidden = hiddenFields(editor.hackathon.settings.application_schema, editor.answers);
    const visible = Object.fromEntries(Object.entries(editor.answers).filter(([id]) => !hidden.has(id)));
    return canonicalAnswers(visible) !== canonicalAnswers(application?.data ?? {});
  });

  const shownErrors = $derived(
    Object.fromEntries(
      Object.entries(editor?.errors ?? {})
        .filter(([key, error]) => canonicalAnswer(editor?.answers[key]) === error.answer)
        .map(([key, error]) => [key, error.message]),
    ),
  );

  const files = $derived(
    Object.fromEntries(
      (application?.files ?? []).map((file) => [
        file.id,
        {
          filename: file.filename,
          href: `/api/hackathons/${encodeURIComponent(editor?.slug ?? "")}/applications/${application?.user_id ?? ""}/files/${file.id}?preview=true`,
        } satisfies AttachedFile,
      ]),
    ),
  );

  // The server reports a passed deadline as expired; the clock check also covers a page left open past it.
  const offerExpired = $derived(
    application?.attendance_status === "expired" ||
      (application?.attendance_status === "pending" &&
        typeof application.confirmation_deadline === "string" &&
        Date.parse(application.confirmation_deadline) <= (editor?.now ?? Date.now())),
  );

  const pill = $derived.by(() => {
    switch (status) {
      case null:
        return { label: "Draft", kind: "neutral" };
      case "pending":
        return { label: "Under review", kind: "warning" };
      case "withdrawn":
        return { label: "Withdrawn", kind: "neutral" };
      case "accepted":
        if (application?.attendance_status === "confirmed") return { label: "Attendance confirmed", kind: "success" };
        if (application?.attendance_status === "declined") return { label: "Offer declined", kind: "neutral" };
        if (offerExpired) return { label: "Offer expired", kind: "neutral" };
        return { label: "Accepted", kind: "success" };
      case "waitlisted":
        return { label: "Waitlisted", kind: "" };
      case "rejected":
        return { label: "Rejected", kind: "rejected" };
      default:
        return { label: status, kind: "neutral" };
    }
  });

  function date(value: string | null | undefined) {
    return value ? new Date(value).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" }) : "";
  }

  function leave(event: BeforeUnloadEvent) {
    // Answers kept while signed out last only as long as this tab, so closing it still warns.
    if (editor?.editable && !signingIn && editor.saveState !== "saved") {
      event.preventDefault();
    }
  }

  function visibility() {
    if (!editor?.editable || editor.signedOut) {
      return;
    }

    if (document.visibilityState === "visible") {
      void editor.sync();
    } else if (editor.saveState === "unsaved") {
      void editor.persist(false);
    }
  }

  onMount(() => {
    void load();
    addEventListener("beforeunload", leave);
    document.addEventListener("visibilitychange", visibility);

    return () => {
      removeEventListener("beforeunload", leave);
      document.removeEventListener("visibilitychange", visibility);
    };
  });

  async function load() {
    const slug = page.params.slug ?? "";

    if (!slug) {
      problem = "This link does not say which hackathon to apply to. Open the application link from the hackathon's page.";
      loading = false;

      return;
    }

    try {
      const session = await loadSession();

      if (!session) {
        const found = await fetchHackathon(slug);
        signedOutSettings = found.hackathon?.settings;
        signedOut = Boolean(signedOutSettings);
        problem = found.message;

        return;
      }

      signedOut = false;

      const found = await fetchApplication(slug, session.user.id);

      if (found.hackathon === null) {
        problem = found.message;

        return;
      }

      editor = new ApplicationEditor(slug, session, found.hackathon, found.application);
      startAtReview = found.application?.status === "pending";
      editor.restoreUnsaved();
    } catch {
      problem = OFFLINE;
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    editor?.autosave();
  });

  async function upload(field: Field, file: File) {
    if (!editor || editor.signedOut) {
      throw new Error("Sign in again to upload files.");
    }

    uploadsInFlight++;

    try {
      // Files attach to an existing application.
      if (!editor.application && !(await editor.persist(false))) {
        throw new Error(editor.notice ?? "Save your application, then upload the file.");
      }

      const result = await uploadFile(editor.slug, editor.session.user.id, field.id, file, editor.session.csrfToken);

      if (result.status === 401) {
        editor.signOut();
      }

      if (result.id === null) {
        if (result.status === 409) {
          // The deadline may have passed or the application may have been decided.
          void editor.sync();
        }

        throw new Error(result.message);
      }

      // The upload changes the application version and file list.
      void editor.sync();

      return result.id;
    } finally {
      uploadsInFlight--;
    }
  }

  async function signOut() {
    if (!editor || signingOut) return;
    signingOut = true;
    signOutError = null;

    try {
      if (editor.editable && editor.saveState !== "saved" && !(await editor.persist(false))) {
        signOutError = "Save your changes before signing out.";
        return;
      }

      const { response } = await api.POST("/api/auth/logout", {
        params: { header: { "x-csrf-token": editor.session.csrfToken } },
      });
      if (!response.ok) throw new Error("Sign-out request failed");

      editor = null;
      signedOut = true;
    } catch {
      signOutError = "Couldn't sign out. Try again.";
    } finally {
      signingOut = false;
    }
  }

  async function withdrawApplication() {
    if (!editor || !application || editor.signedOut || withdrawing || submitting || signingOut) return;
    withdrawing = true;
    withdrawalError = null;

    try {
      await editor.sync();
      if (editor.status !== "pending" || !editor.application || editor.signedOut) {
        withdrawalError = "This application can no longer be withdrawn.";
        return;
      }
      const { data, error } = await api.POST("/api/hackathons/{slug}/applications/{user_id}/withdraw", {
        params: { path: { slug: editor.slug, user_id: editor.session.user.id } },
        body: { version: editor.application.version },
      });
      if (error) {
        withdrawalError = error.message;
        return;
      }
      editor.application = data;
      receipt = null;
      confirmWithdrawal = false;
    } catch {
      withdrawalError = "Couldn't withdraw your application. Try again.";
    } finally {
      withdrawing = false;
    }
  }

  async function respondToOffer(attending: boolean) {
    if (!editor || !application || editor.signedOut || responding || signingOut) return;
    responding = true;
    attendanceError = null;

    try {
      const { data, error, response } = await api.POST("/api/hackathons/{slug}/applications/{user_id}/attendance", {
        params: { path: { slug: editor.slug, user_id: editor.session.user.id } },
        body: { attending, version: application.version },
      });
      if (data) {
        editor.application = data;
        confirmDecline = false;
      } else {
        attendanceError = error?.message ?? "Couldn't save your attendance response. Try again.";
        if (response.status === 409) await editor.sync();
        if (response.status === 401) editor.signOut();
      }
    } catch {
      attendanceError = "Couldn't save your attendance response. Try again.";
    } finally {
      responding = false;
    }
  }

  async function viewApplication() {
    receipt = null;
    await tick();
    document.getElementById("application-step")?.focus({ preventScroll: true });
    scrollTo({ top: 0 });
  }

  async function submitApplication() {
    if (!editor || editor.signedOut || submitting || uploadsInFlight > 0) {
      return false;
    }

    submitting = true;
    const alreadySubmitted = editor.status === "pending";

    try {
      const saved = await editor.persist(true);
      if (saved && editor.status === "pending") {
        receipt = alreadySubmitted ? "updated" : "submitted";
        startAtReview = true;
        await tick();
        receiptHeading?.focus({ preventScroll: true });
        scrollTo({ top: 0 });
      }
      return saved;
    } finally {
      submitting = false;
    }
  }
</script>

<svelte:head>
  <title>{settings?.name ?? "Terrier"}</title>
</svelte:head>

<ApplicantPage hackathonName={settings?.name} wide={Boolean(editor?.editable && !receipt)}>
  {#if loading}
    <div class="sheet">
      <p role="status">Loading your application...</p>
    </div>
  {:else if problem}
    <div class="sheet">
      <p role="alert">{problem}</p>
    </div>
  {:else if signedOut}
    <div class="sheet">
      <h1>Apply</h1>
      <p>
        You're signed out.
        <a href={loginUrl("university")} rel="external" onclick={() => (signingIn = true)}>Sign in</a>
        to continue your application.
      </p>
    </div>
  {:else if editor}
    {@const hackathon = editor.hackathon}

    <div class="account-actions">
      <button type="button" class="secondary" disabled={signingOut || withdrawing || responding || submitting || uploadsInFlight > 0} onclick={signOut}>
        {signingOut ? "Signing out..." : "Sign out"}
      </button>
      {#if signOutError}<p role="alert">{signOutError}</p>{/if}
    </div>

    {#if status === "pending" && !editor.signedOut}
      <div class="withdrawal">
        {#if confirmWithdrawal}
          <p>Withdraw this application? You won't be able to resubmit it.</p>
          <button type="button" class="danger" disabled={withdrawing || signingOut || submitting || uploadsInFlight > 0} onclick={withdrawApplication}>
            {withdrawing ? "Withdrawing..." : "Confirm withdrawal"}
          </button>
          <button type="button" class="secondary" disabled={withdrawing} onclick={() => {
            confirmWithdrawal = false;
            withdrawalError = null;
          }}>Keep application</button>
        {:else}
          <button type="button" class="secondary" onclick={() => (confirmWithdrawal = true)}>Withdraw application</button>
        {/if}
      </div>
    {/if}
    {#if withdrawalError}<p role="alert">{withdrawalError}</p>{/if}

    {#snippet badge()}
      {#if application}
        <span class="pill {pill.kind}">{pill.label}</span>
      {/if}
    {/snippet}

    <!-- The pill names the status, so these lines add only what it does not say. -->
    {#snippet details()}
      <section class="status" aria-label="Application status">
        {#if !application}
          <p>Your application hasn't been saved yet.</p>
        {:else if application.status === "pending"}
          <p>Submitted {date(application.submitted_at)}.</p>
          {#if editor?.editable}<p>You can edit and resubmit before applications close.</p>{/if}
        {:else if application.status === "accepted" && (application.attendance_status === "pending" || application.attendance_status === "expired")}
          {#if offerExpired}
            <p>The attendance confirmation deadline has passed.</p>
          {:else if !editor?.signedOut}
            <p>{application.confirmation_deadline
              ? `Confirm your attendance by ${date(application.confirmation_deadline)}.`
              : "Let us know if you'll attend."}</p>
            <div class="attendance-actions">
              {#if confirmDecline}
                <button type="button" class="secondary" disabled={responding} onclick={() => (confirmDecline = false)}>Cancel</button>
                <button type="button" class="danger" disabled={responding || signingOut} onclick={() => void respondToOffer(false)}>Confirm decline</button>
              {:else}
                <button type="button" disabled={responding || signingOut} onclick={() => void respondToOffer(true)}>Confirm attendance</button>
                <button type="button" class="secondary" disabled={responding || signingOut} onclick={() => (confirmDecline = true)}>Decline offer</button>
              {/if}
            </div>
          {/if}
          {#if attendanceError}<p role="alert">{attendanceError}</p>{/if}
        {:else if application.attendance_status === "confirmed"}
          <p>You confirmed your attendance.</p>
        {:else if application.attendance_status === "declined"}
          <p>You declined your offer.</p>
        {:else if application.status === "accepted" && application.attendance_status}
          <p>Attendance: {application.attendance_status}.</p>
        {/if}
        {#if travel?.status === "denied" || travel?.status === "rejected"}
          <p>Your travel reimbursement request was denied.</p>
        {:else if travel?.status === "partial"}
          <p>Your travel reimbursement request was partially approved.</p>
          {#if travel.partial_message}<p>{travel.partial_message}</p>{/if}
        {:else if travel?.status === "approved" || travel?.status === "paid"}
          <p>Your travel reimbursement request was approved{travel.approved_amount && travel.currency
            ? ` for ${travel.approved_amount} ${travel.currency}`
            : ""}.</p>
        {/if}
        {#if status === "withdrawn"}
          <p>You withdrew this application.</p>
        {:else if decided}
          <p>This application has been decided and can no longer be edited.</p>
        {:else if status === "pending" && hackathon.settings.allow_application_edits === false}
          <p>This hackathon does not allow edits after submission.</p>
        {:else if application?.edits_locked}
          <p>This application can no longer be edited.</p>
        {:else if !editor?.editable}
          <p>The application deadline has passed.</p>
          {#if application?.status == null}
            <p>This draft was not submitted before the deadline.</p>
          {/if}
        {:else}
          <p>Applications close {date(hackathon.settings.application_deadline)}.</p>
        {/if}
        {#if !editor?.editable && application?.status != null}
          <p>Showing the answers you submitted.</p>
        {/if}
      </section>
    {/snippet}

    {#snippet intro()}
      <h1>Hacker application</h1>
      <p class="intro-copy">Complete your application to {hackathon.settings.name}.</p>
      {@render details()}
    {/snippet}

    {#snippet notices()}
      {#if editor?.notice}
        <p role="alert">
          {editor.notice}
          {#if editor.signedOut}
            <a href={loginUrl()} rel="external" onclick={() => (signingIn = true)}>Sign in</a>
          {/if}
        </p>
      {/if}
      {#if editor?.submitNotice}
        <p role="alert">{editor.submitNotice}</p>
      {/if}
      {#if editor?.info}
        <p role="status">{editor.info}</p>
      {/if}
      {#if unsubmittedChanges}
        <p>Your changes are saved as a draft. Submit again to update your application.</p>
      {/if}
      {#if uploadsInFlight > 0}
        <p role="status">Wait for uploads to finish before submitting.</p>
      {/if}
    {/snippet}

    {#if signingOut}
      <div class="sheet"><p role="status">Signing out...</p></div>
    {:else if withdrawing}
      <div class="sheet"><p role="status">Withdrawing your application...</p></div>
    {:else if receipt && application?.status === "pending"}
      <section class="sheet receipt" aria-labelledby="receipt-heading">
        <span class="receipt-icon" aria-hidden="true"></span>
        <h1 id="receipt-heading" tabindex="-1" bind:this={receiptHeading}>
          {receipt === "submitted" ? "Application submitted" : "Changes saved"}
        </h1>
        <p>
          {receipt === "submitted"
            ? `Thanks for applying to ${hackathon.settings.name}. Your application is under review.`
            : "Your submitted application has been updated."}
        </p>
        {#if editor.editable}<p>You can edit and resubmit before applications close.</p>{/if}
        {@render badge()}
        <button type="button" onclick={viewApplication}>
          {receipt === "submitted" ? "View application" : "Return to application"}
        </button>
      </section>
    {:else if editor.editable}
      <ApplicationSteps
        {startAtReview}
        stepKey={`terrier:step:${editor.slug}:${editor.session.user.id}`}
        form={hackathon.settings.application_schema}
        bind:answers={editor.answers}
        errors={shownErrors}
        {upload}
        {files}
        fileRules={hackathon.settings.file_fields}
        identity={editor.session.user}
        onsubmit={submitApplication}
        {intro}
        {badge}
        {notices}
      >
        {#snippet status()}
          <p role="status" class:saved={editor?.saveState === "saved"}>
            {#if editor?.saveState === "saving"}
              Saving...
            {:else if editor?.saveState === "unsaved"}
              Unsaved changes
            {:else if editor?.saveState === "failed"}
              Not saved.
              {#if !editor.signedOut}
                <button type="button" class="secondary" onclick={() => void editor?.persist(false)}>
                  Try again
                </button>
              {/if}
            {:else}
              All changes saved
            {/if}
          </p>
        {/snippet}
        {#snippet submit()}
          <button type="submit" disabled={submitting || editor?.signedOut || uploadsInFlight > 0 || (application?.status === "pending" && !unsubmittedChanges)}>
            {application?.status === "pending" ? "Submit changes" : "Submit application"}
          </button>
        {/snippet}
      </ApplicationSteps>
    {:else}
      <div class="sheet">
        <div class="page-head">
          <h1>Apply to {hackathon.settings.name}</h1>
          {@render badge()}
        </div>
        {@render details()}
        {@render notices()}
      </div>
      <FormRenderer
        form={hackathon.settings.application_schema}
        answers={lockedAnswers}
        readonly
        {files}
        requiredHint={false}
      />
    {/if}
  {/if}
  {#if settings?.bug_report_url || contactEmail}
    <nav class="support-links" aria-label="Application support">
      {#if contactEmail}
        <a href={`mailto:${encodeURIComponent(contactEmail).replace("%40", "@")}`}>Contact us</a>
      {/if}
      {#if contactEmail && settings?.bug_report_url}
        <span class="support-divider" aria-hidden="true"></span>
      {/if}
      {#if settings?.bug_report_url}
        <a href={settings.bug_report_url} target="_blank" rel="noopener noreferrer">Report a problem</a>
      {/if}
    </nav>
  {/if}
</ApplicantPage>

<style>
  .pill.rejected {
    background: color-mix(in srgb, var(--error) 12%, var(--surface));
    color: color-mix(in srgb, var(--error) 75%, var(--text));
  }

  .support-links {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 0.25rem 0.625rem;
    margin-top: 0.75rem;
  }

  .support-links a {
    display: inline-flex;
    align-items: center;
    min-height: 2.75rem;
    padding: 0 0.25rem;
    color: var(--text-muted);
    font-size: 0.875rem;
    text-decoration: underline;
    text-decoration-color: transparent;
    text-underline-offset: 0.2em;
  }

  .support-links a:hover,
  .support-links a:focus-visible {
    color: var(--text);
    text-decoration-color: currentColor;
  }

  .support-links a:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
    border-radius: 0.25rem;
  }

  .support-divider {
    width: 0.1875rem;
    height: 0.1875rem;
    border-radius: 50%;
    background: var(--text-muted);
  }

  .attendance-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  .account-actions {
    margin-bottom: 1rem;
    text-align: end;
  }

  .withdrawal {
    margin-bottom: 1rem;
  }

  .intro-copy {
    margin: .5rem 0 0;
    color: var(--text-muted);
  }

  .receipt {
    display: grid;
    justify-items: center;
    gap: .875rem;
    text-align: center;
  }

  .receipt h1:focus {
    outline: none;
  }

  .receipt p {
    max-width: 34ch;
    margin: 0;
    color: var(--text-muted);
  }

  .receipt-icon {
    display: grid;
    width: 3.25rem;
    height: 3.25rem;
    place-items: center;
    border: 2px solid currentColor;
    border-radius: 50%;
    color: var(--success);
  }

  .receipt-icon::before {
    width: 1.125rem;
    height: .625rem;
    border-bottom: 3px solid currentColor;
    border-left: 3px solid currentColor;
    content: "";
    transform: translateY(-2px) rotate(-45deg);
  }

  .receipt button {
    min-width: min(100%, 15rem);
    margin-top: .5rem;
  }

  .page-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
  }

  .status {
    margin-top: 0.5rem;
    color: var(--text-muted);
  }

  .status p:last-child {
    margin-bottom: 0;
  }

</style>

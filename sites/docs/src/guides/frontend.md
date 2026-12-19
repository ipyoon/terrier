# Frontend development

Enter `nix develop` from the repository root, then run these commands in `app`:

- `deno task dev` starts the development server.
- `deno task check` generates SvelteKit types and checks the app.
- `deno task lint` runs the frontend linter.
- `deno task build` builds the site into `dist`.
- `deno task preview` serves the production build locally.

Pages live in `src/routes`; the home page is `src/routes/+page.svelte`. Shared components and the API client live in `src/lib`.

The app uses SvelteKit's [static adapter](https://svelte.dev/docs/kit/adapter-static). The root layout enables prerendering, so pages are rendered at build time and served as static files by the existing deployment. Runtime data comes from the Rust API. Server routes and form actions that require a running SvelteKit server are not supported by this deployment.

The packaged Rust server serves the built frontend using `STATIC_DIR`, which the Nix package sets to the frontend output. An explicit override must point to a directory containing `index.html`; otherwise startup fails. For local runs without `STATIC_DIR`, the server uses `assets` when present and can run as an API alone when it is absent. The production frontend hostname must route `/api` to the same backend origin used by `APP_URL`; serving static files on a separate hostname alone does not provide the required session routing.

## Theming

Colors, fonts, corner radii, and shadows are CSS variables defined in `src/lib/themes/index.ts`. Use the variables, such as `var(--accent)` or `var(--text-muted)`, in component styles instead of color values, and add a variable to the theme when no existing one fits.

The style follows [scottylabs.org](https://scottylabs.org): black text on white, with thin lines instead of filled boxes. Keep the brand gradient for things that move or mark a place, such as the current tab, a focused input, or progress through a form.

The root layout applies the theme to every page and styles the shared controls:

- `button` is the main action. Add `class="secondary"` for an outlined button, `class="quiet"` for a minor action that reads as text, and `class="danger"` for a destructive one. `class="button"` makes a link look like the main button.
- Inputs are a line that the gradient fills on focus. Read-only inputs have a paler line and invalid ones (`aria-invalid="true"`) a red line.
- `class="status-label"` shows a status as a dot and words. Add `success`, `warning`, `rejected`, or `neutral` to set its color.

Page building blocks:

- `src/lib/applications/ApplicantPage.svelte` frames applicant-facing pages, so the organizer preview matches the apply page. Put content in blocks with `class="sheet"`. Form sections placed directly in the frame are separated by lines.
- `src/lib/applications/ApplicationSteps.svelte` shows an editable form one section at a time with a section list, **Back** and **Next**, and a review step that submits. The dog walks along the line at the top as the applicant moves through the form. Pass `wide` to the frame to fit its sidebar.
- `src/lib/components/art/Hero.svelte` opens a page with a large title. Set `art={false}` to leave out the dog, as rejected and withdrawn applications do.
- On organizer pages, `class="ledger"` on a `fieldset` or `section` puts its name on the left and its contents on the right. Add `three` for three columns.

Pages cross-fade with the browser's view transitions, and browsers without them switch directly. The root layout turns off CSS animations and transitions for people who ask their device for reduced motion. Animation that runs in JavaScript must check `prefersReducedMotion` from `svelte/motion` itself, as `src/lib/components/art/Bark.svelte` does.

## API integration

Use `src/lib/api/client.ts` for typed, same-origin API requests. Its types come from the Rust API through `src/lib/api/schema.d.ts`; regenerate them with `deno task generate-api` while the local API runs on port 3000. Do not edit the generated file or duplicate its response types.

Read `data` for successful responses and handle `error` for rejected requests. The client adds the `x-csrf-token` from `/api/auth/status` to every request that changes data; requests sent with `fetch` directly, such as multipart file uploads, must send it themselves. `loadSession` in `src/lib/auth.ts` returns the signed-in user and CSRF token, or `null`; `loginUrl` links to sign-in and returns to the current page.

## Route errors

`src/routes/+error.svelte` is the shared error page for SvelteKit routes. It uses Terrier's theme, adapts to narrow screens, and shows the status code, a heading, and a home link. Server errors also offer **Try again**.

When a route cannot load, use SvelteKit's `error(status, { message, detail })`. The page uses `message` as the heading and shows `detail` below it when supplied. Use a short heading and give the user a next step when one is available. Keep internal diagnostics out of both fields. Show errors users can fix in an open form next to the relevant inputs so they can keep editing.

## Application forms

`src/lib/forms/FormRenderer.svelte` renders a hackathon's [application form](hackathon-setup.md#application-form-format) from props alone, so the apply page and a setup preview share it:

```svelte
<FormRenderer form={settings.application_schema} bind:answers {errors} readonly={false} />
```

- `answers` is bound and keyed by field `id`. Sections show as headings, and the questions in a row sit side by side.
- `errors` maps field IDs to messages; strip the `data.` prefix from API `fields` keys.
- `upload` is optional. It receives the field and file and resolves to the attachment ID. Without it, file questions say that upload is not available, which suits a preview.
- `fileRules` is the hackathon's `settings.file_fields`, used to limit the file picker and show accepted types and size. `files` names and links attached files by ID.

The renderer makes no API calls. See [Authentication](authentication.md) for login and logout.

The [policy reference](../reference/policies.md) lists each policy's permissions and errors. The [route implementation guide](api-routes.md) covers API schemas, registration, and tests. Add domain-specific request examples and UI error behavior to `guides/<domain>.md`; keep shared client conventions on this page.

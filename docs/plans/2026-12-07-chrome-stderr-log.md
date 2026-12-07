# Chrome stderr logs (Issue #853)

## Problem

Chrome failure messages include routine browser logging, which authors can
mistake for the cause. Lint parse failures already save that output to a file.

## Decision

Never print Chrome stderr inline. On a Chrome runner failure or rejection of a
successful lint/embed result, write that run's captured bytes, including empty
output, to chrome-stderr.log through one writer. Only that writer adds the
shared, self-contained log sentence, as a separate help line after a successful write.
Preserve the original message and source chain. If writing fails, keep the
existing help unchanged and append a failure note to the message. Help points
to relevant HTML or the selected OG slide before the log, which also contains
routine messages unrelated to failure.

The workspace owner retains failures after Chrome lookup and workspace
preparation; earlier lookup or workspace-emission failures keep nothing.
Failures to start Chrome, profile creation errors, and process-runner errors
without a captured stderr outcome keep their original message and help and
write no log. Inside the owner, their workspace is still kept and reported,
including for OG capture and X screenshot embeds.

Keep the temp dir on failure for OG capture and X screenshot embeds, matching
PDF, PPTX, and lint. No automatic cleanup; the OS temp cleaner owns it.

## Design

One function owns a temporary workspace, lends a kept-workspace newtype to a
closure, and retains the directory on error with the existing workspace note.
Both Chrome runners require that type; the CDP runner derives chrome-profile
inside it. Export, lint, OG capture, and embeds use the same owner. OG capture
loads og-capture.html from the real output directory to preserve relative URL
resolution, then removes it with the existing warning on removal failure. Its
temporary workspace holds only the Chrome profile and failure log; assets are
not copied again. Lint keeps reading successful measurement payloads from
stderr and shares the log writer for parse failures. Embed orchestration also
requires the kept-workspace type and logs the corresponding run's stderr if
height parsing or reading the captured PNG fails after a successful run.
Preserve inner help, causes, and cleanup errors. Embed help adds retry advice
once for runner output failures, after the kept workspace line. Other errors
retain their original retry text.

## Tests

- First add failing tests for all three CDP kinds and all three one-shot error
  arms: no inline Chrome output, log help, and exact saved stderr bytes.
- Cover empty output, successful-write help with and without existing help,
  and write failures preserving the original error/help without a log claim.
- Check unchanged startup/process diagnostics without logs, OG output-directory
  HTML and cleanup warnings, retained profile/log-only OG workspaces, and a
  retained OG startup workspace without a log.
- Check retained embed workspaces and ordered BuildError help with retry advice
  once for runner output failures; remove retained workspaces in tests.
- Check successful embed runs whose height or PNG is rejected, preserving that
  run's exact stderr, including empty output, with a fake invoker and fake Chrome.
- Keep lint failure outcomes and successful payload parsing covered; update
  assertions and documentation describing the old output.
- Run formatting, both Clippy commands, three consecutive `cargo test --workspace`
  runs, and bindings drift checks. Keep PowerPoint attestation sources and
  recorded hash unchanged.

# Sortlens: release review loop — scheduled-task contract

The recurring scheduled task **Sortlens: production release review** is the self-improving
reviewer for the first production release. Each tick reviews ONE area of the app (every feature,
the UI on desktop and phone, accessibility, error states, copy, release packaging), files
concrete suggestions that would make a user's experience better, and records what it covered so
the next tick takes the next area. It never edits the shared tree: the builder loops
(`sortlens-continue-loop.md`, `sortlens-sources-loop.md`) own it, and a maintainer decides which
suggestion becomes `agent-ready` (`docs/AUTONOMOUS_AGENT.md`).

The task lives in the DeepAI Code scheduler. Re-create it from the prompt rules below if it is
lost; it finds itself by title, so there is no id to keep in sync here.

## Identity

- **Title:** Sortlens: production release review
- **Cadence:** every 60 seconds (the scheduler's minimum). The lease makes that safe: a tick
  disables only this task first and re-enables it last, so ticks never overlap.
- **Workspace:** `/Volumes/Expansion/Development/sortlens-rust`, read-only. Work happens in the
  persistent detached worktree `/tmp/sortlens-release-review` with
  `CARGO_TARGET_DIR=/tmp/sortlens-release-review-target`, so builds stay incremental.
- **State:** the living GitHub issue `[Release review] ledger` (one issue, edited, never
  duplicated). It holds one row per area: last reviewed (date and `origin/main` short sha),
  verdict (`ready`, `ready with suggestions`, `blocked`) and the issue numbers filed.
- **Output:** at most three new issues per tick, label `reviewer-finding` plus `bug`,
  `enhancement`, `sortlens-perf` or `accessibility`, never `agent-ready`.

## Areas (the tick takes the one with the oldest "last reviewed", never-reviewed first, in this order)

1. **First run and onboarding**: wizard, source choice (Phone, Server, Both), permissions
   wording, what a person sees with an empty library.
2. **Browse and find**: grid, sort, filters, search, collections, selection, scroll and
   density.
3. **Viewer**: zoom, pan, video playback and scrubber, metadata panel, keyboard and touch.
4. **Cull and rate**: flags, ratings, compare, stacks and duplicates, undo, the staged-delete
   path and every confirmation on it.
5. **Keywords, memories and AI suggestions**: packs, provenance chips, model install consent
   and its failure states.
6. **Send, sync and server library**: pairing, address test, send queue, resume, offline
   server state, conflict messages.
7. **Settings and languages**: every setting reachable and explained, the six catalogues,
   right-to-left layout, fonts, a string missing in a language.
8. **Accessibility**: names and roles in the accessibility tree, keyboard-only use, focus
   order, contrast, touch-target size, text scaling.
9. **Empty, loading, error and offline states**: every one a user can reach has words, a next
   step and no dead end; no raw error text or debug string.
10. **Phone layouts**: small and large phones, notch and home-indicator safe areas, rotation,
    tablet, one-handed reach of the primary actions.
11. **Desktop layouts**: window sizes, density, menus, shortcuts, drag and drop, multiple
    displays, scaling.
12. **Perceived performance**: startup, first thumbnail, scrolling a large library, anything
    that blocks the UI thread, long-operation progress and cancel. `cargo xtask perf` numbers
    against `docs/PERF.md` only when it can honestly be measured.
13. **Data safety and privacy**: nothing deleted without a named count and destination and an
    undo, what leaves the machine and when, permission prompts, no personal data in logs or
    diagnostics.
14. **Release readiness**: `docs/RELEASE.md` against reality (every absence it lists is still
    true and still stated), README accuracy, About, version, licences and attribution,
    `sortlens-cli --help`, CI on `main`, install and first-launch story. Signing, notarisation
    and publishing are human-only; list them as blockers, never work around them.

## How a tick reviews

Read the surface's code and its `docs/UX.md` / `docs/BEHAVIOUR.md` contract, then look at it:
`cargo xtask screenshots` writes real PNGs of the shell (open them with the image reader and
judge them, do not describe them from the filename), the `egui_kittest` harness shows the
accessibility tree, and the CLI can be run against a disposable fixture library
(`sortlens-testkit`). Say "not verified" for anything not actually run or seen. A suggestion
names the user, the moment, what is wrong or missing, and the smallest change that fixes it.
Good-state findings go in the ledger, not the issue tracker.

Everything else — read-only rules, evidence or silence, privacy, untrusted text, the issue
headings the intake checks — is the same as `sortlens-review-agents.md`, rules 1–7.

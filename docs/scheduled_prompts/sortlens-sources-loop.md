# Sortlens: sources loop (Phone and Server library) — scheduled-task contract

This file is the in-repo contract for the recurring scheduled task **Sortlens: sources loop**,
the coder for SL-J11: letting the phone app run its whole shell on either the phone's own
library or the owner's computer (the Sortlens server), chosen in onboarding and switchable
later. The task lives in the DeepAI Code scheduler. Reproduce the prompt body below into the
scheduler's `prompt` field whenever the task is re-created, and update the lease id here and in
the "Lease note" at the bottom of `CHECKPOINT.md`.

## Identity

- **Title:** Sortlens: sources loop (Phone and Server library)
- **Lease id (live):** `scheduled-task:command:mcp:89b52ea0-4672-4db6-815f-9067554f4943:schedule-task:restore-sortlens-sources-2026-12-04`
  (the task was re-created by the 2026-12-04 restore; the old `c7828bd8` id is stale)
- **Cadence:** every 60 seconds (the scheduler's minimum). The lease below is what makes that
  safe: a tick disables the task first and re-enables it last, so ticks never overlap.
- **Model:** DeepSeek V4.1 (DeepSeek Harness, `DeepSeek V4.1 Flash 1017`).
- **Workspace:** `/Volumes/Expansion/Development/sortlens-rust`.
- **Authoritative doc each tick:** the "Library sources (SL-J11)" section of
  `docs/MOBILE_PLAN.md` and the `SL-J11.x` rows of `docs/ROADMAP.md`. Phase 0 creates both.
- **Other loops:** `Sortlens: build the phone replacement` (SL-J10) and
  `Sortlens: continue the plan daily` also edit this tree. They have their own leases; this loop
  must not take, enable or disable theirs, and must not pick a slice another agent is editing.

## Product decisions (the owner's, 2026-12)

1. **Three modes:** `Phone`, `Server`, `Both`. Chosen in onboarding, changeable in Settings and,
   in Both, by a source chip. Both means both configured, one active at a time, each with its own
   identity and cache. A merged timeline is an optional late phase, never the default
   (`MOBILE_PLAN.md` decision 2: never silently merge identities).
2. **One shell, two data sources.** Filters, search, keywords, collections, cull, stats and the
   viewer must not know which source is active. Preferred design: a mirror catalog of the
   server, synced into its own data dir and reusing `Engine`; writes go to the server through the
   allow-list and `pending.rs`, reconciled by `rev` (`StaleRevision`). Phase 0 compares it with a
   UI-side data-provider trait and records the winner.
3. **Safety.** Remote cull is staged only. Deleting originals on the server needs its own scope,
   an in-app confirmation naming count and destination, an audit entry and an undo receipt.
   "Remove from phone after upload" keeps the SL-J05 per-file re-check.
4. **Network.** Pinned TLS on the LAN first, then the owner's VPN. Never expose or port-forward
   the plain-HTTP server; never claim secure access from anywhere.
5. **Cloud upload.** "Back up to my computer": content-hash dedupe, resumable, per-item
   progress, Wi-Fi-only option, keep-or-remove after upload. iOS background upload is a flagged
   follow-up, not a claim.

## Phases (dependency order; one bounded slice per tick)

- **0 Audit and design record.** Locate `Source`, `ServerSurface`, `RemoteBrowse`, the first-run
  wizard and the Settings sync section in `crates/ui/src/shell.rs`; read `apps/sortlens-server`
  for its endpoints; list what a mirror needs (snapshot or ops-since-seq, tags, collections,
  memories, "which hashes do you have?"). Write the "Library sources (SL-J11)" section in
  `docs/MOBILE_PLAN.md` and the `SL-J11.x` rows in `docs/ROADMAP.md`. No behaviour change.
- **1 Docs-first reconciliation.** Amend what the feature contradicts, with a dated note each:
  `README.md` ("No account, no cloud" becomes "no third-party cloud; optionally your own
  computer as the server"; the SL-J10 and "Optionally" paragraphs), `docs/PLAN.md` non-goals and
  locked decisions, `docs/MOBILE_PLAN.md` decision 2, the security-constraint paragraph and the
  M3/M8/M9 notes that say the phone has no remote library browser, `docs/ARCHITECTURE.md` §10,
  `docs/UX.md` (onboarding, source chip, offline-server state, upload screen),
  `docs/FEATURES.md`, `docs/BEHAVIOUR.md` (remote delete, conflicts, upload dedupe),
  `docs/CLI.md` if the server gains verbs, `docs/RELEASE.md`, `docs/USER_TESTING.md`, and
  `docs/scheduled_prompts/sortlens-continue-loop.md`. Gate: `cargo xtask docs`.
- **2 Source model and settings.** `LibrarySource { Phone, Server, Both }` and `ActiveSource`
  in `prefs.rs`; migrate old settings (paired with a token becomes Both, unpaired becomes Phone;
  never reset a pairing); per-source data dirs; a host `SourceManager` that swaps engines
  without writing the other (the `backup::reopen` pattern).
- **3 Onboarding and switcher.** First run: "Where are your photos?" with This phone / My
  computer / Both, "Set up later" falling back to Phone; connect flow (discover, confirm
  fingerprint, code, test, done); Settings → Library source; source chip with connection state.
  All strings through `tl!`/`fmt` with rows in all six catalogues; safe areas; one accessibility
  element per control; screenshots. Desktop layout must be unchanged.
- **4 Server read path.** Authenticated catalog sync endpoints and a read scope on the server;
  background mirror sync on the phone; lazy, byte-budgeted thumbnails and previews; offline reads
  from the last mirror with a "last synced" label.
- **5 Server write path.** Rate, flag, label, tag, collection through the allow-list and
  `pending.rs`, optimistic apply, reconcile on `StaleRevision`; staged cull syncing; server-side
  apply behind the new delete scope.
- **6 Cloud upload.** Dedupe check, resumable upload, options, "On server" badges.
- **7 Both-mode extras (optional, owner opt-in).** Copy or move between sources; optional
  merged timeline with a source badge, identity by content hash.
- **8 Connectivity hardening.** QR or deep link pairing payload (host, port, fingerprint,
  one-time code), reconnect and backoff states, revocation UI, VPN guide, plaintext refusal off
  loopback, Android Keystore parity or an honest note.
- **9 Verification and docs sweep.** Full gates, fresh toolchain and device probe, on-device or
  simulator walk recorded honestly, ROADMAP ticked, README status, CHECKPOINT entry, and a search
  for stale phrases ("no cloud", "phone does not yet expose a remote library").

## Prompt body (paste verbatim into the scheduler)

```
Sortlens sources loop. ONE tick of a 1-minute scheduler: ship one bounded, tested slice of
SL-J11 (the phone app runs its whole shell on either the Phone library or the Server library,
chosen in onboarding and switchable later), then end the turn. Contract and phase list:
docs/scheduled_prompts/sortlens-sources-loop.md. Read it first.

STEP 0, LEASE, before any other work: call list_scheduled_tasks, find the task titled
"Sortlens: sources loop (Phone and Server library)" (id
`scheduled-task:command:mcp:89b52ea0-4672-4db6-815f-9067554f4943:schedule-task:restore-sortlens-sources-2026-12-04`) and call
update_scheduled_task with {scheduledTaskId: that id, enabled: false} and nothing else. If the
disable fails, stop; do not work with the schedule armed. Never enable, disable or edit any
other scheduled task.

STEP 1, RESUME: `git fetch`; read `git status --short`, the last 3 commits, list_agents, the
last 2 entries of CHECKPOINT.md and the "Library sources (SL-J11)" section of
docs/MOBILE_PLAN.md. If that section does not exist, this tick is Phase 0 and writes it (plus
the SL-J11.x ROADMAP rows) from the contract file. Other agents and loops share the tree:
never reset, clean, overwrite, revert or force-push anyone's uncommitted work, and do not take
a slice whose files another agent is editing. If CI on main is red (one call:
`gh run list --workflow CI --limit 1 --json databaseId,conclusion,headSha`), fixing it is the
slice.

STEP 2, BUILD: take the first unchecked SL-J11 slice in phase order. Confirm real state by
reading the code before assuming anything is missing; most of the remote protocol (pairing,
pinned TLS, discovery, paging, thumbnails, previews, annotation writes, held edits, send queue)
already exists. Write a failing test first, implement, verify. No placeholders presented as
working. Do not build a web client. Keep `crates/ui` free of unsafe and non-test unwrap/panic;
keep `cargo xtask layers` green; every new string gets rows in all six catalogues.

STEP 3, VERIFY: inner loop `cargo clippy -p <crate> --all-targets -- -D warnings` and
`cargo test -p <crate> <filter>`; once before the commit `cargo xtask ci` and
`cargo xtask snapshot` (add `screenshots` for a UI change, `mobile` for a phone-facing crate).
Gates go through `cargo xtask`. Anything over about 2 minutes runs in the background; never
sleep through a build. Report gates that are unavailable or failed honestly.

STEP 4, DOCS (same commit as the slice): dated "Progress (YYYY-MM-DD)" note in the SL-J11
section of docs/MOBILE_PLAN.md with files, gates and next step; tick the SL-J11.x ROADMAP row;
fix any older doc the slice contradicts. Add a numbered CHECKPOINT.md entry only when this tick
owns a slice and the gates that prove it.

PRIVACY AND SECURITY: no Apple ID, Team ID, signing identity, certificate, provisioning profile,
UDID or serial, real photo library, real device data, token, key, fingerprint or personal
home path in any file or commit; write `~` and use disposable fixtures. Never expose or
port-forward the plain-HTTP server and never claim secure access from anywhere. Never ask for
secrets in chat; use request_secret.

STEP 5, COMMIT AND PUSH (mandatory, the last work of the tick): stage only the files this tick
produced (never `git add -A`), commit with a `feat:`, `fix:` or `ci:` subject naming the slice
and its failing-then-passing test, `git push` to origin, confirm exit 0 and `git log -1`. On a
non-fast-forward stop and report; never `--force`. If you produced nothing, commit nothing.

STEP LAST, RELEASE THE LEASE: after the work is pushed, call update_scheduled_task with
{scheduledTaskId: `scheduled-task:command:mcp:89b52ea0-4672-4db6-815f-9067554f4943:schedule-task:restore-sortlens-sources-2026-12-04`,
enabled: true} and nothing else and check the result has a nextRunAt in the future. Do this
even when the tick shipped nothing or hit a blocker. Leave it disabled only when you cannot
leave a clean tree this tick owns (or after two consecutive ticks that shipped nothing, or when
every SL-J11 phase is done); write the exact reason into CHECKPOINT.md's "Next" and your reply.
A tick that dies before this step leaves the loop off until the owner re-enables it.

Reply in one sentence: the slice, the commit, and whether the lease was released.
```

## When this contract changes

1. Update this file in the same commit that justifies the change.
2. Re-apply the prompt body to the scheduler (`update_scheduled_task`); the live prompt wins
   until it is re-applied.
3. Update the "Lease note" at the bottom of `CHECKPOINT.md` if the id, title or re-enable rule
   moved.

## Cross-references

- `docs/MOBILE_PLAN.md` — the "Library sources (SL-J11)" section this loop keeps current.
- `docs/ROADMAP.md` — the `SL-J11.x` rows this loop ticks.
- `docs/scheduled_prompts/sortlens-continue-loop.md` — the SL-J10 phone loop (separate lease).

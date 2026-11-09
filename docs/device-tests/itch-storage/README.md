# Device test: saves in the itch.io embed (track G, M14)

**Status: prepared, not run.** It needs the owner's iPhone 15 (and the Galaxy S24). Decided Nov 9
(`DECISIONS.md`, "Track G, M1 UI, M14 save slots, M16 loading ..."): "a device test of storage in
the itch.io embed comes first, then export/import and `persist()`". Nothing about the results is
assumed here; the owner's answers decide what comes next.

The page (`index.html` beside this file) writes a visit log to localStorage under the engine's own
key prefix (`agentic-save:`, as `LocalStorageBackend` does), reports whether it found an earlier
one, and shows `navigator.storage.persisted()` and `estimate()`. It never calls `persist()`.

## Steps

1. Zip `index.html` alone and upload it to a new, restricted itch.io HTML project ("This file will
   be played in the browser"), embedded in the page.
2. On the iPhone 15 in Safari, open the project's page and run the game in the embed. Note the
   output (a screenshot is enough). The first run should say "NO earlier save found".
3. Press **Save 100 KB**, then reload the page and run it again: does it say "FOUND"?
4. Close Safari, reopen it, and run it again.
5. The next day, run it again.
6. Upload the same zip again as a new build (itch.io replaces the upload), then run it again.
7. Repeat steps 2 to 6 on the Galaxy S24 in Chrome.
8. Optionally, add the itch.io page to the iPhone's Home Screen and repeat.

## What to record

For each step and phone: "FOUND" or "NO earlier save found", the visit count, the "In an iframe" and
"Origin" lines, `persisted()`, and any error line. Record the outcome in `DECISIONS.md` with the
date; export/import and `persist()` are built after it.

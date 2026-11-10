---
name: no-background-shells
description: "Never start commands as background shells (run_in_background); run every command in the foreground (owner, 2026-11-09)"
metadata:
  node_type: memory
  type: feedback
  originSessionId: 57f54b00-6c8e-4c24-9885-7d4fcdbf3eba
  modified: 2026-11-09T19:40:10.414Z
---

Never run a command as a background shell. Every command runs in the foreground, where it finishes or times out within the call.

**Why:** on 2026-11-09 the owner said "never run as a shell", and on asking, chose "No background shells". Background runs (browser and GPU test runs) had repeatedly been stopped for low memory and left work hanging.

**How to apply:** don't use run_in_background on Bash or PowerShell. A command that would run past the tool's 10-minute limit gets split into foreground pieces, or I ask the owner how to proceed. Test runs need the owner's say-so anyway ([[tests-only-when-told]]).

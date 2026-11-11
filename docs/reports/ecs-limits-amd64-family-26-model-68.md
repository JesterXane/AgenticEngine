# ECS limits report: AMD64 Family 26 Model 68 Stepping 0, AuthenticAMD

Run 2026-11-10. Rules (`DECISIONS.md`, "ECS Phase 7, scale and platform proof"): a limit is the first size where time per entity grows more than 2x over the size below, or where a realistic scene passes 16.7 ms a frame or the ECS's own share passes 0.5 ms. Each cause is measured by hand; until then it reads "cause not found".

## native

| Scenario | First size | Why | Cause |
| --- | --- | --- | --- |
| iterate | 1000000 | time per entity 2.67x the 100000 size's | cause not found |
| fragmented | 100000 | time per entity 4.51x the 10000 size's | cause not found |
| village | 100000 | a frame takes 23.0 ms, past 16.7 | cause not found |
| particles, churn | 100000 | the ECS's share is 0.69 ms, past 0.5 | cause not found |
| particles, pooled | 1000000 | the ECS's share is 4.54 ms, past 0.5 | cause not found |

42 points read.

## web-threaded

Not run.

## web-single

Not run.

## steam-deck

Not run: unverified until a Deck runs it (`benches/ecs-compare/DECK.md`).

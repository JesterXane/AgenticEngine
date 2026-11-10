# Recorded ComfyUI replies

These files are real replies from ComfyUI, kept byte for byte, so the code that reads them (`engine_agent::comfy`) is tested against what the program sends and not against a guess.

- **Recorded:** Nov 10, 2026, on the dev box (RTX 5070 Ti), from ComfyUI v0.44.0, the Windows portable build, listening on `127.0.0.1:8188`.
- **How:** `record.ps1` in this folder. It starts the server if it isn't running, sends the requests below, and stops the server again if it started it. Run it with `-Root <the portable folder> -Out <a folder>`.
- **No model was used.** The job is a blank 64 by 64 image into a save node, so no run of a real model, and no failed run, is recorded here.

| File | Request | Reply |
| --- | --- | --- |
| `system_stats.json` | `GET /system_stats` | 200 |
| `object_info.EmptyImage.json`, `object_info.SaveImage.json` | `GET /object_info/<class>` | 200 |
| `workflow.blank.api.json` | (the job sent, in API format) | |
| `prompt.ok.json` | `POST /prompt` with `{"prompt": <the job>}` | 200 |
| `history.done.json` | `GET /history/<prompt_id>` after the job | 200 |
| `history.unknown-id.json` | `GET /history/<an id that was never queued>` | 200, `{}` |
| `view.png` | `GET /view?filename=agentic_fixture_00001_.png&subfolder=&type=output` | 200, `image/png` |
| `prompt.unknown-class.json` | `POST /prompt`, a node class that doesn't exist | 400 |
| `prompt.missing-input.json` | `POST /prompt`, the save node without `images` | 400 |
| `prompt.bad-value.json` | `POST /prompt`, `width` as the text `wide` | 400 |
| `prompt.no-prompt.json` | `POST /prompt` with `{}` | 400 |
| `prompt.not-json.txt` | `POST /prompt` with a body that isn't JSON | 500, `text/plain` |

What the recording showed, beyond the shapes:

- The first `GET /history/<id>`, sent straight after the job was queued, already held the finished entry. The job took 12 ms, so this doesn't show whether an entry can appear before a job ends.
- `GET /view` for a file that doesn't exist answered 404 with an empty body.
- `view.png` is 8-bit RGB with one text chunk, `prompt`. It has no `workflow` chunk.

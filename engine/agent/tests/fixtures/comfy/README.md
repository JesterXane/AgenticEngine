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
| `object_info.KSampler.json` | `GET /object_info/KSampler` | 200 |
| `upload.ok.json`, `upload.again.json` | `POST /upload/image`, `view.png` as the form field `image`, named `agentic_fixture_upload.png`, sent twice | 200 both times |
| `workflow.load.api.json` | (the second job sent: load the uploaded image, save it) | |
| `prompt.load.json`, `history.load.json` | `POST /prompt` with that job, then `GET /history/<prompt_id>` | 200 |
| `view.loaded.png` | `GET /view` for that job's file | 200, `image/png` |
| `prompt.missing-image.json` | `POST /prompt`, a load node naming an image that was never uploaded | 400 |

The second group (from `object_info.KSampler.json` down) was recorded in a second run of the script the same day. The script's other files came out the same in both runs, except `system_stats.json`, whose free-memory numbers differ; the first run's is kept.

What the recording showed, beyond the shapes:

- The first `GET /history/<id>`, sent straight after the job was queued, already held the finished entry. The job took 12 ms, so this doesn't show whether an entry can appear before a job ends.
- `GET /view` for a file that doesn't exist answered 404 with an empty body.
- `view.png` is 8-bit RGB with one text chunk, `prompt`. It has no `workflow` chunk.
- The built-in sampler's `seed` is an `INT` from 0 to 18446744073709551615, the largest 64-bit unsigned number.
- An upload answers the name to load the image by, with `type` `input`. The same name sent twice came back as the same name both times.
- An image saved after being loaded isn't the uploaded file byte for byte (390 bytes against 317): ComfyUI writes a new PNG.
- A job naming an image that isn't there is refused at `POST /prompt`, not later.

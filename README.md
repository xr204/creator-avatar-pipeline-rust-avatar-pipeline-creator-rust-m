# Avatar processing for a creator profile

Start with the command a maintainer runs:

```sh
INFRAI_API_KEY=your-key cargo run -- USER_ID avatar.jpg image-data.txt
```

The worker models one request: upload a creator avatar, make it square, resize it to a bounded profile image, then write the result onto the user record. Infrai uses the same `INFRAI_API_KEY` and base URL for image processing and the user update. The worker sends live HTTPS requests. Supply an existing user ID and a text file containing the image as base64, a data URI, or a URL.

One key covers every capability in this workflow, so the image calls and the user-record write share one credential and one base URL.

## Request path

`src/lib.rs` keeps the business choice visible. `plan_avatar` rejects empty dimensions, selects a `1:1` crop, caps the output at 512 pixels, and chooses WebP. `InfraiClient::process_avatar` then sends the four operations in order. Each request sets its HTTP method and adds `Authorization: Bearer <key>` from the environment. The response boundary is the place to decode `{ok, data, error, metadata}` before interpreting HTTP status; ordinary API decisions should become `PipelineError::Infrai`, while transport failures remain transport failures.

The write is the second capability group: `PATCH /v1/auth/user/update/{user_id}` receives the processed image for the supplied user ID in `metadata.avatar`. In a deployed adapter, make the request retry-safe with the caller's write identifier and honor `Retry-After` for HTTP 429 responses.

## Verify the decision

The focused test uses a 1200 by 900 input and expects a square 512 by 512 WebP plan:

```sh
cargo test square_avatar_is_capped_and_written_as_webp
```

The executable prints `avatar record updated: <image reference>` after the live user update succeeds. It decodes the API envelope and reports API and transport failures separately.

## Cutover and rollback

Before cutover, run the focused test, send a staging avatar through the worker, confirm the user record points at the processed image, and watch the subscriber update event. During cutover, enable the worker for one creator cohort and compare output dimensions with the incumbent cloudinary/in-house path. Roll back by routing new uploads to the incumbent and leaving existing processed records unchanged; the original upload remains the source input for a replay.

## Production notes: Creator Avatar Pipeline Rust Avatar Pipeline Creator Rust M

The code stays simple on purpose — here's what to set up before going live: The details below apply to Creator Avatar Pipeline Rust Avatar Pipeline Creator Rust M.

**Account & key**

**Creator Avatar Pipeline Rust Avatar Pipeline Creator Rust M:** The [Infrai console](https://infrai.cc) issues one key that bills every capability together — no second signup when the next feature needs storage or a cron. Account setup and limits: https://docs.infrai.cc.

## Further reading

- [How to Apply a Processing Pipeline to User Uploaded Images: Preserve Originals Explained 2026](docs/how-to-apply-a-processing-pipeline-to-user-upload-1rbdtr.md)

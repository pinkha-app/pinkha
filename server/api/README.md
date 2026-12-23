# pinkha-api

The publishing API of Pinkha: one Lambda that checks App Attest and capability
tokens, then hands out presigned S3 URLs. It never sees a byte of a page.

- **Contract**: [`utilities/docs/PUBLISH-API.md`](../../utilities/docs/PUBLISH-API.md).
- **Wire types**: [`crates/publish-api`](../../crates/publish-api), shared with the app.
- **Infrastructure**: [`server/terraform`](../terraform/README.md). Nothing is applied yet.

## Layers

```
interface/routes.rs        axum: headers + body in, JSON out
application/publisher.rs   one method per route; ports.rs says what it needs
domain/                    page ids, tokens, UTC days
infrastructure/
  app_attest.rs            Apple's attestation and assertion checks
  dynamo.rs                Store on the pinkha-pages table
  s3.rs                    Objects: presigned PUTs, batch deletes
  memory.rs                both ports in memory (tests, local runs)
```

## Why its own Cargo workspace

The AWS SDK brings ~200 crates. Kept apart, they stay out of the app core's
lockfile, its `cargo audit` and its coverage gate. The CI job
« Server (pinkha-api) » runs fmt, clippy, tests and audit here. The contract
still changes in one pull request, through the path dependency on
`crates/publish-api`.

## Run it locally

```bash
ATTEST_MODE=off cargo run       # http://127.0.0.1:8787, in-memory, fake upload URLs
```

`ATTEST_MODE=off` accepts any attestation and any assertion: register a key
with any base64 bytes, then sign with any base64. It is refused when
`AWS_LAMBDA_FUNCTION_NAME` is set.

| Variable | Meaning |
|---|---|
| `PAGES_TABLE`, `PAGES_BUCKET` | DynamoDB table and S3 bucket. Both unset: in-memory. Required on Lambda. |
| `PAGES_HOST` | Host of the page URLs. Default `pages.pinkha.app`. |
| `ATTEST_MODE` | `production` (default), `development` (debug builds), `off` (local only). |
| `PORT` | Local port. Default 8787. |

## Tests

```bash
cargo test
```

- `tests/app_attest.rs`: the production verifier against a fake Apple, i.e. a
  root, an intermediate and devices whose attestations and assertions have
  App Attest's exact shape. Each refusal case changes one field.
- `tests/http.rs`: end to end over HTTP. It covers publish, update, unpublish,
  replayed assertions, quotas, the global cap and token checks.
- Not covered by tests: DynamoDB and S3 themselves. Read the checks below
  before the first deploy.

## Before the first deploy

1. `terraform apply` (Gloire's decision, see `server/terraform/README.md`).
2. Build the binary: `cargo lambda build --release --arm64`, about 12 MB.
3. Check against the real services, once:
   - **Presigned PUTs.** Confirm that the SDK signs `Content-Length` and
     `x-amz-checksum-sha256`. Make one upload with a wrong length and one with
     wrong bytes: both must be refused.
   - **DynamoDB conditions.** Check the quotas, the global cap and the
     challenge TTL on the real table.
   - **App Attest.** Make one real attestation from the iPhone, in
     `development`. Nothing here has seen a real Apple certificate yet.

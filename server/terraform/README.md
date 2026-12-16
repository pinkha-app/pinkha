# Pinkha server infrastructure

Phase 5 of [`utilities/docs/PINKHA-CLOUD.md`](../../utilities/docs/PINKHA-CLOUD.md):
publishing a leaf as a web page. **Nothing here has been applied yet.**

```
app ── POST /pages ──► API Gateway (throttled) ──► Lambda pinkha-api ──► DynamoDB pinkha-pages
 │                                                     │ presigned PUT
 └──────────── page HTML + images ─────────────────────▼
                                              S3 pinkha-pages-<account>  (private)
                                                     ▲ OAC (GetObject only)
reader ── https://pages.pinkha.app/<id> ──► CloudFront (no JS, CSP, 5-min cache)
```

| File | What it holds |
|---|---|
| `main.tf` | providers (eu-west-3, plus us-east-1 for CloudFront's certificate), `Project = pinkha` tag |
| `pages.tf` | bucket, CloudFront distribution, security headers, `pages.` certificate |
| `api.tf` | publishing API: Lambda, HTTP API with throttle, token table, `api.` certificate |
| `budget.tf` | cost-allocation tag and the monthly alert, filtered on Pinkha |
| `outputs.tf` | DNS records to add at Cloudflare |
| `bootstrap/` | the state bucket and lock table, applied once |
| `iam/pinkha-deploy.json` | proposed rights for the deploy identity |

## Decisions this follows (2026-12-16)

- **The AWS account is shared with ONT.** Every resource is tagged
  `Project = pinkha`, and the budget counts that tag only.
- **No extra domain**: pages are served on `pages.pinkha.app`. The compensations
  are in `pages.tf`: the HTML has no JavaScript and the CSP forbids any; nothing
  sets a cookie on `.pinkha.app`.
- **Worst-case bill**:
  - the pages: CloudFront's flat-rate *Free* plan ($0/month, no overage
    charges; pricing page read 2026-12-16);
  - the API: bounded by its throttle (`api_rate_limit`, 2 requests per second
    across all users).
- **Budget alert at 5 USD/month.**

## Before the first apply

1. **Rights.** The `pinkha-app` identity cannot create S3 buckets, DynamoDB
   tables, certificates or budgets today. `iam/pinkha-deploy.json` lists what
   this configuration needs, scoped to `pinkha-*` names where AWS allows it.
   Its group `pinkha-deployers` also holds `IAMFullAccess`, which lets it
   grant itself anything. Replacing that with the proposed policy narrows it.
   **Gloire's decision.**
2. **State**: `cd bootstrap && terraform init && terraform apply`, then put the
   `backend_hcl` output into `../backend.hcl`.
3. `cp terraform.tfvars.example terraform.tfvars`, set `alert_email`.
4. `terraform init -backend-config=backend.hcl && terraform plan`.
5. After the apply, add the `pages_dns` records at Cloudflare (**DNS only, grey
   cloud**). The certificate validation waits up to 20 minutes for them.
6. **Switch the distribution to the flat-rate Free plan.** Not verified: whether
   the AWS provider can do it, and what happens past the plan's limits
   (throttling or refusal). Check before relying on it.

The server code is [`server/api`](../api/README.md), its own Cargo workspace.
The API contract (routes, token, App Attest, limits) is
[`utilities/docs/PUBLISH-API.md`](../../utilities/docs/PUBLISH-API.md), its types
the `crates/publish-api` crate.

The API (`api.tf`) stays empty until `api_zip` points at a build of the server
crate. Code updates go through `cargo lambda deploy`, never through Terraform.

`notion-proxy` stays where it is (us-east-1): its `execute-api` address is
compiled into the published 1.0 app.

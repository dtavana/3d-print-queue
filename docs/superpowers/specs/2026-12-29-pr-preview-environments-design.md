# Ephemeral PR Preview Environments for PrintQueue

**Date:** 2026-12-29
**Status:** Approved
**Scope:** `dtavana/3d-print-queue`, `dtavana/homelab`, and `dtavana/haki`

---

## 1. Intent & Why

When `issue-teamwork` opens a Pull Request on `dtavana/3d-print-queue`, Stage 3 Visual QA attaches static Playwright screenshots captured against mocked `/api/**` routes. Static PNGs verify layout, but reviewers cannot click through the live app, test drag-and-drop, upload a `.3mf`, or verify backend migrations and frontend changes together before merging.

This design adds automatic, isolated, internal live PR preview environments at `https://prints-pr-<num>.internal.dtavana.dev` that update automatically on new commits, wait for health + PR comment before marking an `issue-teamwork` PR ready for review, and tear down automatically when the PR is merged or closed.

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- Automatically build and push preview container images (`pr-<num>-<short-sha>` and `pr-<num>`) for same-repo PRs on `dtavana/3d-print-queue`.
- Deploy an isolated preview pod (`printqueue` + `postgres:16-alpine` native sidecar) per open eligible PR in `printqueue-previews-system`.
- Route internally via `Gateway/internal` at single-label hostname `prints-pr-<num>.internal.dtavana.dev` (validates against `*.internal.dtavana.dev`).
- Post and update a single PR comment containing `<!-- agent:issue-teamwork:preview -->` with the live URL and deployed commit SHA.
- In `issue-teamwork`, open PRs as `--draft`, wait for CI + preview pod Ready + HTTP `200` on `/api/health` + preview comment before calling `gh pr ready` and switching the issue label to `in-review`.
- Automatically garbage-collect preview resources when PRs are merged or closed (never prematurely evicting an in-flight draft PR whose preview is already deployed).
- Enforce isolation from production Postgres, Garage S3, and real Bambu Lab printer MQTT connections.

### Non-Goals
- Public internet exposure via Pangolin (internal LAN/VPN only).
- Scale-to-zero waking via KEDA or Agent Substrate.
- Persisting preview data across pod restarts, new commits, or PR close.
- Running previews for external fork PRs.
- Upgrading k3s or installing Agent Substrate (tracked separately in `dtavana/homelab#216` for `dtavana/3d-print-queue#4`).

### Anti-Goals
- Touching production database, Garage S3 bucket, or LAN Bambu Lab printers (`192.168.0.0/24`).
- Triggering `issue-teamwork` PR review-feedback loops from preview status comments.
- Failing RFC 6125 single-label wildcard TLS validation with multi-label subdomains (e.g., `pr-39.prints.internal.dtavana.dev`).
- Leaving orphaned preview Deployments, Services, or HTTPRoutes after PR close/merge.
- Building or deploying untrusted code from fork PRs.

---

## 3. Verified Constraints

- **Cluster:** 3-node HA k3s (`k3s-node-1..3`, `v1.33.4+k3s1`, Ubuntu 24.04.3 LTS, ~28 GiB free RAM).
- **DNS & TLS:** Pi-hole resolves `address=/internal.dtavana.dev/192.168.0.30`; `Gateway/internal` in `nginx-gateway-system` terminates `*.internal.dtavana.dev` with `allowedRoutes.namespaces.from: All`.
- **PrintQueue runtime:** Requires PostgreSQL (`DATABASE_URL`), runs `sqlx::migrate!("./migrations")` on startup, falls back to local disk `DATA_DIR` when `S3_BUCKET` is unset, and only opens MQTT connections for printers configured in the `printers` table.
- **Devpod:** Runs in `devpod-system` with `kubectl`, `gh`, `KUBECONFIG=/etc/devpod/kubeconfig`, `ServiceAccount: devpod-admin`, and `supervisord`. `issue-teamwork.sh`'s `is_agent_body` filter ignores any comment containing `<!-- agent:issue-teamwork`.

---

## 4. Approaches Considered

1. **Agent Substrate (`ate.dev`)** *(Deferred to `3d-print-queue#4` / `homelab#216`)* — Great fit for untrusted AI CAD/slicing sessions, but requires k3s `v1.36+` (cluster is `v1.33.4`), adds a heavy always-on control plane + warm worker pool, and needs a SPIFFE mTLS shim for browser routing.
2. **KEDA + KEDA HTTP Add-on (Scale-to-Zero)** *(Deferred)* — Always-on KEDA control plane (~150–200 MiB RAM) roughly equals 1–2 idle preview pods while adding 3–5s cold starts, resetting ephemeral Postgres data on every idle scale-down, and adding an extra proxy hop in front of SSE.
3. **Always-On Tiny Preview Pods with Auto-Cleanup** *(Selected)* — ~80–120 MiB RAM and ~0% CPU per idle preview, 0s cold start, preserves test data during review, zero new cluster operators, and automatic teardown on close/merge.

---

## 5. Architecture Across Repositories

### `dtavana/3d-print-queue`
- **`.github/workflows/ci.yml` (`preview-image` job):** On same-repo `pull_request` events (including draft PRs so `issue-teamwork` builds before marking ready), `needs: [frontend, backend]`, builds and pushes `ghcr.io/dtavana/3d-print-queue:pr-<num>-<short-sha>` and `:pr-<num>` using the GHA buildx cache.

### `dtavana/homelab`
- **`apps/base/printqueue-previews/` & `apps/homelab/printqueue-previews/`:** Flux-managed `Namespace/printqueue-previews-system`, `ResourceQuota` (`pods: 10`, `requests: 2 CPU / 2Gi`, `limits: 6 CPU / 6Gi`), and `NetworkPolicy` (ingress TCP `8080` from `nginx-gateway-system` and `devpod-system`; egress DNS + public internet only, blocking cluster CIDRs and `192.168.0.0/16`).
- **`infrastructure/homelab/monitoring/alertmanager-discord-config.yaml`:** Exclude `namespace="printqueue-previews-system"` from Discord alert routing.
- **`images/devpod/pr-previews.sh` + `images/devpod/test-pr-previews.sh`:** Deterministic Bash reconciler running as a standalone `supervisord` program (`[program:pr-previews]`, 5-minute poll, sticky/FIFO cap of `8` active previews) and supporting `--once --pr <num> --wait` for immediate health-checked deploys. Deploys `Deployment/pr-<num>` (`postgres:16-alpine` native sidecar + `printqueue`), `Service/pr-<num>`, and `HTTPRoute/pr-<num>`, upserts the single `<!-- agent:issue-teamwork:preview -->` PR comment once `/api/health` returns `200`, and garbage-collects closed/merged PRs.
- **`images/devpod/{Dockerfile,entrypoint.sh,VERSION}` & `apps/homelab/devpod/values.yaml`:** Package reconciler as `/usr/local/bin/devpod-pr-previews`, configure env vars, and bump devpod image tag.

### `dtavana/haki`
- **`skills/issue-teamwork/SKILL.md`:** Stage 5 opens PRs with `--draft`, watches CI, runs `/usr/local/bin/devpod-pr-previews --once --pr <pr-num> --wait` (when present and enabled), then runs `gh pr ready` and swaps `in-progress` → `in-review`.
- **`skills/issue-teamwork/pr-feedback-prompt.md`:** Step 4 refreshes and waits on the preview pod + comment after CI goes green before posting the final `addressed-through` summary comment.

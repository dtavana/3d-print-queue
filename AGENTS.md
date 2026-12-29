# Agent Instructions & Contribution Guidelines

This repository hosts **PrintQueue**, a personal, self-hosted 3D print queue and idea-capture web application for Bambu Lab printers (starting with P2S). All autonomous agents and contributors must follow the architecture principles, quality gates, visual verification standards, and Jujutsu (`jj`) PR workflow below.

---

## 1. Architecture & Product Principles

- **Stack:**
  - **Backend (`backend/`):** Rust (`Axum 0.8`, `sqlx` PostgreSQL/CloudNativePG, `object_store` S3/Garage `BlobStore` with local disk fallback, `rumqttc 0.25` TLS local MQTT).
  - **Frontend (`frontend/`):** React 19, TypeScript, Vite 8, Tailwind CSS v4, `shadcn/ui`-style Radix primitives, `@dnd-kit`, PWA with `/share` Web Share Target.
  - **Extension Seam:** `print_items.external_session_id` / `external_session_provider` and `backend/src/prototype_hooks.rs` preserve a clean hook for future Antigravity / Agent Substrate CAD prototyping sessions.
- **Keep Bambu Cloud & Handy Active:** Connect over read-only local TLS MQTT (port `8883`) and hand off sliced/unsliced files via signed `bambustudio://open?file=...` links. **Do not** require LAN-Only Mode or Developer Mode.
- **Progressive Disclosure UX:** Keep the primary status bar and queue board calm and scannable at a glance. Tuck detailed telemetry, sensors, and secondary controls into popovers, dialogs, or expandable sections.
- **Protected Branch Policy:** Direct pushes to `main` are prohibited. All changes go through a Pull Request with green CI checks.

---

## 2. Pre-PR Local Quality Gates

Run both backend and frontend checks locally before pushing or opening a PR:

### Backend (`backend/`)
```bash
export PATH="$HOME/.cargo/bin:$PATH"
cd backend
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

### Frontend (`frontend/` — requires Node 22+)
```bash
export PATH="/home/dev/.nvm/versions/node/v22.24.0/bin:$PATH"
cd frontend
npm run lint
npm run format:check
npm run typecheck
npm run test
npm run build
```

---

## 3. PR Visual Verification Standard (Screenshots)

**Mandatory for every PR that touches UI (`frontend/**`)**: include rendered screenshots demonstrating the changes directly in the PR description so reviewers can verify visual behavior without checking out the branch.

1. **Capture locally against Vite preview/dev server** using a headless browser (e.g., `playwright-core` + Chromium) with mocked `/api/**` and SSE responses.
   - Always use **fake placeholder printer data** (e.g., serial `01P00A000000001`, IP `192.168.1.50`) — never real credentials or network addresses.
   - Capture the exact interactive state the PR introduces (open modal, active tab, expanded hints, popover, error state, etc.).
2. **Visually inspect every PNG** before uploading to verify clean layout, readable contrast, no clipping, and no blank renders.
3. **Publish screenshots to the orphan `pr-assets` branch** (keeps `main` binary-free):
   - Always use a **clean, empty temporary `jj` workspace** rooted at `root()` so local ignored directories (`backend/target/`, `frontend/node_modules/`) are never snapshotted:
     ```bash
     jj --no-pager workspace add --name pr-assets-ws -r pr-assets@origin /tmp/pr-assets-ws
     mkdir -p /tmp/pr-assets-ws/pr-<num>
     cp /path/to/*.png /tmp/pr-assets-ws/pr-<num>/
     cd /tmp/pr-assets-ws
     jj --no-pager describe -m "chore(assets): add UI screenshots for PR #<num>"
     jj --no-pager bookmark set pr-assets -r @
     jj --no-pager git push --bookmark pr-assets
     cd -
     jj --no-pager workspace forget pr-assets-ws
     rm -rf /tmp/pr-assets-ws
     ```
4. **Embed in the PR description** under a `## Screenshots` heading using raw GitHub URLs:
   ```markdown
   ## Screenshots

   ### <Short caption>
   ![<Short caption>](https://github.com/dtavana/3d-print-queue/blob/pr-assets/pr-<num>/<file>.png?raw=true)
   ```

---

## 4. Security & Credential Hygiene

- **Never commit, log, echo, or screenshot** real Bambu LAN Access Codes, serial numbers, LAN IPs, `DATABASE_URL`, S3 keys, or `SIGNING_SECRET`.
- Printer `access_code` values are **write-only** (never returned by API responses).
- Keep external URL scraping SSRF-safe (block loopback, link-local, and RFC1918/private ranges).
- Serve public Studio handoff downloads exclusively through expiring HMAC-SHA256-signed `/api/public/files/*` URLs.

---

## 5. Jujutsu (`jj`) & Pull Request Workflow

This repository uses **Jujutsu (`jj`)** colocated with Git. Always pass `--no-pager` immediately after `jj`.

1. **Start from latest `main@origin`:**
   ```bash
   jj --no-pager git fetch
   jj --no-pager new main@origin -m "<type>(<scope>): <concise summary>"
   ```
2. **Run local quality gates** (Section 2) and inspect your diff:
   ```bash
   jj --no-pager diff --stat
   ```
3. **Create and push a dedicated bookmark:**
   ```bash
   jj --no-pager bookmark create <bookmark-name> -r @
   jj --no-pager git push --bookmark <bookmark-name>
   ```
4. **Open the PR with an explicit `--head`:**
   ```bash
   gh pr create --head <bookmark-name> --title "<title>" --body "<body>"
   ```
   *(On this devpod, invoke `/usr/local/bin/gh` explicitly. If `gh pr edit` fails on deprecated `projectCards` GraphQL fields, use `gh api --method PATCH repos/dtavana/3d-print-queue/pulls/<num>`.)*
5. **Attach UI screenshots** (Section 3) for any frontend-visible change.
6. **Monitor CI checks and report the PR URL:**
   ```bash
   gh pr checks --watch
   ```

---

## 6. Autonomous Issue-to-PR Workflow

Autonomous agents follow the reusable `issue-teamwork` skill in `dtavana/haki` (`skills/issue-teamwork/SKILL.md`), executed continuously by the supervised `issue-teamwork` service (`devpod-issue-teamwork`) on the devpod using four GitHub labels:

| Label | Meaning |
| :--- | :--- |
| `agent-ready` | Issue is scoped and ready for autonomous agent pickup |
| `in-progress` | Agent has claimed the issue and is actively implementing it |
| `needs-clarification` | Agent posted open questions or blockers on the issue; re-add `agent-ready` once answered |
| `in-review` | Linked PR is open and awaiting human review |

### Tiered Multi-Subagent Pipeline

1. **Triage & Architect (`pro`, read-only):** Reads the issue, comments, and codebase; either writes numbered questions (triggering `agent-ready` → `needs-clarification`) or produces an Implementation Brief with exact contracts, tests, and required UI screenshot states.
2. **Implementer (`flash`, isolated workspace from `main@origin`):** Implements strictly from the brief, adds tests, and runs all applicable Section 2 quality gates.
3. **Visual QA / Screenshotter (`flash`, when `frontend/**` changes):** Captures mocked Playwright PNGs using placeholder data only for every UI state in the brief.
4. **Verifier & Red-Teamer (`pro`, read-only):** Adversarially reviews the diff, security/edge cases, test integrity, and every captured PNG. Returns `PASS` or numbered blocking defects.
5. **Fix Loop & Shipper (`flash` r1–r2 → `pro` r3):** Fixes defects and re-verifies (max 3 rounds; otherwise posts blocker + swaps to `needs-clarification`). On `PASS`, uploads PNGs to `pr-assets`, pushes `issue-<num>-<slug>`, opens a PR with `Closes #<num>`, watches CI, and swaps `in-progress` → `in-review`.

### Rules

- **Concurrency:** Work on at most **2** issues in parallel. Skip any issue that already has an open linked PR or `in-progress` label.
- **Isolation:** Start every issue in its own isolated workspace rooted at `main@origin` so concurrent agents never collide or disturb the primary working copy.
- **Branch & PR linking:** Push a dedicated bookmark named `issue-<num>-<slug>` and include `Closes #<num>` in the PR description so GitHub links the PR to the issue and closes it on merge. Include ``Conversation: `conversation://<id>` `` in PR footers and issue comments.
- **Clarification protocol:** When an issue is ambiguous or missing product/API decisions, comment concise numbered questions on the GitHub issue with ``Conversation: `conversation://<id>` ``, swap `agent-ready` → `needs-clarification`, and stop work on that issue until answered.
- **Verification:** Run all applicable quality gates (Section 2) and attach `pr-assets` screenshots (Section 3) for any `frontend/**` changes before marking the issue `in-review`.

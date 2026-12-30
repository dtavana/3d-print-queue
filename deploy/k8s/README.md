# Deploying PrintQueue on k3s (FluxCD + `homelab-postgres` + Shared Garage S3)

This matches the `~/src/homelab` GitOps conventions (see `~/src/homelab/.agents/rules.md`):
- **Container image:** Built & pushed by [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml) to `ghcr.io/dtavana/3d-print-queue:latest` (plus `sha-<commit>` tags), matching the `personal-website` pattern.
- **Shared Garage S3 (`infrastructure/`):** [`garage.yaml`](garage.yaml) lives in dedicated namespace **`garage-system`** on Longhorn PVCs (covered by your existing `daily-backup` recurring job).
- **Database (`apps/base/postgres/`):** [`cnpg-database.yaml`](cnpg-database.yaml) adds the `printqueue` database on your existing CloudNativePG cluster **`homelab-postgres`** (PostgreSQL 18) in `postgres-system`.
- **App (`apps/`):** [`namespace.yaml`](namespace.yaml), [`deployment.yaml`](deployment.yaml), and [`service.yaml`](service.yaml) deploy a stateless `RollingUpdate` pod in **`printqueue-system`**.

## Mapping into `~/src/homelab`
| Source in this repo | Destination in `~/src/homelab` |
| --- | --- |
| `deploy/k8s/garage.yaml` | `infrastructure/base/garage/` (+ `garage-secrets.sops.yaml` in `infrastructure/homelab/garage/` and entry in `infrastructure/homelab/kustomization.yaml`) |
| `deploy/k8s/cnpg-database.yaml` | `apps/base/postgres/` (plus `printqueue` role in `apps/base/postgres/cluster.yaml` under `spec.managed.roles`) |
| `deploy/k8s/{namespace,deployment,service}.yaml` | `apps/base/printqueue/` (+ `printqueue-secrets.sops.yaml` in `apps/homelab/printqueue/` and entry in `apps/homelab/kustomization.yaml`) |

## SOPS Secrets (encrypted with `~/src/homelab/.sops.yaml`)
- **`garage-secrets.sops.yaml`** (`garage-system`):
  - `GARAGE_RPC_SECRET`: `$(openssl rand -hex 32)`
- **`printqueue-secrets.sops.yaml`** (`printqueue-system`):
  - `DATABASE_URL`: `postgres://printqueue:<password>@homelab-postgres-rw.postgres-system.svc.cluster.local:5432/printqueue`
  - `SIGNING_SECRET`: `$(openssl rand -hex 32)` (signs 15-minute `bambustudio://` / `bambustudioopen://` URLs)
  - `S3_ACCESS_KEY_ID` & `S3_SECRET_ACCESS_KEY`: generated in the one-time Garage bootstrap below

## One-Time Garage Bootstrap
Once `garage-0` is running in `garage-system`:
```bash
# 1. Inspect node ID
kubectl exec -n garage-system garage-0 -- /garage status

# 2. Assign layout and apply (replace <NODE_ID>)
kubectl exec -n garage-system garage-0 -- /garage layout assign -z dc1 -c 10G <NODE_ID>
kubectl exec -n garage-system garage-0 -- /garage layout apply --version 1

# 3. Create bucket & access key for PrintQueue
kubectl exec -n garage-system garage-0 -- /garage bucket create printqueue
kubectl exec -n garage-system garage-0 -- /garage key create printqueue-app
kubectl exec -n garage-system garage-0 -- /garage bucket allow --read --write --owner printqueue --key printqueue-app
```

## Pangolin / Newt Routing
- Route your domain to `http://printqueue.printqueue-system.svc.cluster.local:8080`.
- **Required bypass rules:** Bypass proxy authentication for **`/api/public/files/*/*`** in Pangolin (its `Path` matcher is segment-based; use `/api/public/files/*` for prefix-based proxies) — required for **Open in Bambu Studio**, which hands off `bambustudioopen://<encoded_url>&name=<filename>` on macOS and `bambustudio://open?file=<encoded_url>&name=<filename>` on Windows/Linux (the Linux AppImage registers both) — and **`/api/public/uploads/*/*`** (or `/api/public/uploads/*` for prefix-based proxies) for MCP signed file uploads. Bambu Studio and upload clients run without browser session cookies, so without the bypass rule the proxy rejects requests with `HTTP 401 Unauthorized`. Both endpoints enforce expiring 15-minute HMAC-SHA256 signatures.
  Verify the bypass rule is active before testing in Bambu Studio:
  ```bash
  # Expect HTTP 403 ("invalid or expired download signature") from PrintQueue,
  # NOT HTTP 401 or a 302 login redirect from the auth proxy.
  curl -i "https://prints.example.com/api/public/files/test/test.3mf?exp=0&sig=bad"
  ```
- Ensure the pod can reach your P2S LAN IP on TCP port `8883` (keep Bambu Cloud / Handy enabled — LAN-only mode is not required).

## Optional Retention & Archive Environment Variables
- `ARCHIVE_AFTER_DAYS`: Days after completion before `done` items are automatically archived (`30` by default; `0`, `false`, or `none` disables).
- `PRUNE_BLOBS_AFTER_DAYS`: Days after archiving before attached `.3mf`/`.stl`/`.step` and thumbnail blobs are pruned from storage while preserving item metadata and `print_history` (disabled by default; `0`, `false`, or `none` disables).
- `RETENTION_SWEEP_INTERVAL_SECS`: Background retention sweep interval in seconds (`3600` by default, minimum `60`).

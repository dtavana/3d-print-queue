# Stage 1: Build React + Vite frontend
FROM node:26-slim AS frontend-builder
WORKDIR /app/frontend
COPY frontend/package*.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

# Stage 2: Build Rust Axum backend
FROM rust:1-slim-bookworm AS backend-builder
WORKDIR /app/backend
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config libssl-dev ca-certificates && rm -rf /var/lib/apt/lists/*
COPY backend/Cargo.toml backend/Cargo.lock* ./
# Pre-build dependencies in a cached layer (rebuilt only when Cargo.toml or Cargo.lock change)
RUN mkdir -p src && echo 'fn main() {}' > src/main.rs \
    && cargo build --release \
    && rm -rf src target/release/printqueue-backend target/release/deps/printqueue_backend*
COPY backend/migrations ./migrations
COPY backend/src ./src
RUN touch src/main.rs && cargo build --release

# Stage 3: Minimal runtime image
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /app

COPY --from=backend-builder /app/backend/target/release/printqueue-backend /app/printqueue-backend
COPY --from=frontend-builder /app/frontend/dist /app/frontend/dist

ENV PORT=8080 \
    FRONTEND_DIR=/app/frontend/dist \
    RUST_LOG=info,printqueue_backend=debug

USER 65532:65532
EXPOSE 8080

CMD ["/app/printqueue-backend"]

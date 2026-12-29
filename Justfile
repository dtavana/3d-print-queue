set shell := ["bash", "-euo", "pipefail", "-c"]

export PATH := env("HOME") + "/.cargo/bin:" + env("HOME") + "/.nvm/versions/node/v22.24.0/bin:" + env("PATH")

default:
    @just --list

dev-backend:
    cd backend && cargo run

dev-frontend:
    cd frontend && npm run dev

dev:
    @echo "Run 'just dev-backend' and 'just dev-frontend' in separate terminals"

build-frontend:
    cd frontend && npm run build

build-backend:
    cd backend && cargo build --release

build: build-frontend build-backend

test-backend:
    cd backend && cargo test

test-frontend:
    cd frontend && npm run test

test: test-backend test-frontend

fmt-backend:
    cd backend && cargo fmt --all

fmt-frontend:
    cd frontend && npm run format

fmt: fmt-backend fmt-frontend

lint-backend:
    cd backend && cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings

lint-frontend:
    cd frontend && npm run lint && npm run format:check && npm run typecheck

lint: lint-backend lint-frontend

check: lint test build

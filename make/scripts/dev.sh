#!/usr/bin/env bash
# Starts the API server and the frontend together for local development, and
# tears both down on Ctrl-C. Invoked from the repo root by `make dev`.
set -uo pipefail

API_PORT="${API_PORT:-4459}"
API_ENDPOINT="${API_ENDPOINT:-http://localhost:${API_PORT}}"
FRONTEND_DIR="${FRONTEND_DIR:-frontend}"
# Relative to server/, where cargo runs. Your own (gitignored) example/dev config if you have one, else the example.
if [ -z "${CONFIG:-}" ]; then
    if [ -f example/dev/lighthouse-dev-config.toml ]; then
        CONFIG=../example/dev/lighthouse-dev-config.toml
    else
        CONFIG=../example/lighthouse-dev-config.toml
    fi
fi
# The server's log level (env_logger syntax, e.g. "info" or "lighthouse=trace,info").
RUST_LOG="${RUST_LOG:-trace}"

pids=()
cleanup() {
    echo ""
    echo "Stopping dev environment..."
    for pid in "${pids[@]}"; do
        kill "$pid" 2>/dev/null || true
    done
}
trap cleanup EXIT INT TERM

echo "Starting API server on port ${API_PORT} (config ${CONFIG}, RUST_LOG=${RUST_LOG})..."
( cd server && LIGHTHOUSE_ADDRESS="0.0.0.0:${API_PORT}" RUST_LOG="${RUST_LOG}" cargo run -- config="${CONFIG}" ) &
pids+=("$!")

echo "Starting frontend (API endpoint: ${API_ENDPOINT})..."
( cd "${FRONTEND_DIR}" && NEXT_PUBLIC_api_endpoint="${API_ENDPOINT}" npm run dev ) &
pids+=("$!")

# Block until either process exits, then stop the other (via the trap). Otherwise a server that fails to start
# leaves the frontend running, and its API calls fail in the browser as CORS errors. (Polled because macOS's bash 3.2
# has no `wait -n`.)
while true; do
    for pid in "${pids[@]}"; do
        if ! kill -0 "$pid" 2>/dev/null; then
            echo ""
            echo "A dev process exited (see its output above)."
            exit 1
        fi
    done
    sleep 1
done

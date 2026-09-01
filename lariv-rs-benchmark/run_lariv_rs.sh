#!/bin/bash
# Run Lariv RS benchmark server on port 8128
echo "Starting Lariv RS benchmark server on port 8128..."

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

export RUST_LOG="${RUST_LOG:-warn}"

createdb -h /run/postgresql -U postgres lariv_benchmark 2>/dev/null || true

cargo run --release -- migrate
exec cargo run --release -- serve

#!/bin/bash
# Run Lariv Go benchmark server on port 8123
echo "Starting Lariv Go benchmark server on port 8123..."

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

createdb -h /run/postgresql -U postgres lariv_benchmark 2>/dev/null || true

exec go run . serve

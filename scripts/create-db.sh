#!/usr/bin/env bash
#
# scripts/create-db.sh
#
# Creates the PostgreSQL database from DATABASE_URL in .env.
# Idempotent: skips if the database already exists.
#
# Usage:
#   ./scripts/create-db.sh          # reads .env in project root
#   DATABASE_URL=postgres://user:pass@host:5432/mydb ./scripts/create-db.sh

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(dirname "$SCRIPT_DIR")"

# Load .env if DATABASE_URL is not already set
if [[ -z "${DATABASE_URL:-}" ]]; then
  ENV_FILE="$PROJECT_ROOT/.env"
  if [[ -f "$ENV_FILE" ]]; then
    # shellcheck disable=SC1090
    source <(grep -E '^DATABASE_URL=' "$ENV_FILE")
  fi
fi

if [[ -z "${DATABASE_URL:-}" ]]; then
  echo "ERROR: DATABASE_URL is not set."
  echo "Set it in .env or pass it as an environment variable."
  exit 1
fi

# Parse DATABASE_URL
# Format: postgres://[user[:password]@]host[:port]/dbname[?params]
PROTO="${DATABASE_URL%%://*}"
REMAINDER="${DATABASE_URL#*://}"

# Strip query params
REMAINDER="${REMAINDER%%\?*}"

# Extract dbname (after last /)
DB_NAME="${REMAINDER##*/}"
HOST_PART="${REMAINDER%/*}"

# Extract user:password@host:port
if [[ "$HOST_PART" == *"@"* ]]; then
  USER_PASS="${HOST_PART%%@*}"
  HOST_PORT="${HOST_PART#*@}"
else
  USER_PASS=""
  HOST_PORT="$HOST_PART"
fi

# Extract host and port
if [[ "$HOST_PORT" == *":"* ]]; then
  PG_HOST="${HOST_PORT%%:*}"
  PG_PORT="${HOST_PORT##*:}"
else
  PG_HOST="$HOST_PORT"
  PG_PORT="5432"
fi

# Extract user and password
if [[ -n "$USER_PASS" ]]; then
  if [[ "$USER_PASS" == *":"* ]]; then
    PG_USER="${USER_PASS%%:*}"
    PG_PASS="${USER_PASS#*:}"
  else
    PG_USER="$USER_PASS"
    PG_PASS=""
  fi
else
  PG_USER="${USER:-$(whoami)}"
  PG_PASS=""
fi

echo "Database: $DB_NAME"
echo "Host:     $PG_HOST:$PG_PORT"
echo "User:     $PG_USER"
echo ""

# Build psql connection args (connect to 'postgres' maintenance DB)
PSQL_ARGS=(-h "$PG_HOST" -p "$PG_PORT" -U "$PG_USER")

# Export password if provided
if [[ -n "$PG_PASS" ]]; then
  export PGPASSWORD="$PG_PASS"
fi

# Check if database exists
DB_EXISTS=$(psql "${PSQL_ARGS[@]}" -d postgres -tAc \
  "SELECT 1 FROM pg_database WHERE datname = '$DB_NAME';" 2>/dev/null || true)

if [[ "$DB_EXISTS" == "1" ]]; then
  echo "Database '$DB_NAME' already exists. Skipping creation."
else
  echo "Creating database '$DB_NAME'..."
  psql "${PSQL_ARGS[@]}" -d postgres -c "CREATE DATABASE \"$DB_NAME\";"
  echo "Database '$DB_NAME' created."
fi

echo ""
echo "Done. Run the backend to apply migrations automatically:"
echo "  cargo run"

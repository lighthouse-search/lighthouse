#!/usr/bin/env bash
# Create a low-privilege OpenSearch user with read/write access to one index pattern.
#
# Environment variables:
#   OS_USERNAME        user to create (required)
#   OS_ADMIN_USER      admin username (default: admin)
#   OS_URL             cluster URL (default: https://localhost:9200)
#   INDEX_PATTERN      indices the user may access (default: lighthouse-*)
#   CURL_OPTS          extra curl options, e.g. "--cacert root-ca.pem"
#
# Both passwords (new user and admin) are always prompted for, never read from
# the environment, so they don't end up in shell history.
#
# Usage:
#   OS_USERNAME=lighthouse_writer ./create-opensearch-user.sh
#
# Requires bash, jq and curl 7.76+.
set -euo pipefail

: "${OS_USERNAME:?Set OS_USERNAME to the name of the user to create}"
OS_URL="${OS_URL:-https://localhost:9200}"
OS_ADMIN_USER="${OS_ADMIN_USER:-admin}"
INDEX_PATTERN="${INDEX_PATTERN:-lighthouse-*}"
ROLE_NAME="${OS_USERNAME}_rw"

command -v jq >/dev/null || { echo "jq is required" >&2; exit 1; }

# The username goes into the URL path, so keep it to safe characters
if [[ ! "$OS_USERNAME" =~ ^[A-Za-z0-9._-]+$ ]]; then
  echo "OS_USERNAME may only contain letters, digits, '.', '_' and '-'" >&2
  exit 1
fi

# Always prompt for the new user's password, so it never lands in shell history
read -rsp "Password for new user $OS_USERNAME: " NEW_PASSWORD; echo
read -rsp "Confirm password: " NEW_PASSWORD_CONFIRM; echo
if [[ -z "$NEW_PASSWORD" || "$NEW_PASSWORD" != "$NEW_PASSWORD_CONFIRM" ]]; then
  echo "Passwords are empty or do not match" >&2
  exit 1
fi
unset NEW_PASSWORD_CONFIRM

read -rsp "Password for admin user $OS_ADMIN_USER: " ADMIN_PASSWORD; echo
if [[ -z "$ADMIN_PASSWORD" ]]; then
  echo "Admin password is empty" >&2
  exit 1
fi

# Built with shell builtins so neither password shows up in the process list
AUTH_HEADER="Authorization: Basic $(printf '%s:%s' "$OS_ADMIN_USER" "$ADMIN_PASSWORD" | base64 | tr -d '\n')"

# PUT the JSON body on stdin to a Security plugin API path
security_put() {
  local path="$1"
  echo "PUT $path"
  # shellcheck disable=SC2086  # CURL_OPTS is intentionally word-split
  curl --silent --show-error --fail-with-body ${CURL_OPTS:-} \
    -X PUT "$OS_URL/_plugins/_security/api/$path" \
    -H @<(printf '%s\n' "$AUTH_HEADER") \
    -H 'Content-Type: application/json' \
    --data-binary @-
  echo
}

# 1. Role: read/write documents in INDEX_PATTERN only
jq -n --arg pattern "$INDEX_PATTERN" '{
  cluster_permissions: ["cluster_composite_ops"],
  index_permissions: [{
    index_patterns: [$pattern],
    allowed_actions: ["crud"]
  }]
}' | security_put "roles/$ROLE_NAME"

# 2. User (password passed to jq only, which escapes it safely)
NEW_PASSWORD="$NEW_PASSWORD" jq -n '{password: env.NEW_PASSWORD}' | security_put "internalusers/$OS_USERNAME"

# 3. Map the user to the role
jq -n --arg user "$OS_USERNAME" '{users: [$user]}' | security_put "rolesmapping/$ROLE_NAME"

echo "Created $OS_USERNAME with read/write access to $INDEX_PATTERN"
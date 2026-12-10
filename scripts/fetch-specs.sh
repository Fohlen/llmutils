#!/usr/bin/env bash
set -euo pipefail

# Download pinned, versioned upstream OpenAPI specs into ./specs/ (gitignored).
# Usage: ./scripts/fetch-specs.sh [--force]

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${ROOT_DIR}/specs"
FORCE=0

if [[ "${1:-}" == "--force" ]]; then
  FORCE=1
elif [[ -n "${1:-}" ]]; then
  echo "Usage: $0 [--force]" >&2
  exit 2
fi

# Pinned upstream commits (verified 2026-12-10)
OPENAI_REF="05379f5cbe83431fea1321e587f3e37b40ca9d2d"
OPENAI_URL="https://raw.githubusercontent.com/openai/openai-openapi/${OPENAI_REF}/openapi.yaml"

ANTHROPIC_REF="40cee51a705d03e98f78a5f831c6f0581b3ab71e"
ANTHROPIC_URL="https://raw.githubusercontent.com/laszukdawid/anthropic-openapi-spec/${ANTHROPIC_REF}/hosted_spec.yaml"

TYPESAFE_JEV_URL="https://api.typesafe.ai/openapi.json"

mkdir -p "${OUT_DIR}"

fetch_spec() {
  local name="$1"
  local url="$2"
  local dest="${OUT_DIR}/${name}"

  if [[ -f "${dest}" && "${FORCE}" -eq 0 ]]; then
    echo "skip: ${dest} already exists (use --force to re-download)"
    return 0
  fi

  local tmp="${dest}.tmp"
  echo "fetch: ${name}"
  curl -fsSL "${url}" -o "${tmp}"
  mv "${tmp}" "${dest}"
}

fetch_spec "openai-openapi.yaml" "${OPENAI_URL}"
fetch_spec "anthropic-openapi.yaml" "${ANTHROPIC_URL}"
fetch_spec "typesafe-jev-openapi.json" "${TYPESAFE_JEV_URL}"

{
  echo "# Downloaded OpenAPI specs"
  echo "openai-openapi.yaml ${OPENAI_URL}"
  echo "anthropic-openapi.yaml ${ANTHROPIC_URL}"
  echo "typesafe-jev-openapi.json ${TYPESAFE_JEV_URL}"
} > "${OUT_DIR}/MANIFEST.txt"

echo "done: specs written to ${OUT_DIR}"

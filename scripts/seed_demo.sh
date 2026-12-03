#!/usr/bin/env bash
# Seed demo data (categories, products, tables) against a running server.
# Usage: ./scripts/seed_demo.sh [server_url] [username] [password]
#   e.g. ./scripts/seed_demo.sh http://localhost:8080 owner ChangeMe.2024
set -euo pipefail

SERVER="${1:-http://localhost:8080}"
USERNAME="${2:-owner}"
PASSWORD="${3:-ChangeMe.2024}"

json_field() { python3 -c "import sys,json;print(json.load(sys.stdin)['data']['$1'])"; }

echo "Logging in as ${USERNAME} (first run bootstraps this device)…"
LOGIN=$(curl -sf -X POST "${SERVER}/api/v1/auth/login" \
  -H 'Content-Type: application/json' \
  -d "{\"username\":\"${USERNAME}\",\"password\":\"${PASSWORD}\"}")
TOKEN=$(echo "$LOGIN" | python3 -c "import sys,json;print(json.load(sys.stdin)['data']['access_token'])")
H="Authorization: Bearer $TOKEN"
CT='Content-Type: application/json'

post() { curl -sf -X POST "$@" ; }

echo "Creating categories…"
CAT_DRINKS=$(echo "$(post "${SERVER}/api/v1/categories" -H "$H" -H "$CT" -d '{"name":"المشروبات","sort_order":1}')" | json_field id)
CAT_MAIN=$(echo "$(post "${SERVER}/api/v1/categories" -H "$H" -H "$CT" -d '{"name":"الأطباق الرئيسية","sort_order":2}')" | json_field id)

echo "Creating products…"
post "${SERVER}/api/v1/products" -H "$H" -H "$CT" -d "{\"category_id\":\"${CAT_DRINKS}\",\"sku\":\"TEA\",\"name\":\"شاي أخضر\",\"price\":\"12.50\"}" >/dev/null
post "${SERVER}/api/v1/products" -H "$H" -H "$CT" -d "{\"category_id\":\"${CAT_DRINKS}\",\"sku\":\"COF\",\"name\":\"قهوة عربية\",\"price\":\"18.00\"}" >/dev/null
post "${SERVER}/api/v1/products" -H "$H" -H "$CT" -d "{\"category_id\":\"${CAT_MAIN}\",\"sku\":\"BRG\",\"name\":\"برجر لحم\",\"price\":\"45.00\"}" >/dev/null
post "${SERVER}/api/v1/products" -H "$H" -H "$CT" -d "{\"category_id\":\"${CAT_MAIN}\",\"sku\":\"PIZ\",\"name\":\"بيتزا مارغريتا\",\"price\":\"38.00\"}" >/dev/null

echo "Creating tables…"
SEC=$(echo "$(post "${SERVER}/api/v1/table-sections" -H "$H" -H "$CT" -d '{"name":"الصالة الرئيسية"}')" | json_field id)
for i in 1 2 3 4 5 6; do
  post "${SERVER}/api/v1/tables" -H "$H" -H "$CT" -d "{\"name\":\"طاولة $i\",\"seats\":4,\"section_id\":\"${SEC}\"}" >/dev/null
done

echo "✓ Demo data seeded (4 products, 2 categories, 6 tables)."

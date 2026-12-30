#!/usr/bin/env bash
set -euo pipefail

BASE="https://localhost"
EMAIL="smoke@example.com"
PASS="VeryStrongPassword@1234"

PAYLOAD="hello world"
SIZE=$(printf "%s" "$PAYLOAD" | wc -c)
HASH=$(printf "%s" "$PAYLOAD" | sha256sum | awk '{print $1}')

echo "registration"
curl -sfk -X POST "$BASE/users/register" \
  -H "Content-Type: application/json" \
  -d "{\"email\":\"$EMAIL\",\"password\":\"$PASS\"}" >/dev/null

echo "login"
TOKEN=$(curl -sfk -X POST "$BASE/users/login" \
  -H "Content-Type: application/json" \
  -d "{\"email\":\"$EMAIL\",\"password\":\"$PASS\"}" | jq -r '.access_token')
AUTH="Authorization: Bearer $TOKEN"

echo "upload start"
UPLOAD_ID=$(curl -sfk -X POST "$BASE/upload/start" \
  -H "$AUTH" -H "Content-Type: application/json" \
  -d "{\"filename\":\"hello.txt\",\"filesize\":$SIZE,\"filehash\":\"$HASH\"}" | jq -r '.upload_id')

echo "upload chunk"
printf "%s" "$PAYLOAD" | curl -sfk -X POST "$BASE/upload/$UPLOAD_ID/add" \
  -H "$AUTH" \
  -H "Content-Type: application/octet-stream" \
  -H "content-digest: $HASH" \
  -H "x-chunk-offset: 0" \
  --data-binary @- >/dev/null

echo "upload finish"
curl -sfk -X POST "$BASE/upload/$UPLOAD_ID/finish" -H "$AUTH" >/dev/null

echo "search"
FILE_ID=$(curl -sfk -X POST "$BASE/search/" -H "$AUTH" | jq -r '.[0].id')

echo "download & verify"
GOT=$(curl -sfk -X POST "$BASE/download/$FILE_ID" -H "$AUTH")
test "$GOT" = "$PAYLOAD"
echo "   downloaded: '$GOT'"

echo "delete & verify gone"
curl -sfk -X POST "$BASE/delete/$FILE_ID" -H "$AUTH" >/dev/null
COUNT=$(curl -sfk -X POST "$BASE/search/" -H "$AUTH" | jq 'length')
test "$COUNT" = "0"

echo "SMOKE TEST PASSED"

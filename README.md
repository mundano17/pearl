# Pearl

<!--toc:start-->

- [Pearl](#pearl)
  - [Features](#features)
  - [How it works](#how-it-works)
    - [1. Authentication and Authorization](#1-authentication-and-authorization)
    - [2. Upload Lifecycle](#2-upload-lifecycle)
    - [3. Download and Delete](#3-download-and-delete)
    - [4. Search](#4-search)
    - [5. Network](#5-network)
  - [Requirements](#requirements)
  - [Configuration](#configuration)
  - [Deployment](#deployment)
  - [API](#api)
    - [Authentication](#authentication)
      - [Register](#register)
      - [Login](#login)
      - [Rotate tokens](#rotate-tokens)
    - [Upload](#upload)
      - [Start an upload](#start-an-upload)
      - [Upload a chunk](#upload-a-chunk)
      - [Finish an upload](#finish-an-upload)
      - [Cancel an upload](#cancel-an-upload)
    - [Search](#search)
    - [Download](#download)
    - [Delete](#delete)
  - [Usage example](#usage-example)
  - [Running locally without Docker](#running-locally-without-docker)
  - [Tests](#tests)
  - [Current limitations](#current-limitations)

<!--toc:end-->

Pearl is a single-server secure storage service with secure uploads and downloads over HTTPS written in Rust.
It supports account registration, JWT authentication, chunked encrypted uploads,
per-user file search, downloads, and deletion.

Pearl encrypts uploaded file chunks at rest with ChaCha20-Poly1305. The Docker
Compose deployment puts Caddy in front of the API for HTTPS. PostgreSQL stores
accounts, upload metadata, file metadata, and refresh-token hashes.

## Features

- User registration and login
- Access and refresh JWTs
- Chunked, parallel uploads with idempotent retries
- Chunk and complete-file SHA-256 integrity checks
- Per-file encrypted storage with per-upload salts
- Per-user file listing and pagination
- Authenticated downloads with original filename metadata
- Reference-counted storage deduplication
- Concurrent download/delete coordination

## How it works

Pearl is built around an **Axum** HTTP API, **PostgreSQL** for metadata, and filesystem storage for encrypted file chunks. **Caddy** sits in front of the API as a reverse proxy and handles TLS termination.

### 1. Authentication and Authorization

Users register and log in to receive JWTs. All operations except registration, login, and `rotate` require the `access_token` in the `Authorization` header. Refresh tokens are used to obtain new access tokens.

### 2. Upload Lifecycle

1. **Start:** `/upload/start` returns an upload ID and creates a salt for the upload.
2. **Add chunks:** Chunks are sent to `/upload/{upload_id}/add`. For each chunk, the server:
   - validates the chunk details and verifies its integrity
   - derives a per-upload encryption key from the salt and `INITIAL_MASTER_KEY`
   - encrypts the chunk and stores it in `data/tmp/{upload_id}`
3. **Finish:** `/upload/{upload_id}/finish` verifies the integrity of the entire file, moves the chunks into `data/finished` only when ref_count=1, and adds two records:
   - a **metadata record** for the directory storing the chunks
   - a **file record** pointing to that metadata

Each metadata record is uniquely identified by its ID, and also by `(user_id, file_hash)`.

### 3. Download and Delete

- **Concurrency:** In-memory `RwLock`s coordinate concurrent downloads and deletions.
- **Download:** Files are streamed with their original filename and content length.
- **Delete:** Deletion is reference-counted, so chunks are removed only when no references remain. A background service, fed by an unbounded channel, acquires the write lock and then deletes the chunk directory.

### 4. Search

Despite its name, search currently lists all files owned by the user. It supports pagination through `limit` and `offset`.

### 5. Network

Caddy terminates TLS and forwards requests to the Pearl API. The default configuration targets local development on `localhost`, but it can be configured for public deployment with a valid domain.

## Requirements

- Docker Engine with the Compose plugin
- An available domain or hostname for Caddy
- Strong random values for `JWT_SECRET_KEY` and `INITIAL_MASTER_KEY`

## Configuration

Copy the example environment file and set all required values:

```bash
cp .env.example .env
```

Notes:

- `POSTGRES_*` values configure the PostgreSQL container.
- `DATABASE_URL` is read by Pearl and must point to the PostgreSQL Compose
  service, for example
  `postgres://pearl:change-me@postgres:5432/pearl`.
- `JWT_SECRET_KEY` signs and verifies JWTs.
- `INITIAL_MASTER_KEY` is used as the HKDF input for deriving file encryption
  keys. Back it up securely and do not change it after data is stored.
- `STORAGE_DIR=/data` is the data path used inside the Pearl container.
- `API_URL` is configured by `compose.yml` as `0.0.0.0:3000`.

`compose.yml` uses the following Caddy configuration:

```caddyfile
localhost {
  reverse_proxy pearl:3000
}
```

For public deployments, replace `localhost` in `conf/Caddyfile` with the
hostname you own and ensure DNS, port `80`, and port `443` are reachable.

## Deployment

Build and start the stack:

```bash
docker compose up -d --build
```

Check service status:

```bash
docker compose ps
```

View logs:

```bash
docker compose logs -f pearl caddy postgres
```

Stop the stack:

```bash
docker compose down
```

The PostgreSQL and uploaded-file volumes are preserved by `docker compose down`.
Run `docker compose down -v` only when you intentionally want to delete all
application data and volumes.

## API

All endpoints except registration, rotation and login require this header:

```http
Authorization: Bearer <access_token>
```

The access token expires after 15 minutes. Refresh tokens expire after 7 days.

### Authentication

#### Register

```http
POST /users/register
Content-Type: application/json

{"email":"user@example.com","password":"AStrongPassword@123"}
```

Returns `201 Created` with no response body.

#### Login

```http
POST /users/login
Content-Type: application/json

{"email":"user@example.com","password":"AStrongPassword@123"}
```

Returns:

```json
{
  "access_token": "...",
  "refresh_token": "..."
}
```

#### Rotate tokens

```http
POST /users/rotate
Content-Type: application/json

{"refresh_token":"..."}
```

Returns a new access token and refresh token pair. A refresh token can only be
used once.

### Upload

#### Start an upload

```http
POST /upload/start
Authorization: Bearer <access_token>
Content-Type: application/json

{
  "filename": "hello.txt",
  "filesize": 11,
  "filehash": "<lowercase hexadecimal SHA-256 of the complete file>"
}
```

Returns:

```json
{ "upload_id": "<UUID>" }
```

#### Upload a chunk

Chunks must be at most 500 KiB (`512000` bytes). `x-chunk-offset` is the
byte offset from the start of the file and must be aligned to a 500 KiB
boundary. `content-digest` is the lowercase hexadecimal SHA-256 hash of the
chunk body.

```http
POST /upload/<upload_id>/add
Authorization: Bearer <access_token>
Content-Type: application/octet-stream
content-digest: <SHA-256 of this chunk>
x-chunk-offset: <byte offset>

<chunk bytes>
```

Offsets may be sent in parallel or in any order.

#### Finish an upload

```http
POST /upload/<upload_id>/finish
Authorization: Bearer <access_token>
```

Pearl verifies that every expected chunk is present and that the decrypted
complete file matches the SHA-256 supplied at upload start.

#### Cancel an upload

```http
POST /upload/<upload_id>/cancel
Authorization: Bearer <access_token>
```

### Search

```http
POST /search/?limit=20&offset=0
Authorization: Bearer <access_token>
```

The default limit is `20`. The limit is capped at `100`; the default offset is
`0`.

Example response:

```json
[
  {
    "id": 42,
    "file_name": "hello.txt",
    "file_size": 11
  }
]
```

### Download

```http
POST /download/<file_id>
Authorization: Bearer <access_token>
```

The response is streamed as `application/octet-stream` with
`Content-Disposition: attachment; filename="<original filename>"` and
`Content-Length`.

### Delete

```http
POST /delete/<file_id>
Authorization: Bearer <access_token>
```

Returns `200 OK`. The encrypted blob is removed asynchronously when no reference
to it remains and no active download lock is holding it.

## Usage example

The repository includes `smoke_test.sh`, which registers a user, uploads
`hello world`, downloads it, verifies the body, and deletes the file.

The smoke test requires `jq`, `curl`, and a running deployment at
`https://localhost`:

```bash
docker compose up -d --build
./smoke_test.sh
```

The script uses `curl -k` because the default Compose Caddy configuration serves
the local `localhost` certificate.

## Running locally without Docker

Start PostgreSQL and set `DATABASE_URL`, `JWT_SECRET_KEY`,
`INITIAL_MASTER_KEY`, `API_URL`, and `STORAGE_DIR`.

Then run:

```bash
cargo run
```

SQL migrations are applied automatically when the application starts.

## Tests

The integration tests use `sqlx::test` and require a test PostgreSQL instance
that SQLx can reach.

```bash
cargo test
```

The test suite covers registration and login, token rotation, chunk uploads,
parallel uploads, finishing uploads, search authorization and pagination,
downloads, and deletion while downloads are active.

## Current limitations

- **Single-server only:** download and delete coordination uses an in-process
  DashMap and `RwLock`. It does not coordinate multiple Pearl replicas. Run one
  Pearl instance for the current implementation and if the current server goes down,
  all in-progress downloads and deletions are lost.
- **Unhandled temp folder:** the current implementation does not clean up the
  `data/tmp` folder on startup. If the server crashes during an upload, the
  temporary chunks remain in `data/tmp`. They are not referenced by any metadata
  and can be deleted manually. cancelled chunks and chunks with ref_count>1 are
  simply left in the folder.
- **No CORS support:** browser applications on a different origin cannot call
  the API until CORS middleware is added or requests are proxied through the
  same origin.
- **Local TLS setup:** the checked-in Caddy file is for `localhost`. Replace it
  with a public hostname before exposing the service on the internet.

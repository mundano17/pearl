-- Add up migration script here
CREATE TABLE IF NOT EXISTS upload (
    upload_id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES users(user_id) ON DELETE CASCADE,
    filesize BIGINT NOT NULL,
    filehash TEXT NOT NULL,
    filename TEXT NOT NULL,
    salt BYTEA NOT NULL,
    uploaded_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    status TEXT NOT NULL DEFAULT 'ACTIVE',
    CHECK (status IN ('ACTIVE', 'FINISHING', 'COMPLETED', 'CANCELLED')),
    CHECK (filesize >= 0)
);

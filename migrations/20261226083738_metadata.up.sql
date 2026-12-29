-- Add up migration script here
CREATE TABLE metadata (
  id UUID PRIMARY KEY DEFAULT gen_random_uuid (),
  user_id UUID NOT NULL REFERENCES users (user_id) ON DELETE CASCADE,
  file_hash VARCHAR(255) NOT NULL,
  ref_count INT NOT NULL DEFAULT 1 CHECK (ref_count >= 1),
  created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  salt BYTEA NOT NULL,
  chunk_count BIGINT NOT NULL,
  UNIQUE (user_id, file_hash)
);

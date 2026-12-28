CREATE TABLE IF NOT EXISTS upload_chunk_table (
    upload_id UUID NOT NULL REFERENCES upload(upload_id) ON DELETE CASCADE,
    chunk_id INTEGER NOT NULL,
    chunk_hash TEXT NOT NULL NOT NULL,
    PRIMARY KEY (upload_id, chunk_id),
    CHECK (chunk_id >= 0)
);

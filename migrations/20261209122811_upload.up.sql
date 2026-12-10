-- Add up migration script here
CREATE TABLE IF NOT EXISTS UPLOAD (
       upload_id TEXT NOT NULL PRIMARY KEY,
       user_id TEXT NOT NULL REFERENCES USERS(user_id),
       filesize INTEGER NOT NULL,
       filehash TEXT NOT NULL,
       filename TEXT NOT NULL,
       uploaded_at TEXT DEFAULT CURRENT_TIMESTAMP,
       status TEXT NOT NULL DEFAULT "ACTIVE",
       CHECK (status IN ('ACTIVE', 'FINISHING', 'COMPLETED', 'CANCELLED'))
)

-- Add up migration script here
CREATE TABLE USERS (
       user_id TEXT PRIMARY KEY NOT NULL,
       email TEXT NOT NULL UNIQUE,
       hashed_password TEXT NOT NULL,
       hashed_refresh_token TEXT,
       created_at TEXT DEFAULT CURRENT_TIMESTAMP,
       updated_at TEXT DEFAULT CURRENT_TIMESTAMP
);

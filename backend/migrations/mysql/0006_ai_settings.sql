-- The AI step the admin picks in Settings. No provider means it follows
-- ANTHROPIC_API_KEY, as before.
ALTER TABLE app_settings
    ADD COLUMN ai_provider VARCHAR(10) NULL CHECK (ai_provider IN ('none', 'local', 'claude')),
    ADD COLUMN ai_url      TEXT NULL,
    ADD COLUMN ai_model    VARCHAR(200) NULL,
    ADD COLUMN ai_api_key  TEXT NULL;

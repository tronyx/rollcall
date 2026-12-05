-- The AI step the admin picks in Settings. No provider means it follows
-- ANTHROPIC_API_KEY, as before.
ALTER TABLE app_settings ADD COLUMN ai_provider TEXT
    CHECK (ai_provider IN ('none', 'local', 'claude'));
ALTER TABLE app_settings ADD COLUMN ai_url TEXT;
ALTER TABLE app_settings ADD COLUMN ai_model TEXT;
ALTER TABLE app_settings ADD COLUMN ai_api_key TEXT;

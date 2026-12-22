-- A channel's address is stored encrypted now (for Slack, Discord and
-- webhooks it holds the secret), and an encrypted one is longer than the
-- address it came from.
ALTER TABLE notification_channels MODIFY url TEXT;

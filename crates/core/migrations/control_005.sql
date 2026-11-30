-- Who can sign in, per workspace: `invited` (default) or `domain` (invited, or a verified Google email at `allowed_domain`).
ALTER TABLE tenants ADD COLUMN sign_in_policy TEXT NOT NULL DEFAULT 'invited' CHECK (sign_in_policy IN ('invited','domain'));
ALTER TABLE tenants ADD COLUMN allowed_domain TEXT;

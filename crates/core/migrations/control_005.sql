-- Who can sign in, per workspace: `invited` (default) or `domain` (invited, or a verified Google email at `allowed_domain`).
ALTER TABLE tenants ADD COLUMN sign_in_policy TEXT NOT NULL DEFAULT 'invited' CHECK (sign_in_policy IN ('invited','domain'));
ALTER TABLE tenants ADD COLUMN allowed_domain TEXT;
-- An admin removing someone must stick: the domain rule skips an email listed here for that workspace until an admin invites it again.
CREATE TABLE removed_members (tenant_id TEXT NOT NULL REFERENCES tenants(id), email TEXT NOT NULL, removed_at INTEGER NOT NULL,
  PRIMARY KEY (tenant_id, email));

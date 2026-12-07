-- P7 device-gate lockout recovery (IMPROVEMENT-PLAN §8.3, DECISIONS P-series):
-- the setup wizard completion generates a one-time recovery code, shows it
-- exactly once, and stores only its SHA-256 hash here. POST /setup/recover
-- consumes the code (once) to authorize a pending device and issues its
-- successor in the same transaction — an installation whose last authorized
-- device was revoked is never permanently locked out. History rows are kept
-- for the audit story; the plaintext never touches the database.
CREATE TABLE IF NOT EXISTS setup_recovery_codes (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code_hash TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    consumed_at TIMESTAMPTZ,
    consumed_ip TEXT
);

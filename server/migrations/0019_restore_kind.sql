-- Guided live restore (C1): the mandatory pre-swap safety dump is recorded
-- as its own kind so an operator reading the registry sees exactly which
-- archive protected them before a swap. Forward-only, no data touched.
ALTER TABLE backups DROP CONSTRAINT backups_kind_check;
ALTER TABLE backups
    ADD CONSTRAINT backups_kind_check
    CHECK (kind IN ('manual', 'scheduled', 'pre_restore'));

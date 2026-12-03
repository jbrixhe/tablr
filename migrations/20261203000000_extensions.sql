-- Exclusion constraints on Hold Periods (ADR 0001) combine equality on a Table
-- with overlap of time ranges, which needs btree_gist.
CREATE EXTENSION IF NOT EXISTS btree_gist;

-- When a candidate abandoned, and a clean-up of deleted candidates' entries.
--
-- FORWARD-ONLY. See CLAUDE.md.
--
-- 1. `withdrawn_at`: when "Le candidat a abandonné" was ticked. The sessions
--    booked for him before that, for later days, leave the calendar; nothing
--    is cancelled or deleted, so unticking it brings every one of them back.
--    A session on the day itself or earlier stays: it may have been taught and
--    still has to be marked, and hours decide what is owed.

ALTER TABLE enrollments ADD COLUMN withdrawn_at TEXT;

-- The audit log knows when each existing one was ticked.
UPDATE enrollments
SET withdrawn_at = COALESCE(
    (SELECT MAX(a.at) FROM audit_log a
     WHERE a.entity_type = 'enrollment'
       AND a.entity_id = CAST(enrollments.id AS TEXT)
       AND a.action = 'revise'
       AND json_extract(a.after_json, '$.status') = 'withdrawn'
       AND json_extract(a.before_json, '$.status') <> 'withdrawn'),
    updated_at)
WHERE status = 'withdrawn';

-- 2. Deleting a candidate left him in his exam sittings, still counted and
--    still owing his fee there. Deleting now takes him out; this does the same
--    for anyone deleted before. A candidate who has paid cannot be deleted, so
--    no money is touched.
UPDATE exam_fee_charges
SET deleted_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
WHERE deleted_at IS NULL
  AND enrollment_id IN (
      SELECT e.id FROM enrollments e JOIN candidates c ON c.id = e.candidate_id
      WHERE e.deleted_at IS NOT NULL OR c.deleted_at IS NOT NULL);

UPDATE exam_results
SET deleted_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
WHERE deleted_at IS NULL
  AND enrollment_id IN (
      SELECT e.id FROM enrollments e JOIN candidates c ON c.id = e.candidate_id
      WHERE e.deleted_at IS NOT NULL OR c.deleted_at IS NOT NULL);

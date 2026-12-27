# Rokhsa — Auto-École Management System (Algeria)

> Product name: **Rokhsa** (رخصة / "licence"), chosen 2026-10-29 (`docs/05-OPEN-QUESTIONS.md` Q12).
> It was **Tariqi** until then, and that name survives on purpose wherever a user never sees it:
> the crate, `tariqi.db`, the `fc-tariqi-*` classes, the `tariqi.*` localStorage keys.
> **Never change the app identifier `dz.tariqi.desktop`.** It decides the folder Windows keeps
> each school's database in; a new identifier is an app that starts empty on every machine that
> updates. Backups are now `rokhsa-*.db`, and `tariqi-*.db` is still recognised as one.
> The logo is `src-tauri/icons/source.png` (every icon is generated from it with `npx tauri icon`) and the identical
> `src/assets/logo.png` shown by `src/components/Logo.tsx`; replace both together. The window icon is compiled into the
> executable, so after regenerating icons `touch src-tauri/build.rs` or the old one stays.

This file is the engineering contract for this repository. Read it before writing code.

---

## 1. What this product is

An **offline-first Windows desktop application** that runs the day-to-day operations of an
Algerian driving school (*auto-école*): candidate files, lesson scheduling, instructor and
vehicle management, cash collection, exam sessions, and the printed paperwork the
*Direction des Transports de la Wilaya* expects.

It is sold as a **licensed product to many independent schools**, not hosted as SaaS.
Each school runs its own copy against its own local SQLite database. There is no central
server in v1.

### Non-negotiable product constraints

| Constraint | Why it exists |
|---|---|
| **Works with zero internet, forever** | Connectivity and grid power are unreliable; a school must be able to take a payment and print a receipt during an outage. |
| **Bilingual French + Arabic at launch, both complete** | French is the administrative language of auto-écoles; Arabic is the official language and many staff prefer it. |
| **Full RTL layout for Arabic** | Not a mirrored hack — correct logical layout, correct Arabic text shaping in print output. |
| **Runs on a weak office PC** | Assume 4 GB RAM, HDD, Windows 10. Installer must be small enough to pass over a slow link or a USB stick. |
| **Cash is the primary payment method** | Partial payments (*versements*) and a daily cash-register reconciliation are core features, not afterthoughts. The app does **not** print a receipt — schools write the candidate's own card by hand and did not want it duplicated. |
| **Paper is the output** | The school's legal obligations are discharged on paper. Printing is a first-class subsystem, not a report module. Nothing is printed *yet*: the receipt was removed, and the Arabic print proof goes with it until the first real printout (the exam batch list) brings it back. |

---

## 2. Hard engineering rules

These are not style preferences. Breaking them causes data loss, legal problems, or a rewrite.

### Money
- **Store money as integer centimes of DZD.** Type alias `Centimes = i64` in Rust,
  `type Centimes = number` in TS. **Never** use `f32`/`f64`/JS floats for money.
- Every mutation that touches money writes an **audit log row** (who, when, before, after).
  **Known, accepted gap (owner's decision, 2026-10-31, `05-OPEN-QUESTIONS` Q22):** today only
  payments, candidates and enrolment corrections (`enrollments::revise`) write one. Expenses
  and exam fees do not, and are parked for the Pro version, built with staff accounts — "who changed this"
  only matters once there is more than one person. Do not quietly treat the gap as the rule:
  new money writes should still log, and the Pro work closes the gap.
- Money rows are **append-only**. A wrong payment is corrected with a reversing entry,
  never by editing or deleting the original.
- Every payment carries a **gapless sequential number that no screen shows**. The printed
  receipt was removed at the owner's request, but the number stays: it is the only thing
  that makes a deleted payment visible, because a missing number is a hole an owner can
  see even when the row is gone. Never reuse one, and do not put it back on screen.
- **A typed amount goes through `parseDZD` and is never guessed.** A dot or comma followed by
  exactly three digits is a thousands separator ("12.000" = 12 000 DA); one or two digits after
  it is the decimal point. The first version read every lone separator as a decimal point and
  stored a 12 000 DA payment as 12 DA. An unreadable amount is an error shown to the user,
  never `?? 0`: that once made enrolments free by accident. `npm run check` runs
  `scripts/test-money.mjs`; add a case there for any new way schools write amounts.
  An unreadable amount says so (`common.amountInvalid`) — telling someone who typed "15OOO"
  that the amount "must be above zero" sent them looking for the wrong mistake.
- **Amounts display in whole dinars** ("35 000 DA"); `formatDZD` adds centimes only when there
  are some. A ",00" on the candidate's file beside "35 000 DA" on Accueil read as two sums.
- **Anything that cannot be taken back asks first**: reversing a payment (the reversal row is
  permanent) and deleting an expense. A payment already reversed shows no reverse button.
- **Paying more than is owed is allowed but asked twice** ("Encaisser quand même"): an extra
  zero once took 350 000 DA for 35 000 without a word. The file then says **Trop-perçu**,
  never a negative "reste à payer".
- **A new candidate is registered with their price** (`register_candidate`,
  `db::registration`): the form asks "Prix convenu" (required) and "Premier versement"
  (optional, cash, today), and the candidate, enrolment and payment are saved in ONE
  transaction. Before, the price was two screens away and a candidate could be saved owing
  nothing. The `create_in` functions in `candidates`, `enrollments` and `payments` exist for
  this; a new multi-row save should reuse them rather than chain three commands from the UI.
- **An exam fee is paid from the sitting** (Examens, "Encaisser" on the candidate's row), **or from
  the file and Créances**, whose payment window asks "Ce versement est pour :" (the training, or
  each fee still owed: `fees::unpaid_charges`) and preselects the fee when no training is owed.
  It used to send the owner to the sitting, and the owner, trying it out, typed the fee as
  training money instead. Whichever window takes it, the
  payment carries `exam_fee_charge_id` (migration 0012), and its reversal copies it. That link
  is the ONLY thing that makes a fee paid — never infer it from amounts or dates. The file
  splits "Reste à payer" into Formation / Examens with `domain::money::split_owed`, whose
  parts always add up to the balance. A fee whose entry is removed keeps its payment, which
  still counts in what the candidate paid. **An ordinary payment (the file, Créances) is measured
  against `owed.training`, never the whole balance**: "Tout régler" once filled in the unpaid fee
  as training money, and the sitting asked for it a second time.
- **A sitting is corrected with "Modifier"** (`exams::update_session`: date, time, place — never
  the exam). Deleting and recreating it released every fee, so paid fees showed as due again. The
  date moves with every entry; it cannot move once a result is noted.
- **An enrolment is corrected with "Modifier"** (`enrollments::revise`): price, discount, start
  date, and "abandoned". It touches only those columns — `update` sends the whole row and would
  overwrite the hour targets. Abandoned (`status = 'withdrawn'`) leaves Créances; its payments
  stay in Caisse.
  Sessions booked for later days before he abandoned are hidden from the calendar (`withdrawn_at`,
  migration 0013), never cancelled, so unticking brings them back.
- **A paid fee follows the candidate.** Taken out of a sitting and entered again, he gets his old
  charge back (`fees::paid_but_released`), not a new one: a new one asked for the same money twice.
  The payment row is never edited.
- **Deleting a candidate or an enrolment also takes them out of every sitting**
  (`exams::remove_all_for_enrollment`), or the sitting keeps counting someone who is gone.
- **Hours "used" are taught hours only** (`status = 'done'`). Any query that counts minutes
  toward the allowance must filter on it, as `lessons::minutes_by_kind` does — receivables
  once counted booked and missed sessions and charged extra hours the file said were not owed.

### Regulatory values
- **The app records what the school does; it does not enforce the law.** It is a bookkeeping
  and organisation tool. It never refuses an action because a regulation says so — at most it
  *warns*, and the owner decides. A school that wants to record 12 hours when the rule says 30
  must be able to.
- **Nothing regulatory is hardcoded.** Required theory hours, required practical hours,
  minimum age, licence categories, exam types, fee amounts, document checklists — all of it
  lives in seeded, editable database tables.
- **One exception, and it is a product decision, not a regulatory one:** the school teaches
  category **B only**, so `CATEGORY` is a constant in `TrainingDialogs.tsx` and no category
  appears anywhere in the interface. The `licence_categories` table and
  `enrollments.category_code` stay exactly as they were, still seeded with every category.
  A school that also teaches moto is therefore a screen to put back, not a migration to
  unpick — which is why the column was kept rather than dropped.
- Rationale: the official hour counts could not be verified against a published *arrêté*,
  and a new traffic law is in discussion. Assume every number changes within two years.
- **A common practice is not a rule, and must never become a constraint.** Migration 0007
  made "the exam fee is paid once, a repassage is free" a unique index, so a school that
  charges the retake again could not say so. That is one school's habit, not a law, and
  the owner caught it. Before enforcing anything in the schema, ask whether a school could
  reasonably do the opposite — if it could, the app records both. 0008 undid it.
- Seed data ships as a **migration + seed file** per wilaya/configuration, so a school can be
  corrected in the field without shipping a new binary.

### Bilingual / i18n
- **No user-visible string literals in components.** Every string goes through `t()`.
- Translation keys are namespaced by feature (`candidates.form.nin_label`).
- A key missing from `ar` fails CI. We do not ship a half-translated screen.
- **Use CSS logical properties only**: `ms-*`/`me-*`/`ps-*`/`pe-*`/`start-*`/`end-*`.
  `ml-*`, `pr-*`, `left-*`, `right-*` are banned in app code and enforced by lint.
- **A candidate has ONE name per field, in whichever script the school typed it**
  (`last_name`, `first_name`, `father_name`, `mother_name`, `birth_place` — migration 0010).
  The owner's decision: ten boxes to register one person was friction, and the school writes a
  name once, the way the candidate gives it. So a French page may show an Arabic name and the
  other way round. Never transliterate. The old `_ar` columns are kept, unread and unwritten,
  so Arabic typed before 0010 is not lost if paperwork turns out to need it.
  The accepted cost: search finds a name only in the script it was typed in.
  Because the script is the school's, a **truncated** name is two elements: an outer one in
  the page's direction (so the name starts on the page's side) and an inner
  `<span dir="auto" className="inline-block max-w-full truncate align-top">` (so it is clipped
  at its own end). `dir="auto"` alone on the truncating element left-aligned every French name
  in the Arabic board — seen on screen, not in review.
- **Every number, identifier and Latin string rendered in the UI goes through `<Num>` or
  `<Money>`** (`src/components/Num.tsx`). Never interpolate a formatted number straight into
  JSX, and never call `formatDZD()` inside a JSX expression — `npm run check:rtl` fails on it.
  Reason: in RTL text the bidi algorithm reorders space-separated runs, so a national ID
  stored as `109 2004 16 0054821` prints as `0054821 16 2004 109`. It looks perfect in French
  and silently wrong in Arabic. This was a real bug in the first receipt, caught only by
  measuring character positions in the browser — not by reading the code.
- **Only French and Arabic may ever show, on any PC** (owner, 2026-12-27). Three rules hold it:
  - No `<input type="date">` or `<input type="time">`: the browser draws them in ITS language. Use `TextField
    type="date"`/`"time"` (`ui/DateInput`) or `DateField`; reading is in `lib/typedDate.ts`, tested by
    `npm run check`. An unreadable date is passed on as typed, so the save is refused, never dropped.
  - Every caught error goes through `errorText(raw)` (`lib/errors.ts`): one with no translation reads
    "error.internal" and its English goes to the console. Never `String(e)` or `e.message` on screen.
  - The installer carries French and Arabic only, and the page is marked `notranslate`.
- **Text the school typed goes through `<FreeText>`** (`src/components/FreeText.tsx`), which
  sets `dir="auto"`. A plan note, a lesson note or an expense description may be French or
  Arabic and the app cannot know which. Beyond alignment, this decides where `truncate` puts
  the ellipsis: a French note in an Arabic page without it is laid out RTL and clipped at its
  *beginning*, so the week grid showed `...ation en ville, giratoires`. Correct in French,
  wrong only in Arabic — the signature of every bidi bug here.
- **A unit attached to a number goes INSIDE the isolate.** `<Num>{percent}</Num>%` renders as
  `%23` in Arabic, because the `%` left outside is a neutral character that resolves against
  the surrounding RTL text and lands on the far side of the digits. Write
  `<Num>{percent}%</Num>`. The same applies to any suffix a reader treats as part of the
  value.
- **Never put a number on both sides of an Arabic word.** `<Num>` isolates a value from
  its *surroundings*; it does not stop the bidi algorithm reordering runs *inside* it. A
  duration built as `1 سا 30` renders as `1 30 سا` — the unit is stranded at the end and
  "1 h 30" reads as "1 30 h". Leave a single numeric run instead (`1:30 سا`). This is why
  the Arabic duration format is deliberately *not* a translation of the French one, and why
  `<Duration>` exists. Note the same shape is fine in ordinary RTL prose
  (`{{planned}} … {{total}}` reads correctly), so the rule is about forced-LTR spans, not
  about Arabic sentences — measured in the WebView, both ways.
- **Never put a logical margin/padding on the same element that carries `dir`.**
  `ms-*` is `margin-inline-start`, which resolves against *that element's own* direction, so
  `<span dir="rtl" className="ms-2">` puts the gap on the far side and the text ends up
  touching its neighbour. Put the spacing on an outer element that inherits the surrounding
  direction, and the `dir` on an inner one. `check:rtl` cannot catch this — only looking at
  the screen does.
- **Identity numbers are stored as typed AND as digits.** `nin` holds what the school wrote
  (so it prints the way their paperwork reads); `nin_digits` is the normalised form used for
  uniqueness and search. Never display the normalised form.
- **A utility class must not set `display` unless that is its whole job.** `.screen-only`
  exists to hide something when printing; an early version also set `display: block`, which
  silently overrode `flex` on every element carrying both and collapsed those layouts.

### Dates and time
- Store all timestamps as **UTC ISO-8601 strings**. Algeria is UTC+01:00 with **no DST**,
  but do not rely on that in storage — only in display.
- **A screen that needs "today" uses `useToday()`, never `todayIso()` at mount.**
  A school does not close this app — it is the till, on at eight and on all day. A date
  read once pins the screen to whichever day the app was started: the calendar opened on
  yesterday, and the overdue card asked "what was unmarked before *yesterday*", so a
  session forgotten yesterday never appeared on the morning it was meant to be caught.
  `useToday` re-checks on a timer aimed at the next local midnight **and** on window focus,
  because a timer does not fire reliably across a machine that was suspended overnight.
  `todayIso()` is still correct for a one-off read inside an event handler.
- A *lesson* has both a **scheduled** window and an **actual** window. They are different
  columns and both matter for billing and for instructor payroll.

### Group sessions
- **A session can hold several candidates**, because the *créneau* is taught in groups:
  three or four told to come Tuesday at eight, taking their turn one by one.
- **There is no group object, deliberately.** The instructor moves a failed candidate into
  another group or teaches him alone "depending on what the instructor wants", so a group
  is not a thing he manages — it is only "who did I tell to come on Tuesday".
- **One lesson row per candidate, linked by `session_id`** (migration 0009). Rows booked
  together share an id; `NULL` means the candidate is on their own. This was chosen over
  one session row with an attendee list so that hours, balances and the candidate's file —
  the money path — keep reading exactly what they always read. A UI change must not put
  the highest-risk code in its path.
- **The cost, and the rule that pays it:** the slot's facts (day, time, duration) are
  repeated on every row of a group and can drift. So every operation on a booked session
  is keyed by `session_id` and writes all its rows at once — `reschedule` already does.
  Never move, cancel or re-time one row of a group on its own.
- **Attendance is per candidate and already exists**: `lessons.status` is `done` or
  `missed` for *that person*, so one absentee in a group of three needs no new concept.
  Every mark can be taken back (`lessons::reopen`): Absent, Annulé, and Fait on a *booked*
  session — Fait sits beside Absent, and nothing about money is stored when a session is done.
  Hours added after the fact have no booking to return to; they are deleted instead.
- **A group moved while someone in it is already marked becomes a new group** (`reschedule` gives the
  movers a new `session_id`). One id across two days made the calendar draw both days as one session
  once the absence was undone.
- `schedule_many` is the ONLY insert path for a booking; `schedule` is a wrapper over it.
  A second insert path is a second chance for a group's rows to disagree.

### Data integrity
- Migrations are **forward-only**. Never edit a migration that has shipped; add a new one.
- **Soft-delete** anything with legal or financial significance (candidates, enrolments,
  payments, lessons, exam results). Hard delete is reserved for genuinely transient rows.
- **A finished candidate is archived, not deleted** (`candidates.archived_at`, migration 0011).
  A candidate who has paid cannot be deleted (it would shrink past months' takings), and old
  files cost almost no disk, so what the owner wants is to stop *seeing* them. Archiving hides
  a file from the list, the board and the session picker (typing the name still finds it) and
  changes nothing else: Créances and Caisse still count it. Any new list of "current"
  candidates must filter on `archived_at IS NULL`; any money query must not.
- **The candidate picker offers only who the choice is for** (`enrollments::bookable` with
  `BookableFor`, owner's request 2026-11-08). Booking a session asks the type FIRST and leaves out
  whoever passed that exam; adding to a sitting leaves out who passed its exam and never offers
  who is already in it. Finished, abandoned and archived are left out too. All of them except
  "already in this sitting" are found by typing the name, flagged ("Déjà admis"): the list is
  tidied, the owner is never refused.
- **Candidates are entered for a sitting as a group, with one fee** (`exams::add_many_to_session`,
  the ONLY insert path for an entry; `add_to_session` wraps it). All or none, in one transaction.
  A candidate paying a different amount (a free repassage) is added on his own; one fee box per
  row was rejected as too crowded.
- **The candidate list's status is read from the facts, never typed** (`domain::candidate::
  shown_status`): "Abandon" when the enrolment is ticked "Le candidat a abandonné", "Terminé" once
  all three exams are passed (`exams::finished_enrollment_ids`, the board's own rule), otherwise
  "En formation". The form's own "Statut" box was removed (owner, 2026-11-05): it said "Abandon" in
  a second place that never reached Créances. `candidates.status` is no longer read or written.
- Every write path must be safe to interrupt: wrap multi-row operations in a transaction.
  The user *will* lose power mid-save.
- **Start it with `db::begin_write`, never `pool.begin()`.** A transaction that reads and then writes is
  refused at once if another save got in between, and the screen said "Erreur de base de données".
- **Never open the database with ad-hoc connection options — always `db::connect`.**
  A second connection that does not set `journal_mode = WAL` will try to change the
  journal mode of a database another connection already holds in WAL, and that corrupts
  it: `database disk image is malformed`, with the main tables still readable so the
  damage is easy to miss. This happened to a diagnostic binary that opened the live
  database "just to count rows" while the app was running. `src-tauri/src/bin/inspect.rs`
  now goes through `db::connect` for exactly this reason, which also means it applies
  migrations — so copy a file before pointing it at one you want left untouched.
- **A read-only SQLite connection cannot read the `-wal` sidecar**, because it cannot
  create the `-shm` it needs. It silently reports the stale contents of the main file
  instead of failing. During the same incident this reported 30 candidates and migrations
  1–6 for a database that actually held neither, and sent the investigation the wrong way
  twice. Never diagnose a WAL database read-only.

### Identity and access
- **One person can hold several roles at once, and usually does.** In most Algerian
  auto-écoles the owner is also an instructor, and often the secretary too. Roles are a
  **set per person**, never a single column. `owner` + `instructor` is the common case,
  not an edge case.
- A person's permissions are the **union** of their roles' permissions. An owner who also
  teaches sees the whole business *and* appears on the schedule as a teaching resource.
- **Separate the person from their capabilities.** `staff` holds the human; `staff_roles`
  holds what they are permitted to do; `instructor_profile` holds what is needed to teach
  (authorisation number, categories, certification expiry, pay model). One person, one
  identity row — never duplicated across a "users" and an "instructors" table.
- Passwords hashed with **Argon2id**. No plaintext, no reversible storage, ever.
- Restrictions are stated as **negative capabilities of a role**, and only bite when the person
  holds no other role granting it: a `secretary` alone cannot see aggregate revenue; an
  `instructor` alone sees only their own schedule.
  Enforce authorisation in the **Rust command layer**, never only in the UI.

### The one-person school is the default case, not the small case
Design every screen so it works for a school with **one person, one vehicle**:
- When only one instructor exists, **do not show an instructor picker** — default it silently.
  Same for vehicles. A dropdown with one option is a bug.
- The scheduling calendar must collapse its instructor axis to a single column gracefully.
- Never require a hand-off between roles to complete a task. The same person registers the
  candidate, takes the cash, teaches the lesson, and closes the day.
- Login must not be daily friction for a solo owner on his own PC: offer "stay signed in on
  this device", and re-authenticate only for sensitive actions (price changes, data export,
  deletion, restore).
- Features justified by staff oversight (cash variance, per-instructor pass rates) stay —
  they matter to larger schools — but must never *imply* staff that do not exist.

### Backups
- Automatic local SQLite backup on a schedule and on app close, retained with rotation.
- One-click **"Backup to USB"** that writes a timestamped, verified copy.
- Restore is a guarded, explicit flow that never silently overwrites a live database.
- **Never make a backup by copying the `.db` file.** The database runs in WAL mode, so recent
  writes live in the `-wal` sidecar and a file copy silently loses the last day's payments.
  Use `VACUUM INTO`, which asks SQLite for a consistent snapshot while it is in use.
- **A copy is not a backup until it has been verified** — opened, integrity-checked, and its
  row counts compared with the source. An unverified copy is discovered to be worthless on
  the one day it is needed. `write_backup` deletes a copy that fails, so a file present in
  the backups folder always means a good backup.
- **A restore is staged, not applied immediately.** The chosen file is validated and parked,
  and swapped in at the next startup before anything opens the database; the replaced
  database is kept, not deleted. Swapping a file under live connections corrupts it, and the
  stale `-wal`/`-shm` sidecars must be deleted or SQLite replays them onto the restored file.
- **Every backup file is written under a `.partial` name, verified, then renamed.** That
  holds for automatic backups, USB backups (an overwrite keeps the old copy until the new one
  is proven) and the staged restore (flushed and re-checked; checked again at startup, and set
  aside rather than swapped in if it fails).
- **The kept copy of a replaced database must be complete.** The app never closes its pool
  cleanly, so recent writes may be only in the `-wal`: the restore checkpoints first and moves
  any remaining `-wal` beside the kept copy. On Windows a just-closed SQLite file stays locked
  for a moment — file steps there use `retry`, and if the sidecars cannot be cleared the
  restore is postponed, never half-done.
- **The owner is told what a restore did** (`restore-notice.json` in the data folder, written by
  `apply_pending_restore` for "applied", "rejected" and "postponed", shown once on every screen by
  `RestoreNotice.tsx` until OK). The swap happens before any window exists, so it used to be silent.
  The `replaced-…` copy is labelled "Vos données avant la restauration", and every row of the
  backups list has its own Restaurer: the folder is under AppData, which Windows hides.
- **Never trust the PC clock for rotation.** `prune` never deletes the backup just written
  (a dead clock battery dates it oldest), and a newest backup "in the future" makes one due.

---

## 3. Stack

Decided in `docs/03-STACK.md` (read it for the reasoning and the rejected alternatives).

- **Shell**: Tauri 2 (Rust) — small installer, low RAM, WebView2 on Windows
- **UI**: React + TypeScript (strict), Vite
- **Styling**: Tailwind CSS (logical properties) + a small in-house primitive set in
  `src/components/ui` (Button, Card, Badge, Segmented, DateField, EmptyState, …).
  **shadcn/ui was planned and never adopted** — there is no `components.json` and no Radix
  dependency. Reconsider it when a control needs real focus management (a combobox, a menu);
  do not half-adopt it, and do not assume it is present.
- **Calendar**: FullCalendar (`@fullcalendar/core`, `react`, `timegrid`, `daygrid`,
  `interaction`), all pinned to the same 6.x minor — the packages must match majors, and
  `interaction` has no 7.x. These are **MIT and free to ship commercially**, provided the
  copyright headers stay intact.
  **FullCalendar Premium is NOT licensed here.** Premium is what provides *resource* views —
  one column per instructor or per vehicle — which is exactly the obvious Pro-tier feature.
  It starts around $480. Do not promise per-instructor columns without budgeting for it.
  The week and month views are FullCalendar; the **day view deliberately is not**. The day is
  a to-do list with Fait/Absent on each row, which is the morning routine that keeps the
  hours current. A grid would make that worse.
  FullCalendar renders its own day headings and "+N more" badge as plain text, which the
  bidi algorithm reorders in Arabic ("17/10" became "10/17", "+1" became "1+"). Both are
  overridden in `PlannerView.tsx` and rendered inside an isolate.
- **Motion**: `motion` (MIT). Transforms only — a card lifting under the pointer. Never
  animate layout, filters or shadows in a list: this runs on 4 GB and an HDD.
  **One deliberate exception:** the sidebar's width, for 200ms, when it collapses. A rail
  cannot slide shut without animating layout, and it is one element rather than a list.
  It is CSS, not `motion`, and it honours `prefers-reduced-motion`. Do not take this as
  licence for a second one.
- **Icons**: `lucide-react`. **Fonts**: Inter (Latin) + Cairo (Arabic), both OFL and variable, declared in
  `src/styles/fonts.css` against bundled woff2 files. Never add a font or icon CDN — the app
  must render identically with no internet, on screen and on paper.
- **i18n**: i18next + react-i18next, with document `dir` switching
- **Database**: SQLite, accessed from Rust via `sqlx` with compile-time checked queries
- **Rust↔TS boundary**: Tauri commands with `tauri-specta` generating TypeScript types
- **Printing**: HTML print layouts rendered by WebView2 — **not** a Rust PDF library
  (Rust PDF crates generally do not shape Arabic text correctly; the WebView does)
- **Packaging**: NSIS installer; the USB edition carries the offline WebView2 installer

### Architectural rule: the Rust layer owns the business

The frontend is a **view**. It does not contain business rules, money arithmetic,
authorisation checks, or licence validation. All of that lives in Rust commands, because:

1. It is the only layer we can trust — the frontend bundle is trivially modifiable.
2. It gives one testable place for the rules that matter.
3. It keeps licence enforcement out of inspectable JavaScript.

The frontend may read freely for display. It may **never** compute a balance, a price,
or an eligibility decision.

---

## 4. Domain glossary

Use these exact terms in code, in both schemas and identifiers. Do not invent English
substitutes for concepts that have an established Algerian name.

| Code term | French | Arabic | Meaning |
|---|---|---|---|
| `candidate` | candidat | مترشح | A person training for a licence |
| `dossier` | dossier | ملف | A candidate's file of required documents |
| `instructor` | moniteur | مدرب | Driving instructor |
| `enrollment` | inscription | تسجيل | A candidate registered for one licence category |
| `package` | forfait | جزافي | Priced bundle of hours for a category |
| `installment` | versement | دفعة | A partial payment against a package |
| `lesson` | séance | حصة | One scheduled training session |
| `theory` | code / théorie | قانون المرور | Classroom highway-code training |
| `maneuvers` | créneau | المناورة | Parking / manoeuvring exam and training |
| `road` | circulation / conduite | السياقة | On-road driving |
| `exam_session` | session d'examen | دورة الامتحان | A scheduled official exam sitting |
| `passed` / `failed` | admis / ajourné | ناجح / راسب | Exam outcome |
| `retake` | repassage | إعادة | A further attempt after failing |
| `cash_session` | caisse | الصندوق | A day's cash drawer, opened and reconciled |
| `wilaya` | wilaya | ولاية | Province (48/58 of them — seeded, configurable) |
| `agrement` | agrément | رخصة الاستغلال | The school's own operating licence |
| `nin` | NIN | رقم التعريف الوطني | 18-digit national identification number |

---

## 5. Conventions

### Repository layout
```
/src                 React frontend
  /features          One folder per domain area (candidates, lessons, cash, ...)
  /components/ui     shadcn primitives
  /lib               Shared helpers, formatters, generated bindings
  /locales           fr.json, ar.json
  /print             Print-only layouts (none yet — see "Paper is the output")
/src-tauri
  /src
    /commands        Tauri command handlers — one module per feature
    /domain          Business rules, pure and unit-tested
    /db              Queries, connection management
    /license         Licence verification
  /migrations        Forward-only SQL migrations
/docs                Planning documents (numbered)
```

### Naming
- Rust: `snake_case`, TS: `camelCase`, SQL tables: `snake_case` plural (`candidates`).
- Tauri commands: `verb_noun` — `create_candidate`, `list_lessons_for_day`.
- Timestamps: `created_at`, `updated_at`, `deleted_at`.

### Testing
- **Business rules in `src-tauri/src/domain` require unit tests.** Pricing, balance,
  hour-completion, eligibility, and cash reconciliation are the highest-risk code in the
  product; they are pure functions so they can be tested exhaustively.
- Vitest for frontend logic, not for rendering trivia.
- Before calling a feature done, verify it in the running app — not only in tests.

### Code style
- No `any` in TypeScript. No `unwrap()` on a code path a user can reach.
- Errors surface to the user as a translated, actionable message, never a raw error string.

---

## 6. Working agreement with the user

The user is the **product manager**, not a developer on this project. Therefore:

- **Plan and discuss before implementing.** Propose, explain the trade-off, get a decision.
- Explain decisions in product terms (what the school's secretary experiences) and only
  then in technical terms.
- The user is Algerian and is the authority on domain reality: pricing, paperwork, how
  schools actually operate. **Ask them rather than guessing**, and record answers in
  `docs/05-OPEN-QUESTIONS.md`.
- Never assert an unverified regulatory fact as settled. Flag it and ask.

---

## 7. Commands

```bash
npm run dev          # Vite dev server on http://localhost:5173
npm run build        # typecheck + production build
npm run typecheck    # tsc --noEmit
npm run check:i18n   # fails if any key is missing or empty in fr or ar
npm run check:rtl    # fails on physical CSS props and un-isolated numbers
npm run check        # all three — run before every commit
```

```bash
cd src-tauri && cargo test --lib   # domain + db tests
cd src-tauri && cargo test         # the above plus the crash-consistency test
cd src-tauri && cargo run --bin seed  # load demo candidates for a demo or a visual check
```

**The power-cut test is real and must stay in the release checklist.**
`tests/crash_consistency.rs` starts `crash_writer`, lets it write payments, then
kills the process with no chance to flush, and checks the database still opens, has no
duplicate or missing receipt numbers, and that the school's receipt counter agrees with
the payments on disk — which is the proof that allocating a number and inserting a payment
cannot be torn apart. It also asserts the durability pragmas are actually in force, because
losing `synchronous = FULL` in a refactor would silently make the first test meaningless.

**Verify Arabic by looking at it, not by reading the code.** Append `?lang=ar` to any URL to
force Arabic for one load. Bidi and RTL bugs are invisible in source and invisible in French —
every one found so far was found on screen, not in review.

```bash
npm run desktop        # tauri dev - builds Rust and launches the app window
npm run desktop:build  # production build + NSIS installer
```

To see an **empty install** without touching the real data, start a debug build with
`$env:ROKHSA_DATA_DIR = 'C:\Users\<you>\AppData\Local\Temp\rk-empty'` (keep the path short:
SQLite cannot open a file under a very long one). It is compiled out of release builds. Do not
rename the real data folder instead: Windows holds files in it open, and a rename there once
moved only part of it.

### Toolchain
Rust 1.99.1 and Visual Studio Build Tools 2022 (MSVC 14.44) are installed.
Cargo lives at `%USERPROFILE%\.cargo\bin`.

### Windows MAX_PATH
`src-tauri/.cargo/config.toml` redirects cargo's `target-dir` to a short path. It is
**machine-local and gitignored**.

Without it the build fails with:

```
LINK : fatal error LNK1104: cannot open file ...build_script_build-*.exe
```

That reads like a missing dependency but is the linker unable to **create** its own output:
the project currently sits under a deep path and cargo's build tree exceeds the 260-character
Windows limit. Moving the project somewhere short (e.g. `C:\dev\tariqi`) fixes it properly and
makes that config file deletable.

### "Invalid hook call" / blank window after adding imports
Vite's dependency cache can end up serving two different optimize hashes (e.g.
`react-i18next.js?v=bd3a91d7` alongside `react-dom_client.js?v=1efda266`), which loads two
copies of React and blanks the whole app. It is NOT a code bug — check `npm ls react` first,
and if it is deduped, stop the dev server, delete `node_modules/.vite`, and restart.
Note the browser console keeps the old messages after the fix, so verify with the rendered
page (`get_page_text`), not the console.

### The first-launch tour points at the sidebar
`src/features/onboarding/Onboarding.tsx`: a bilingual welcome that asks for the language, then
seven spotlight steps on the sidebar items (`data-tour` attributes in `App.tsx`). It targets the
sidebar, never buttons inside pages, because a page button may not exist on an empty install.
**Renaming, moving or removing a sidebar item means updating `STEPS`**, or a step highlights
nothing. Keep it short — the owner asked for short texts, and a long tour is skipped.

The four daily pages (Accueil, Calendrier, Candidats, Examens) also explain themselves the
first time each is opened: `PAGE_STEPS` in the same file, two to four steps, pointing at
`data-tour` marks inside the page (`tourId` on `Card`/`Hero`). Those parts may not exist — no
overdue sessions, no sitting yet — so a step whose part is not on screen is left out and shown on
the first visit after it appears (seen steps are remembered per step, in `tariqi.tour.<page>`;
on an empty install Examens has only its "new sitting" button). **Removing or renaming a marked part means
updating `PAGE_STEPS`.** Replaying "Visite guidée" resets the page tours too.

### Updates and releases
The app checks `https://github.com/Sidahmed-N/rokhsa/releases/latest/download/latest.json` when
the PC is online (`src/features/updates/UpdateBanner.tsx`). Offline, or with nothing published, it
shows nothing. An update is **never installed on its own**: the owner clicks, a backup is made
first, and if that backup fails nothing is downloaded.

Every update is signed. The private key is `%USERPROFILE%\.tauri\rokhsa-updater.key` on the
owner's PC (no password), **and only there** — releases are built on this PC, never on GitHub, so
neither it nor the unlock hash is stored online (the owner's decision). **It must never be
committed** (`*.key` is gitignored; the repository is public). The public key is in
`tauri.conf.json`. **Losing the private key means installed copies can never be updated again**:
a new key needs a new `pubkey`, which only a manually installed version carries.

To release: raise `version` in `src-tauri/tauri.conf.json` and `package.json`, commit and push,
then `npm run release`. `scripts/release.mjs` runs the checks and tests, builds and signs the
installer here, writes `latest.json` and uploads all three to GitHub as a **draft** (with `gh`,
signed in once by the owner). Schools see nothing until the owner publishes the draft on GitHub.
`npm run release -- --dry` builds and checks without uploading. A school that is never online gets
an installer by USB: installing over the old version keeps its data.

**Two installers per release.** `-setup.exe` (~3 MB) is what the updater downloads; it fetches
WebView2 from the internet if a PC lacks it. `-usb.exe` (~210 MB, `src-tauri/tauri.usb.conf.json`,
also copied to the Desktop) carries the offline WebView2 installer, because a new school may have
no internet and "lite" Windows copies sold locally can strip WebView2 out. Both install WebView2
only when it is missing. Do not make the offline one the default: every update would then be 210 MB.

### The online demo (`Dockerfile`, `src-tauri/src/demo.rs`)
A website for the sales partner to show the app without installing it. **It runs the real commands**:
`demo_server` builds one headless Tauri app per visitor with Tauri's mock runtime and passes each
`POST /api/<command>` to it, and `src/lib/tauri.ts` sends commands there when built with
`npm run build:demo` (`IS_DEMO`). Never re-implement a command for the demo: the point is that its
numbers are the product's. The command list is the `app_commands!` macro in `lib.rs`, shared by both.
- Each visitor gets a copy of a demo school that `seed` fills each day; a copy idle for an hour is
  deleted. No unlock code, no Sauvegarde, no updates. `demo::REFUSED` blocks the commands that read or
  write the server's disk (`backup_to`, `stage_restore`, …) — **a new command that takes a path goes
  there too.**
- Built only with `--features demo`; the installer carries none of it. Run it locally with
  `npm run build:demo`, then `cargo run --features demo --bin demo_server` with `ROKHSA_DIST=../dist-demo`.

**The address given out is `https://rokhsa.sidahmedv2.workers.dev`** (owner, 2026-12-27), not the Render one.
Cloudflare (`tools/demo-site`) serves the screens and passes `/api/*` to the engine, `demo_server`, which stays on
Render's free plan: the free Cloudflare plan cannot run a program with a database. Deploy with
`npm run deploy` in `tools/demo-site`; that is separate from a push, which only rebuilds Render.
- Nobody may see Render's English "waking up" page: the worker turns any answer that is not JSON into
  `demo.waking`, and `DemoGate.tsx` waits in both languages. A cron keeps the engine awake 07:00-01:00; not
  all night, because Render suspends a workspace past 750 free hours a month.
- On a phone the demo is the whole PC app, laid out 1280 wide and shrunk (`vite.config.ts`, demo mode only).
  Row buttons that appear on hover need `pointer-coarse:opacity-100`, or a touch screen never shows them.

### The lock: one activation key per PC (`src-tauri/src/license`)
Rokhsa is sold online. On first start (before the welcome screen) the app shows the PC's number,
`ABCDE-FGHJK` (`license::pc_code`, from Windows' MachineGuid). The school sends it with its payment;
whoever sells types it into the **key generator** (`tools/keygen/worker.js`, on Cloudflare Workers, behind
a password) and sends back the key. The key is that number signed with Ed25519; the app holds only the
public half (`license::key::PUBLIC_KEY`), so a key cannot be made, or moved to another PC, without the
private one. **No school name** (owner, 2026-12-22): it was one more box to fill and the seller tracks
who bought what himself. Keys made earlier with a name still read; the name is ignored.
- **The PC number carries its own check**: 8 characters from the machine, 2 computed from those 8.
  A number mistyped into the generator is refused there ("numéro faux"), instead of producing a key the
  school's app then rejects. The check is computed in `key.rs` and again in `worker.js`;
  `a_pc_number_agrees_with_the_generator` pins one shared example so the two cannot drift.
- **Not Render** (owner, 2026-12-22): its free plan sleeps and the first key took ~50 s. Workers never
  sleeps. Deploy from `tools/keygen` with `npx wrangler deploy`; secrets via `npx wrangler secret put`.
- **The private key is `%USERPROFILE%\.tauri\rokhsa-license.key` on the owner's PC and the
  `LICENSE_PRIVATE_KEY` setting of the generator, and nowhere else. Never commit it** (`*.key` is
  gitignored; the repository is public). Unlike the updater key, losing it is recoverable: a new pair and
  an update carrying the new public key — but every key already given would have to be reissued.
- A key is asked **once per PC**: updates, restarts and power cuts never ask again. A reinstalled Windows
  or another PC has another number and needs a new key. The key is saved as `license.key` in the data
  folder and checked at every start against this PC's number.
- **PCs unlocked by the old one-code lock stay unlocked** (`activation.bin`, checked against the Argon2id
  hash `build.rs` still takes from the gitignored `src-tauri/unlock.hash`); the code no longer unlocks a
  new PC. A release built without that hash would lock those schools out, so build.rs still refuses it.
- **Locked is read-only, never hidden**: everything can be viewed and backed up. Every command that
  writes calls `state.require_unlocked()?` first — **a new writing command must too.**
- The key format is written in two places that must agree: `key.rs` (reads) and
  `tools/keygen/worker.js` (writes). Every key made is a line in the Worker's logs.

### The WebView runs in French (`--lang=fr`)
The app no longer uses the browser's own date and time boxes (see i18n above), but its other built-in
texts, such as the right-click menu, still follow this. Those boxes take their format from the WebView's language, which is
Windows' language unless told otherwise. On an English Windows they showed `mm/dd/yyyy` and
`09:00 AM` in a French app. `tauri.conf.json` passes `--lang=fr` in `additionalBrowserArgs`, so
every PC shows `jj/mm/aaaa` and 24 h. Setting that field **replaces** wry's defaults, so they are
repeated there (`--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection`) — keep them.
The `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` environment variable overrides the whole field; to
drive a debug build over `--remote-debugging-port`, pass the same switches in it as well.

### Drag and drop needs `dragDropEnabled: false`
Tauri's window takes OS drag-and-drop for itself by default (to receive dropped files), and
on Windows that silently breaks HTML5 drag-and-drop inside the page: the drag starts, the card
fades, and no `dragover` or `drop` ever arrives. `tauri.conf.json` sets
`"dragDropEnabled": false`, so any HTML5 drag added later works. Nothing in the app accepts
dropped files; if something ever does, it must be done another way than turning this back on.

**The progress board is read only (owner's decision, 2026-11-05).** Its cards used to be
dragged, and a drop recorded the exam result itself (a pass, a presentation) with no sitting, no
place and no exam fee: the file said "Créneau" while Examens showed nothing, and the fee was
never asked for. **Exam results are recorded in ONE place, a sitting on the Examens screen.**
The board only shows where everyone is (`domain::exams::column`), and a card opens the file.
Do not add a second way to record an exam; results already typed on the board stay as they are.

### A debug build loads from the dev server
`devUrl` points at `http://localhost:5173`, so a debug binary launched **without** Vite running
shows a blank "can't reach this page" window. That is expected, not a bug. Release builds embed
the frontend and need no server.

<!-- claude-reflect: learned rules (saved from the band; edit freely) -->
## Learned rules
- Do not add traffic-law or regulatory tracking to this project; it is a business tool for recording hours, candidates, and money in and out.
- Assume a one-time sale for this product; do not propose monthly or annual subscription tiers or recurring pricing.
- Keep this app simple: do not add form fields beyond what the school needs to organize its records.
<!-- end claude-reflect -->

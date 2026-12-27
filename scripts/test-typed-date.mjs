// Dates and hours typed by hand must never be misread. Run by `npm run check`.
import { parseTypedDate, parseTypedTime, withSlashes } from "../src/lib/typedDate.ts";

const cases = [
  [parseTypedDate, "27/12/2026", "2026-12-27"],
  [parseTypedDate, "5/1/2026", "2026-01-05"],
  [parseTypedDate, "27-12-2026", "2026-12-27"],
  [parseTypedDate, "27.12.2026", "2026-12-27"],
  [parseTypedDate, "27 12 2026", "2026-12-27"],
  [parseTypedDate, "27122026", "2026-12-27"],
  [parseTypedDate, "٢٧/١٢/٢٠٢٦", "2026-12-27"],
  [parseTypedDate, "29/02/2028", "2028-02-29"],
  [parseTypedDate, "", ""],
  [parseTypedDate, "  ", ""],
  [parseTypedDate, "12/27/2026", null], // the American order is refused, not swapped
  [parseTypedDate, "29/02/2026", null],
  [parseTypedDate, "31/04/2026", null],
  [parseTypedDate, "05/11/26", null], // 1926 or 2026: never guessed
  [parseTypedDate, "05/11/202", null],
  [parseTypedDate, "05/11/0226", null],
  [parseTypedDate, "05/1", null],
  [parseTypedDate, "demain", null],
  [parseTypedTime, "8", "08:00"],
  [parseTypedTime, "8h", "08:00"],
  [parseTypedTime, "8h30", "08:30"],
  [parseTypedTime, "8:30", "08:30"],
  [parseTypedTime, "08:30", "08:30"],
  [parseTypedTime, "830", "08:30"],
  [parseTypedTime, "1430", "14:30"],
  [parseTypedTime, "٨:٣٠", "08:30"],
  [parseTypedTime, "", ""],
  [parseTypedTime, "14:3", null],
  [parseTypedTime, "25", null],
  [parseTypedTime, "8:75", null],
  [parseTypedTime, "matin", null],
];
let bad = 0;
for (const [read, typed, want] of cases) {
  const got = read(typed);
  if (got !== want) {
    bad += 1;
    console.error(`${read.name}(${JSON.stringify(typed)}) = ${got}, expected ${want}`);
  }
}
let box = "";
for (const digit of "27122026") box = withSlashes(box + digit, box);
if (box !== "27/12/2026") (bad += 1), console.error("typing 27122026 gives", box);
if (withSlashes("27/12", "27/12/") !== "27/12") (bad += 1), console.error("a slash cannot be erased");
console.log(`${cases.length + 2 - bad}/${cases.length + 2} typed date cases passed`);
process.exit(bad ? 1 : 0);

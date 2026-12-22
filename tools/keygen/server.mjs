// Rokhsa key generator: the page the seller uses to make activation keys.
//
// A school sends its PC number (shown on the app's activation screen) with
// its payment; the seller types it here with the school's name and sends back
// the key. The key is that number and name signed with the seller's private
// Ed25519 key; the app checks it against the public half
// (src-tauri/src/license/key.rs — the format there and here must match).
//
// No dependencies: Node's own http and crypto.
//
// Settings, from the environment (on Render: the service's Environment tab):
//   LICENSE_PRIVATE_KEY  the private key: the one line in
//                        %USERPROFILE%\.tauri\rokhsa-license.key on the owner's PC
//   KEYGEN_PASSWORD      the password whoever makes keys types on the page
//   PORT                 set by the host
//
// Every key made is written to the log (date, PC number, school), so the owner
// can see on the host's dashboard how many were given and to whom.

import { createHash, createPrivateKey, createPublicKey, sign, timingSafeEqual } from "node:crypto";
import { createServer } from "node:http";

// The public half the app holds. A private key that does not match it would
// make keys that no copy of the app accepts, so the server refuses to start.
const PUBLIC_KEY = "RJLRLJGgD4Da7THmDGbTq8dChDocbyMxAuqdGi5jTX4=";

const privateB64 = (process.env.LICENSE_PRIVATE_KEY ?? "").trim();
const password = process.env.KEYGEN_PASSWORD ?? "";
if (!privateB64 || password.length < 8) {
  console.error("Set LICENSE_PRIVATE_KEY, and KEYGEN_PASSWORD (8 characters or more).");
  process.exit(1);
}
const privateKey = createPrivateKey({
  key: Buffer.from(privateB64, "base64"),
  format: "der",
  type: "pkcs8",
});
const publicRaw = createPublicKey(privateKey).export({ format: "der", type: "spki" }).subarray(12);
if (publicRaw.toString("base64") !== PUBLIC_KEY) {
  console.error("LICENSE_PRIVATE_KEY is not the key the app checks against.");
  process.exit(1);
}

const digest = (s) => createHash("sha256").update(s).digest();
const passwordHash = digest(password);

// The same rules as normalize_pc in key.rs: what a number read over the phone
// picks up is forgiven, anything else is refused.
const ALPHABET = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
function normalizePc(raw) {
  const digits = [...String(raw)]
    .filter((c) => !/\s/.test(c) && c !== "-")
    .map((c) => c.toUpperCase())
    .map((c) => (c === "O" ? "0" : c === "I" || c === "L" ? "1" : c))
    .join("");
  if (digits.length !== 10 || ![...digits].every((c) => ALPHABET.includes(c))) return null;
  return `${digits.slice(0, 5)}-${digits.slice(5)}`;
}

function makeKey(pc, school) {
  const issued = new Date().toISOString().slice(0, 10);
  const payload = Buffer.from(JSON.stringify({ pc, school, issued }), "utf8");
  const signature = sign(null, payload, privateKey);
  return `RKH1-${payload.toString("base64url")}.${signature.toString("base64url")}`;
}

// Wrong passwords: one second's wait each, and after ten in ten minutes the
// page refuses everyone for ten minutes. Guessing is then hopeless, and the
// worst a stranger can do is make the seller wait.
let failures = [];
let lockedUntil = 0;

function readBody(req) {
  return new Promise((resolve, reject) => {
    let body = "";
    req.on("data", (chunk) => {
      body += chunk;
      if (body.length > 10_000) reject(new Error("too large"));
    });
    req.on("end", () => resolve(body));
    req.on("error", reject);
  });
}

function json(res, status, value) {
  res.writeHead(status, { "Content-Type": "application/json; charset=utf-8" });
  res.end(JSON.stringify(value));
}

async function issue(req, res) {
  if (Date.now() < lockedUntil) return json(res, 429, { error: "locked" });
  let input;
  try {
    input = JSON.parse(await readBody(req));
  } catch {
    return json(res, 400, { error: "bad" });
  }
  if (!timingSafeEqual(digest(String(input.password ?? "")), passwordHash)) {
    const now = Date.now();
    failures = failures.filter((t) => now - t < 10 * 60_000).concat(now);
    if (failures.length >= 10) lockedUntil = now + 10 * 60_000;
    await new Promise((r) => setTimeout(r, 1000));
    return json(res, 401, { error: "password" });
  }
  const pc = normalizePc(input.pc ?? "");
  if (!pc) return json(res, 400, { error: "pc" });
  const school = String(input.school ?? "").trim().replace(/\s+/g, " ");
  if (!school || school.length > 80) return json(res, 400, { error: "school" });

  const key = makeKey(pc, school);
  console.log(`[key] ${new Date().toISOString()} pc=${pc} school=${JSON.stringify(school)}`);
  return json(res, 200, { key, pc, school });
}

const PAGE = `<!doctype html>
<html lang="fr">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>Rokhsa — clés d'activation</title>
<style>
  :root { color-scheme: light; --ink:#16202c; --muted:#5b6675; --line:#d9dee5; --brand:#1f5fbf; --soft:#e8f0fb; --bad:#b42318; --ok:#157f3b; }
  * { box-sizing: border-box; }
  body { margin:0; font:15px/1.5 system-ui, "Segoe UI", sans-serif; color:var(--ink); background:#f4f6f8; }
  main { max-width:480px; margin:0 auto; padding:32px 16px; }
  h1 { font-size:20px; margin:0 0 4px; }
  p.lead { margin:0 0 24px; color:var(--muted); font-size:14px; }
  form, .result { background:#fff; border:1px solid var(--line); border-radius:14px; padding:20px; }
  label { display:block; font-size:13px; font-weight:600; margin:14px 0 6px; }
  label:first-child { margin-top:0; }
  .ar { display:block; font-weight:400; color:var(--muted); direction:rtl; text-align:right; margin-top:-2px; }
  label .ar { display:inline; float:right; margin:0; }
  input { width:100%; height:42px; border:1px solid var(--line); border-radius:9px; padding:0 12px; font:inherit; }
  input:focus, textarea:focus { outline:2px solid var(--soft); border-color:var(--brand); }
  #pc { font-family:ui-monospace, Consolas, monospace; letter-spacing:2px; text-transform:uppercase; }
  button { width:100%; height:44px; margin-top:20px; border:0; border-radius:10px; background:var(--brand); color:#fff; font:600 15px system-ui, sans-serif; cursor:pointer; }
  button:disabled { opacity:.6; cursor:default; }
  .error { color:var(--bad); font-size:14px; margin:12px 0 0; }
  .result { margin-top:16px; display:none; }
  .result h2 { font-size:15px; margin:0 0 4px; color:var(--ok); }
  .who { font-size:13px; color:var(--muted); margin:0 0 10px; }
  textarea { width:100%; height:120px; border:1px solid var(--line); border-radius:9px; padding:10px; font:12px/1.4 ui-monospace, Consolas, monospace; word-break:break-all; resize:none; }
  .secondary { background:#fff; color:var(--brand); border:1px solid var(--brand); margin-top:10px; }
</style>
</head>
<body>
<main>
  <h1>Rokhsa — clés d'activation <span class="ar">مفاتيح التفعيل</span></h1>
  <p class="lead">Une clé par PC, après paiement. Elle ne marche que sur le PC dont vous tapez le numéro.<span class="ar">مفتاح واحد لكل حاسوب بعد الدفع، ولا يعمل إلا على الحاسوب صاحب الرقم.</span></p>
  <form id="form" autocomplete="on">
    <label for="password">Mot de passe <span class="ar">كلمة السر</span></label>
    <input id="password" type="password" autocomplete="current-password" required>
    <label for="pc">Numéro du PC du client <span class="ar">رقم حاسوب الزبون</span></label>
    <input id="pc" placeholder="ABCDE-FGHJK" autocomplete="off" spellcheck="false" required>
    <label for="school">Nom de l'auto-école <span class="ar">اسم المدرسة</span></label>
    <input id="school" maxlength="80" autocomplete="off" required>
    <p class="error" id="error" hidden></p>
    <button id="go" type="submit">Créer la clé · إنشاء المفتاح</button>
  </form>
  <section class="result" id="result">
    <h2>Clé prête · المفتاح جاهز</h2>
    <p class="who" id="who"></p>
    <textarea id="key" readonly></textarea>
    <button class="secondary" id="copy" type="button">Copier la clé · نسخ المفتاح</button>
  </section>
</main>
<script>
  const $ = (id) => document.getElementById(id);
  const messages = {
    password: "Mot de passe incorrect. · كلمة السر خاطئة.",
    locked: "Trop d'essais. Réessayez dans 10 minutes. · محاولات كثيرة، أعد بعد 10 دقائق.",
    pc: "Numéro de PC incorrect : 10 lettres et chiffres, comme ABCDE-FGHJK. · رقم الحاسوب غير صحيح.",
    school: "Écrivez le nom de l'auto-école. · اكتب اسم المدرسة.",
  };
  $("form").addEventListener("submit", async (e) => {
    e.preventDefault();
    $("go").disabled = true;
    $("error").hidden = true;
    $("result").style.display = "none";
    try {
      const res = await fetch("/api/key", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ password: $("password").value, pc: $("pc").value, school: $("school").value }),
      });
      const data = await res.json();
      if (!res.ok) throw new Error(messages[data.error] || "Erreur. Réessayez. · خطأ، أعد المحاولة.");
      $("who").textContent = data.pc + " — " + data.school;
      $("key").value = data.key;
      $("result").style.display = "block";
    } catch (err) {
      $("error").textContent = err.message;
      $("error").hidden = false;
    } finally {
      $("go").disabled = false;
    }
  });
  $("copy").addEventListener("click", async () => {
    await navigator.clipboard.writeText($("key").value);
    $("copy").textContent = "Copiée ✓ · تم النسخ";
    setTimeout(() => ($("copy").textContent = "Copier la clé · نسخ المفتاح"), 2000);
  });
</script>
</body>
</html>`;

createServer(async (req, res) => {
  try {
    if (req.method === "POST" && req.url === "/api/key") return await issue(req, res);
    if (req.method === "GET" && (req.url === "/" || req.url?.startsWith("/?"))) {
      res.writeHead(200, {
        "Content-Type": "text/html; charset=utf-8",
        "X-Frame-Options": "DENY",
        "Cache-Control": "no-store",
      });
      return res.end(PAGE);
    }
    res.writeHead(404).end();
  } catch {
    json(res, 500, { error: "server" });
  }
}).listen(Number(process.env.PORT) || 8081, "0.0.0.0", () => {
  console.log(`[keygen] ready on port ${Number(process.env.PORT) || 8081}`);
});

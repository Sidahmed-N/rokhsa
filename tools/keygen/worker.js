// Rokhsa key generator: the page the seller uses to make activation keys.
//
// A school sends its PC number (shown on the app's activation screen) with
// its payment; the seller types it here and sends back the key. The key is
// that number signed with the seller's private Ed25519 key; the app checks it
// against the public half (src-tauri/src/license/key.rs — the format there and
// here must match).
//
// Runs on Cloudflare Workers (wrangler.toml): it never sleeps, so a key comes
// back at once. No dependencies: the Web Crypto API only.
//
// Secrets (`npx wrangler secret put <NAME>`, or the Worker's Settings page):
//   LICENSE_PRIVATE_KEY  the private key: the one line in
//                        %USERPROFILE%\.tauri\rokhsa-license.key on the owner's PC
//   KEYGEN_PASSWORD      the password whoever makes keys types on the page
//
// Every key made is written to the log (date, PC number): Workers → rokhsa-cles
// → Logs.

// The public half the app holds. A private key that does not match it would
// make keys no copy of the app accepts, so nothing is signed with one.
const PUBLIC_KEY = "RJLRLJGgD4Da7THmDGbTq8dChDocbyMxAuqdGi5jTX4=";

const encoder = new TextEncoder();
const sha256 = async (text) => new Uint8Array(await crypto.subtle.digest("SHA-256", encoder.encode(text)));

const base64url = (bytes) =>
  btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");

// The same rules as normalize_pc in key.rs: what a number read over the phone
// picks up is forgiven; a number whose last two characters do not match the
// first eight was typed wrong, and is refused before any key is made.
const ALPHABET = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

async function check(firstEight) {
  const hash = await sha256(`rokhsa-pc-check:${firstEight}`);
  const bits = (hash[0] << 2) | (hash[1] >> 6);
  return ALPHABET[bits >> 5] + ALPHABET[bits & 31];
}

export async function normalizePc(raw) {
  const digits = [...String(raw)]
    .filter((c) => !/\s/.test(c) && c !== "-")
    .map((c) => c.toUpperCase())
    .map((c) => (c === "O" ? "0" : c === "I" || c === "L" ? "1" : c))
    .join("");
  if (digits.length !== 10 || ![...digits].every((c) => ALPHABET.includes(c))) return null;
  if (digits.slice(8) !== (await check(digits.slice(0, 8)))) return null;
  return `${digits.slice(0, 5)}-${digits.slice(5)}`;
}

// The private key, imported once per Worker instance and checked against the
// app's public key.
let signer;
async function privateKey(env) {
  if (signer) return signer;
  const der = Uint8Array.from(atob(String(env.LICENSE_PRIVATE_KEY ?? "").trim()), (c) => c.charCodeAt(0));
  const key = await crypto.subtle.importKey("pkcs8", der, { name: "Ed25519" }, true, ["sign"]);
  const { x } = await crypto.subtle.exportKey("jwk", key);
  const publicB64 = btoa(atob(x.replace(/-/g, "+").replace(/_/g, "/")));
  if (publicB64 !== PUBLIC_KEY) throw new Error("LICENSE_PRIVATE_KEY is not the key the app checks against.");
  signer = key;
  return key;
}

async function makeKey(env, pc) {
  const issued = new Date().toISOString().slice(0, 10);
  const payload = encoder.encode(JSON.stringify({ pc, issued }));
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", await privateKey(env), payload));
  return `RKH1-${base64url(payload)}.${base64url(signature)}`;
}

// Wrong passwords: one second's wait each, and after ten in ten minutes this
// instance refuses everyone for ten minutes. Guessing is then hopeless.
let failures = [];
let lockedUntil = 0;

async function samePassword(given, expected) {
  const [a, b] = await Promise.all([sha256(given), sha256(expected)]);
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a[i] ^ b[i];
  return diff === 0;
}

const json = (status, value) =>
  new Response(JSON.stringify(value), {
    status,
    headers: { "Content-Type": "application/json; charset=utf-8", "Cache-Control": "no-store" },
  });

async function issue(request, env) {
  // Spaces around a password are never meant: a paste picks them up, in the
  // page or in Cloudflare's settings, and the right password reads as wrong.
  const expected = String(env.KEYGEN_PASSWORD ?? "").trim();
  if (expected.length < 8 || !env.LICENSE_PRIVATE_KEY) return json(500, { error: "setup" });
  if (Date.now() < lockedUntil) return json(429, { error: "locked" });
  let input;
  try {
    input = JSON.parse((await request.text()).slice(0, 10_000));
  } catch {
    return json(400, { error: "bad" });
  }
  if (!(await samePassword(String(input.password ?? "").trim(), expected))) {
    const now = Date.now();
    failures = failures.filter((t) => now - t < 10 * 60_000).concat(now);
    if (failures.length >= 10) lockedUntil = now + 10 * 60_000;
    await new Promise((r) => setTimeout(r, 1000));
    return json(401, { error: "password" });
  }
  const pc = await normalizePc(input.pc ?? "");
  if (!pc) return json(400, { error: "pc" });

  let key;
  try {
    key = await makeKey(env, pc);
  } catch (e) {
    console.error(String(e));
    return json(500, { error: "setup" });
  }
  console.log(`[key] ${new Date().toISOString()} pc=${pc}`);
  return json(200, { key, pc });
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
  .who { font:13px ui-monospace, Consolas, monospace; color:var(--muted); margin:0 0 10px; }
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
    pc: "Ce numéro de PC est faux : une lettre ou un chiffre a été mal recopié. Redemandez-le au client. · رقم الحاسوب خاطئ: حرف أو رقم نُقل بشكل غير صحيح. اطلبه من الزبون مرة أخرى.",
    setup: "Le générateur est mal configuré. · المولد غير مضبوط.",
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
        body: JSON.stringify({ password: $("password").value, pc: $("pc").value }),
      });
      const data = await res.json();
      if (!res.ok) throw new Error(messages[data.error] || "Erreur. Réessayez. · خطأ، أعد المحاولة.");
      $("who").textContent = data.pc;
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

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (request.method === "POST" && url.pathname === "/api/key") return issue(request, env);
    if (request.method === "GET" && url.pathname === "/") {
      return new Response(PAGE, {
        headers: {
          "Content-Type": "text/html; charset=utf-8",
          "X-Frame-Options": "DENY",
          "Cache-Control": "no-store",
        },
      });
    }
    return new Response("Not found", { status: 404 });
  },
};

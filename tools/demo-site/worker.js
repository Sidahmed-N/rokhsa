/**
 * The online demo's website. Cloudflare serves the app's own screens
 * (`npm run build:demo`) and this worker passes their commands to the engine,
 * demo_server, which runs the app's own Rust on Render.
 *
 * Why two places: the engine is a real program with a database, which the
 * free Cloudflare plan cannot run. Render's free plan can, but it sleeps and
 * shows its own English page while waking. Behind this worker nobody sees it:
 * an engine that does not answer in JSON is reported as "demo.waking", and the
 * screens show Rokhsa's own waiting page (src/components/DemoGate.tsx).
 */

const waking = () =>
  Response.json({ code: "demo.waking", message: "demo.waking" }, { status: 503 });

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (!url.pathname.startsWith("/api/")) return env.ASSETS.fetch(request);
    if (request.method !== "POST") return new Response(null, { status: 405 });

    const headers = new Headers({ "content-type": "application/json" });
    const cookie = request.headers.get("cookie");
    if (cookie) headers.set("cookie", cookie);

    let answer;
    try {
      answer = await fetch(env.ENGINE + url.pathname, {
        method: "POST",
        headers,
        body: await request.text(),
        redirect: "manual",
      });
    } catch {
      return waking();
    }
    // Only the engine answers in JSON; anything else is Render's own page.
    if (!answer.headers.get("content-type")?.startsWith("application/json")) return waking();
    return new Response(answer.body, answer);
  },

  async scheduled(_event, env) {
    await fetch(env.ENGINE + "/", { signal: AbortSignal.timeout(25_000) }).catch(() => {});
  },
};

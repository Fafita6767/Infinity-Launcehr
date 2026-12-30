// Servidor de instancias (Node 20+, sin dependencias). ADMIN_UUID=tu_uuid node server.mjs
import http from "node:http";
import fs from "node:fs";
import crypto from "node:crypto";
import { status } from "./ping.mjs";
let ADMIN = (process.env.ADMIN_UUID ?? "").replaceAll("-", "").toLowerCase();
const PORT = process.env.PORT ?? 8787;
fs.mkdirSync("data/files", { recursive: true });
fs.mkdirSync("data/backups", { recursive: true });
// Si el archivo está dañado se recupera la copia más reciente; nunca se arranca vacío por error.
function load(name, empty) {
  const files = [`data/${name}.json`, ...fs.readdirSync("data/backups").filter(f => f.startsWith(`${name}-`)).sort().reverse().map(f => `data/backups/${f}`)].filter(f => fs.existsSync(f));
  for (const f of files) { try { return JSON.parse(fs.readFileSync(f)); } catch { console.error(`Dañado: ${f}`); } }
  if (files.length) throw new Error(`No se puede leer ${name}.json ni sus copias`);
  return empty;
}
const db = load("db", []), extra = load("extra", { users: {}, news: [] });
const copied = {};
function write(name, value) {
  fs.writeFileSync(`data/${name}.tmp`, JSON.stringify(value, null, 2));
  fs.renameSync(`data/${name}.tmp`, `data/${name}.json`);
  if (Date.now() - (copied[name] ?? 0) < 36e5) return;
  copied[name] = Date.now();
  fs.copyFileSync(`data/${name}.json`, `data/backups/${name}-${Date.now()}.json`);
  for (const f of fs.readdirSync("data/backups").filter(f => f.startsWith(`${name}-`)).sort().slice(0, -24)) fs.unlinkSync(`data/backups/${f}`);
}
// Admin por defecto: la primera cuenta que entra queda fijada en data/admin.txt.
if (!ADMIN && fs.existsSync("data/admin.txt")) ADMIN = fs.readFileSync("data/admin.txt", "utf8").trim();
const save = () => write("db", db), saveExtra = () => write("extra", extra);
const hits = new Map();
function limit(req) {
  const ip = (process.env.TRUST_PROXY && req.headers["x-forwarded-for"]?.split(",").pop().trim()) || req.socket.remoteAddress;
  const h = hits.get(ip)?.until > Date.now() ? hits.get(ip) : { n: 0, until: Date.now() + 6e4 };
  hits.set(ip, h);
  if (++h.n > 60) fail(429, "Demasiadas peticiones; espera un minuto");
}
setInterval(() => { const now = Date.now(); for (const [m, until] of [[hits, v => v.until], [challenges, v => v], [sessions, v => v.until], [tries, v => v.until], [adminTries, v => v.until]]) for (const [k, v] of m) if (until(v) < now) m.delete(k); }, 6e4).unref();
// Solo se guarda el hash SHA-256 del código de admin, nunca el código.
const ADMIN_HASH = "d2d1f7b5f101d9ac301249f69e89f42f6730711e593ca26d94315448f0cbb24b";
const tries = new Map(), adminTries = new Map(), challenges = new Map(), sessions = new Map();
const rand = n => crypto.randomBytes(n).toString("hex");
const fail = (status, message) => { throw Object.assign(new Error(message), { status }); };
async function body(req, max) {
  const parts = []; let size = 0;
  for await (const c of req) { if ((size += c.length) > max) fail(413, "Archivo demasiado grande"); parts.push(c); }
  return Buffer.concat(parts);
}
const json = async req => JSON.parse((await body(req, 65536)).toString() || "{}");
const view = (i, admin) => ({ ...i, members: undefined, code: admin ? i.code : undefined });

const https = u => { try { return new URL(u).protocol === "https:"; } catch { return false; } };
function meta({ name, version, loader, loaderVersion = "", ip = "", autoJoin, public: pub, description, video, links }) {
  if (!name?.trim() || !/^\d+(\.\d+){1,2}$/.test(version)) fail(400, "Nombre o versión no válidos");
  if (!["Fabric", "Forge"].includes(loader) || !/^[\w.+-]{0,30}$/.test(loaderVersion)) fail(400, "Cargador no válido");
  if (!/^([\w.-]+(:\d{1,5})?)?$/.test(ip)) fail(400, "IP no válida");
  if (video && !https(video)) fail(400, "El video debe ser un enlace https");
  const list = (Array.isArray(links) ? links : []).slice(0, 6);
  if (!list.every(l => l.label && https(l.url))) fail(400, "Cada enlace necesita nombre y dirección https");
  return { name: name.trim().slice(0, 40), version, loader, loaderVersion, ip, autoJoin: !!autoJoin, public: !!pub, description: String(description ?? "").slice(0, 600), video: video || "",
    links: list.map(l => ({ label: String(l.label).slice(0, 24), url: l.url })) };
}
async function route(req) {
  const url = new URL(req.url, "http://x"), [a, b, c, d] = url.pathname.split("/").slice(1);
  const m = req.method;
  if (a === "challenge" || a === "verify") limit(req);
  if (m === "POST" && a === "challenge") { const id = rand(20); challenges.set(id, Date.now() + 60000); return { serverId: id }; }
  if (m === "POST" && a === "verify") {
    const { username, serverId } = await json(req);
    if (!(challenges.get(serverId) > Date.now())) fail(401, "Reto caducado");
    challenges.delete(serverId);
    // Mojang confirma la identidad; el token de Minecraft nunca llega a este servidor.
    const r = await fetch(`https://sessionserver.mojang.com/session/minecraft/hasJoined?username=${encodeURIComponent(username)}&serverId=${serverId}`, { signal: AbortSignal.timeout(10000) });
    if (r.status !== 200) fail(401, "Cuenta no verificada");
    const { id } = await r.json();
    if (!ADMIN) { ADMIN = id; fs.writeFileSync("data/admin.txt", id); console.log(`Administrador fijado: ${username}`); }
    if (extra.users[id]?.banned) fail(403, "Tu cuenta está bloqueada en este servidor");
    extra.users[id] = { ...extra.users[id], name: username, lastSeen: Date.now(), banned: false }; saveExtra();
    const token = rand(32), admin = id === ADMIN || !!extra.users[id].admin;
    sessions.set(token, { uuid: id, until: Date.now() + 36e5 });
    return { token, admin };
  }
  // Los mods se sirven por hash: solo lo conoce quien puede ver la instancia.
  if (m === "GET" && a === "files" && /^[0-9a-f]{40}$/.test(b) && fs.existsSync(`data/files/${b}`)) return fs.readFileSync(`data/files/${b}`);
  const s = sessions.get(req.headers.authorization?.slice(7));
  if (!s || s.until < Date.now()) fail(401, "Sesión caducada");
  s.admin = s.uuid === ADMIN || !!extra.users[s.uuid]?.admin; // quitar el rol surte efecto al instante
  const mine = i => ({ ...view(i, s.admin), myMinutes: extra.users[s.uuid]?.minutes?.[i.id] ?? 0 });
  const can = i => s.admin || i.public || i.members.includes(s.uuid);
  if (m === "GET" && a === "instances" && !b) return db.filter(can).map(mine);
  if (m === "GET" && a === "instances" && c === "status") { const i = db.find(x => x.id === b && can(x)) ?? fail(404, "No existe"); return i.ip ? status(i.ip) : { online: false }; }
  if (m === "POST" && a === "playtime") {
    const { id, minutes } = await json(req), u = extra.users[s.uuid];
    if (!u || !(id === "infinity" || db.some(x => x.id === id && can(x)))) fail(404, "No existe");
    if (!(Number.isInteger(minutes) && minutes > 0 && minutes <= 1440)) fail(400, "Tiempo no válido");
    u.minutes = { ...u.minutes, [id]: (u.minutes?.[id] ?? 0) + minutes }; saveExtra(); return {};
  }
  if (m === "GET" && a === "instances") { const i = db.find(x => x.id === b && can(x)); return i ? view(i, s.admin) : fail(404, "No existe"); }
  if (m === "POST" && a === "redeem") {
    const t = tries.get(s.uuid);
    const fails = t?.until > Date.now() ? t : { n: 0, until: Date.now() + 6e5 };
    if (fails.n >= 5) fail(429, "Demasiados intentos; espera 10 minutos");
    const { code } = await json(req);
    if (!db.some(x => x.code === String(code).trim().toUpperCase())) { fails.n++; tries.set(s.uuid, fails); }
    const i = db.find(x => x.code === String(code).trim().toUpperCase()) ?? fail(404, "Código no válido");
    if (!i.members.includes(s.uuid)) { i.members.push(s.uuid); save(); }
    return view(i, false);
  }
  if (m === "POST" && a === "admin-claim") {
    const t = adminTries.get(s.uuid);
    const fails = t?.until > Date.now() ? t : { n: 0, until: Date.now() + 6e5 };
    if (fails.n >= 5) fail(429, "Demasiados intentos; espera 10 minutos");
    const { code } = await json(req);
    if (crypto.createHash("sha256").update(String(code).trim()).digest("hex") !== ADMIN_HASH) { fails.n++; adminTries.set(s.uuid, fails); fail(403, "Código no válido"); }
    extra.users[s.uuid].admin = true; saveExtra(); return { admin: true };
  }
  if (m === "GET" && a === "news") return extra.news;
  if (!s.admin) fail(403, "Solo el administrador");
  if (a === "news") {
    if (m === "POST") {
      const { title, text, urgent } = await json(req);
      if (!title?.trim()) fail(400, "Falta el título");
      extra.news = [{ id: rand(6), title: title.trim().slice(0, 80), text: String(text ?? "").slice(0, 800), urgent: !!urgent, date: Date.now() }, ...extra.news].slice(0, 20);
    } else if (m === "DELETE") extra.news = extra.news.filter(n => n.id !== b);
    saveExtra(); return extra.news;
  }
  if (a === "users") {
    if (m === "GET") return Object.entries(extra.users).map(([uuid, u]) => ({ uuid, ...u, admin: uuid === ADMIN || !!u.admin, owner: uuid === ADMIN, total: Object.values(u.minutes ?? {}).reduce((x, y) => x + y, 0), instances: db.filter(i => i.members.includes(uuid)).map(({ id, name }) => ({ id, name, minutes: u.minutes?.[id] ?? 0 })) })).sort((x, y) => y.lastSeen - x.lastSeen);
    const u = extra.users[b] ?? fail(404, "No existe");
    if (m === "POST" && c === "admin") {
      if (s.uuid !== ADMIN) fail(403, "Solo el administrador principal puede dar o quitar admin");
      u.admin = !!(await json(req)).admin; saveExtra();
    }
    if (m === "POST" && c === "ban" && b !== ADMIN && (!u.admin || s.uuid === ADMIN)) {
      u.banned = !!(await json(req)).banned; if (u.banned) u.admin = false; saveExtra();
      if (u.banned) for (const [k, v] of sessions) if (v.uuid === b) sessions.delete(k);
    }
    if (m === "DELETE" && c === "instances") { const i = db.find(x => x.id === d); if (i) { i.members = i.members.filter(x => x !== b); save(); } }
    return {};
  }
  if (m === "POST" && c === "code") { const i = db.find(x => x.id === b) ?? fail(404, "No existe"); i.code = rand(4).toUpperCase(); i.members = []; save(); return view(i, true); }
  if (m === "POST" && a === "instances") {
    const data = meta(await json(req));
    if (!b) { const i = { id: `srv-${rand(6)}`, ...data, background: "", code: rand(4).toUpperCase(), members: [], mods: [] }; db.push(i); save(); return view(i, true); }
    const i = db.find(x => x.id === b) ?? fail(404, "No existe");
    Object.assign(i, data); save(); return view(i, true);
  }
  const i = db.find(x => x.id === b) ?? fail(404, "No existe");
  if (m === "DELETE" && !c) { db.splice(db.indexOf(i), 1); save(); return {}; }
  if (m === "DELETE" && c === "content") { i.mods = []; i.files = []; save(); return view(i, true); }
  if (m === "PUT" && c === "files" && d) {
    const path = decodeURIComponent(d);
    if (path.includes("\\") || path.includes(":") || path.split("/").some(p => !p || p === "..")) fail(400, "Ruta no válida");
    const data = await body(req, 100e6), sha1 = crypto.createHash("sha1").update(data).digest("hex");
    fs.writeFileSync(`data/files/${sha1}`, data);
    i.files = [...(i.files ?? []).filter(x => x.path !== path), { path, sha1 }]; save(); return view(i, true);
  }
  if (m === "PUT" && c === "background") {
    const data = await body(req, 8e6);
    i.background = crypto.createHash("sha1").update(data).digest("hex");
    fs.writeFileSync(`data/files/${i.background}`, data); save(); return view(i, true);
  }
  if (c === "mods" && d) {
    const name = decodeURIComponent(d);
    if (!/^[^\/\\:*?"<>|]+\.jar$/.test(name)) fail(400, "Nombre de mod no válido");
    i.mods = i.mods.filter(x => x.name !== name);
    if (m === "PUT") {
      const data = await body(req, 100e6), sha1 = crypto.createHash("sha1").update(data).digest("hex");
      fs.writeFileSync(`data/files/${sha1}`, data); i.mods.push({ name, sha1 });
    }
    save(); return view(i, true);
  }
  fail(404, "Ruta desconocida");
}
if (!ADMIN) console.warn("La primera cuenta que entre será el administrador: entra tú antes de compartir la dirección");
const server = http.createServer(async (req, res) => {
  try {
    const out = await route(req);
    res.end(Buffer.isBuffer(out) ? out : JSON.stringify(out));
  } catch (e) { if (!e.status) console.error(new Date().toISOString(), req.method, req.url, e); res.writeHead(e.status ?? 500).end(JSON.stringify({ error: e.status ? e.message : "Error interno" })); }
});
server.requestTimeout = 120000;
server.listen(PORT, () => console.log(`Puerto ${PORT}`));

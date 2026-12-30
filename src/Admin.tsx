import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { desktop } from "./api";
import { time } from "./Online";

interface News { id: string; title: string; text: string; urgent: boolean; date: number }
interface User { uuid: string; name: string; lastSeen: number; banned: boolean; admin: boolean; owner: boolean; total: number; instances: { id: string; name: string; minutes: number }[] }
const call = <T,>(method: string, path: string, body?: object) => invoke<T>("server_call", { method, path, body });

export function Board() {
  const [news, setNews] = useState<News[]>([]);
  useEffect(() => { if (desktop) call<News[]>("GET", "news").then(setNews).catch(() => {}); }, []);
  return <>{news.slice(0, 3).map(n => <div key={n.id} className={n.urgent ? "news urgent" : "news"}>
    <b>{n.title}</b> <small>{new Date(n.date).toLocaleDateString()}</small><div>{n.text}</div>
  </div>)}</>;
}

export function Panel() {
  const [users, setUsers] = useState<User[]>([]);
  const [news, setNews] = useState<News[]>([]);
  const [form, setForm] = useState({ title: "", text: "", urgent: false });
  const [q, setQ] = useState("");
  const [note, setNote] = useState("");
  const load = async () => { setUsers(await call<User[]>("GET", "users")); setNews(await call<News[]>("GET", "news")); };
  const run = async (job: () => Promise<unknown>) => { setNote(""); try { await job(); await load(); } catch (e) { setNote(String(e)); } };
  useEffect(() => { run(async () => {}); }, []);
  return <>
    <h2>Avisos</h2>
    <div className="form">
      <input placeholder="Título" aria-label="Título" value={form.title} onChange={e => setForm({ ...form, title: e.target.value })} />
      <textarea placeholder="Texto" aria-label="Texto" rows={3} value={form.text} onChange={e => setForm({ ...form, text: e.target.value })} />
      <label className="row"><input type="checkbox" checked={form.urgent} onChange={e => setForm({ ...form, urgent: e.target.checked })} />Urgente</label>
      <button onClick={() => run(async () => { await call("POST", "news", form); setForm({ title: "", text: "", urgent: false }); })}>Publicar</button>
      {news.map(n => <button key={n.id} onClick={() => run(() => call("DELETE", `news/${n.id}`))}>Borrar “{n.title}”</button>)}
    </div>
    <h2>Cuentas ({users.length})</h2>
    <input placeholder="Buscar jugador" aria-label="Buscar" value={q} onChange={e => setQ(e.target.value)} />
    <p role="status">{note}</p>
    <div className="grid">{users.filter(u => u.name.toLowerCase().includes(q.toLowerCase())).map(u => <div key={u.uuid} className="card">
      <b>{u.name}{u.admin && " (admin)"}{u.banned && " (bloqueado)"}</b>
      <small>Última conexión: {new Date(u.lastSeen).toLocaleString()}</small>
      <small>Jugado en total: {time(u.total)}</small>
      {u.instances.map(i => <button key={i.id} onClick={() => run(() => call("DELETE", `users/${u.uuid}/instances/${i.id}`))}>Quitar de {i.name} ({time(i.minutes)})</button>)}
      {!u.owner && !u.banned && <button onClick={() => run(() => call("POST", `users/${u.uuid}/admin`, { admin: !u.admin }))}>{u.admin ? "Quitar admin" : "Hacer admin"}</button>}
      {!u.owner && <button onClick={() => run(() => call("POST", `users/${u.uuid}/ban`, { banned: !u.banned }))}>{u.banned ? "Desbloquear" : "Bloquear"}</button>}
    </div>)}</div>
  </>;
}

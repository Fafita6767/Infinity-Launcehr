import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { desktop } from "./api";

export interface Remote { id: string; name: string; version: string; ip?: string; autoJoin?: boolean; myMinutes?: number; loader?: "Fabric" | "Forge"; loaderVersion?: string; public: boolean; code?: string; mods: { name: string }[];
  description?: string; video?: string; background?: string; links?: { label: string; url: string }[] }
const call = <T,>(method: string, path: string, body?: object, file?: number[]) => invoke<T>("server_call", { method, path, body, file });

export function Skins() {
  const [file, setFile] = useState<File>();
  const [slim, setSlim] = useState(false);
  const [note, setNote] = useState("");
  const [url, setUrl] = useState("");
  const pick = (f?: File) => { setFile(f); setUrl(f ? URL.createObjectURL(f) : ""); };
  const run = async (job: () => Promise<unknown>) => {
    if (!desktop) return setNote("Solo disponible en la app de escritorio.");
    setNote("Enviando…");
    try { await job(); setNote("Skin actualizada."); window.dispatchEvent(new Event("skin")); } catch (e) { setNote(String(e)); }
  };
  return <div className="form">
    <h2>Skin</h2>
    <input type="file" accept="image/png" aria-label="Archivo de skin" onChange={e => pick(e.target.files?.[0])} />
    {url && <img src={url} alt="Textura elegida" width={256} style={{ imageRendering: "pixelated" }} />}
    <label className="row"><input type="checkbox" checked={slim} onChange={e => setSlim(e.target.checked)} />Brazos finos (Alex)</label>
    <div className="row">
      <button disabled={!file} onClick={() => run(async () => invoke("skin_upload", { png: Array.from(new Uint8Array(await file!.arrayBuffer())), slim }))}>Subir skin</button>
      <button onClick={() => run(() => invoke("skin_reset"))}>Restaurar la original</button>
    </div>
    <p role="status">{note}</p>
  </div>;
}

const bytes = async (f: File) => Array.from(new Uint8Array(await f.arrayBuffer()));
const empty = { id: "", name: "", version: "1.21.1", loader: "Fabric", loaderVersion: "", ip: "", autoJoin: false, public: false, description: "", video: "", links: "" };

export function Shared({ admin, list, base, onChange, onPlay }: { admin: boolean; list: Remote[]; base: string; onChange(): Promise<void>; onPlay(id: string): void }) {
  const [code, setCode] = useState("");
  const [form, setForm] = useState(empty);
  const [note, setNote] = useState("");
  const set = (p: Partial<typeof empty>) => setForm(f => ({ ...f, ...p }));
  const run = async (job: () => Promise<unknown>) => {
    setNote("Un momento…");
    try { await job(); await onChange(); setNote(""); } catch (e) { setNote(String(e)); }
  };
  useEffect(() => { if (!desktop) return; const s = listen<string>("step", e => setNote(e.payload)); return () => { s.then(off => off()); }; }, []);
  const save = () => run(async () => {
    const links = form.links.split("\n").filter(l => l.trim()).map(l => { const [label, url] = l.split("|"); return { label: label.trim(), url: url?.trim() }; });
    await call("POST", form.id ? `instances/${form.id}` : "instances", { ...form, links });
    setForm(empty);
  });
  const upload = (id: string, files: File[]) => run(async () => {
    for (const f of files) await call("PUT", `instances/${id}/mods/${encodeURIComponent(f.name)}`, undefined, await bytes(f));
  });
  return <>
    <h2>Instancias</h2>
    <div className="row">
      <input placeholder="Código de instancia" aria-label="Código" value={code} onChange={e => setCode(e.target.value)} />
      <button onClick={() => run(async () => { await call("POST", "redeem", { code }); setCode(""); })}>Unirme</button>
    </div>
    <p role="status">{note}</p>
    {admin && <div className="form editor">
      <b>{form.id ? "Editar instancia" : "Nueva instancia"}</b>
      <input placeholder="Título" aria-label="Título" value={form.name} onChange={e => set({ name: e.target.value })} />
      <textarea placeholder="Descripción" aria-label="Descripción" rows={3} value={form.description} onChange={e => set({ description: e.target.value })} />
      <input placeholder="Video (https; .mp4 se reproduce de fondo)" aria-label="Video" value={form.video} onChange={e => set({ video: e.target.value })} />
      <textarea placeholder={"Enlaces, uno por línea: Discord | https://..."} aria-label="Enlaces" rows={3} value={form.links} onChange={e => set({ links: e.target.value })} />
      <input placeholder="IP del servidor (opcional, muestra su estado)" aria-label="IP" value={form.ip} onChange={e => set({ ip: e.target.value })} />
      <label className="row"><input type="checkbox" checked={form.autoJoin} disabled={!form.ip} onChange={e => set({ autoJoin: e.target.checked })} />Entrar directo al servidor al jugar (1.20+)</label>
      <div className="row">
        <input aria-label="Versión de Minecraft" value={form.version} onChange={e => set({ version: e.target.value })} />
        <select aria-label="Cargador" value={form.loader} onChange={e => set({ loader: e.target.value, loaderVersion: "" })}><option>Fabric</option><option>Forge</option></select>
        <input placeholder="Versión del cargador (auto)" aria-label="Versión del cargador" value={form.loaderVersion} onChange={e => set({ loaderVersion: e.target.value })} />
        <label className="row"><input type="checkbox" checked={form.public} onChange={e => set({ public: e.target.checked })} />Pública</label>
        <button onClick={save}>{form.id ? "Guardar" : "Crear"}</button>
        {form.id && <button onClick={() => setForm(empty)}>Cancelar</button>}
      </div>
    </div>}
    <div className="grid">{list.map(i => <div key={i.id} className="card">
      {i.background && <img className="thumb" src={`${base}/files/${i.background}`} alt="" />}
      <b>{i.name}</b>
      <span>{i.version} {i.loader ?? "Fabric"}, {i.public ? "pública" : "privada"}, {i.mods.length} mods</span>
      <button onClick={() => onPlay(i.id)}>Ver y jugar</button>
      {admin && <>
        <small>Código: {i.code}</small>
        <button onClick={() => setForm({ ...empty, ...i, links: (i.links ?? []).map(l => `${l.label} | ${l.url}`).join("\n") })}>Editar</button>
        <label>Fondo (imagen, máx. 8 MB)<input type="file" accept="image/*" onChange={e => { const f = e.target.files?.[0]; if (f) run(async () => call("PUT", `instances/${i.id}/background`, undefined, await bytes(f))); }} /></label>
        <label>Importar .zip o .mrpack (reemplaza el contenido)<input type="file" accept=".zip,.mrpack" onChange={e => { const f = e.target.files?.[0]; if (f) run(async () => invoke("import_zip", new Uint8Array(await f.arrayBuffer()), { headers: { id: i.id } })); }} /></label>
        <button onClick={() => run(() => call("POST", `instances/${i.id}/code`))}>Nuevo código (expulsa a todos)</button>
        <label>Subir mods<input type="file" accept=".jar" multiple onChange={e => upload(i.id, Array.from(e.target.files ?? []))} /></label>
        {i.mods.map(m => <button key={m.name} onClick={() => run(() => call("DELETE", `instances/${i.id}/mods/${encodeURIComponent(m.name)}`))}>Quitar {m.name}</button>)}
        <button onClick={() => run(() => call("DELETE", `instances/${i.id}`))}>Borrar instancia</button>
      </>}
    </div>)}</div>
  </>;
}

/** Cara de la skin: capa base (8,8) y sombrero (40,8). */
export function Head() {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    if (!desktop) return;
    const draw = () => invoke<string | null>("skin_url").then(url => {
      if (!url) return;
      const img = new Image();
      img.onload = () => {
        const g = ref.current?.getContext("2d");
        if (!g) return;
        g.clearRect(0, 0, 8, 8);
        for (const x of [8, 40]) g.drawImage(img, x, 8, 8, 8, 0, 0, 8, 8);
      };
      img.src = url;
    }).catch(() => {});
    draw();
    window.addEventListener("skin", draw);
    return () => window.removeEventListener("skin", draw);
  }, []);
  return <canvas ref={ref} className="head" width={8} height={8} aria-label="Tu skin" />;
}

export const time = (m = 0) => m < 60 ? `${m} min` : `${Math.floor(m / 60)} h ${m % 60} min`;

export function Status({ id }: { id: string }) {
  const [s, setS] = useState<{ online: boolean; players?: number; max?: number }>();
  useEffect(() => {
    setS(undefined);
    let alive = true;
    const check = () => call<{ online: boolean; players?: number; max?: number }>("GET", `instances/${id}/status`).then(v => alive && setS(v)).catch(() => {});
    check();
    const t = setInterval(check, 30000);
    return () => { alive = false; clearInterval(t); };
  }, [id]);
  return <p role="status">{!s ? "Consultando servidor…" : s.online ? `🟢 En línea: ${s.players}/${s.max} jugadores` : "🔴 Servidor apagado"}</p>;
}

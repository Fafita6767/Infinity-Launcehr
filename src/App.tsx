import { useEffect, useRef, useState } from "react";
import * as api from "./api";
import { Board, Panel } from "./Admin";
import { invoke } from "@tauri-apps/api/core";
import { Shared, Skins, Status, time, type Remote } from "./Online";
import type { Instance, Level, LogLine, Phase, Settings } from "./api";

const tabs = ["Jugar", "Instancias", "Skin", "Ajustes", "Consola", "Admin"] as const;
const label: Record<Phase, string> = { ready: "Jugar", verifying: "Verificando…", downloading: "Descargando…", running: "En partida" };
const defaults: Settings = { ramMb: 4096, javaPath: "", jvmArgs: "-XX:+UseG1GC", width: 1280, height: 720, fullscreen: false };

function loadSettings(): Settings {
  try { return { ...defaults, ...JSON.parse(localStorage.getItem("settings") ?? "{}") }; } catch { return defaults; }
}

export default function App({ user, offline, onSignOut }: { user: string; offline: boolean; onSignOut(): void }) {
  const [tab, setTab] = useState<(typeof tabs)[number]>("Jugar");
  const [list, setList] = useState<Instance[]>([]);
  const [id, setId] = useState("");
  const [settings, setSettings] = useState(loadSettings);
  const [logs, setLogs] = useState<LogLine[]>([]);
  const [phase, setPhase] = useState<Phase>("ready");
  const [progress, setProgress] = useState(0);
  const timer = useRef<number>();
  const [admin, setAdmin] = useState(false);
  const [note, setNote] = useState("");
  const [remotes, setRemotes] = useState<Remote[]>([]);
  const [base, setBase] = useState("");
  const [step, setStep] = useState("");
  const refresh = async () => {
    const local = await api.listInstances();
    if (!api.desktop) return setList(local);
    // El servidor de instancias verifica la identidad con Mojang: sin Premium solo hay instancias de este equipo.
    if (offline) return setList(local);
    try {
      setAdmin(await invoke<boolean>("is_admin"));
      setBase(await invoke<string>("server_url"));
      const remote = await invoke<Remote[]>("server_call", { method: "GET", path: "instances" });
      setRemotes(remote);
      setList([local[0], ...remote.map(r => ({ id: r.id, name: r.name, version: r.version, loader: r.loader ?? ("Fabric" as const), mods: r.mods.length, lastPlayed: "Nunca" }))]);
      setNote("");
    } catch (e) { setList([local[0]]); setNote(String(e)); }
  };
  const active = list.find(i => i.id === id) ?? list[0];

  const log = (level: Level, text: string) =>
    setLogs(l => [...l.slice(-1999), { time: new Date().toLocaleTimeString(), level, text }]);

  useEffect(() => {
    refresh().catch(e => log("ERROR", String(e)));
    if (!api.desktop) return () => clearInterval(timer.current);
    const subs = [
      import("@tauri-apps/api/event").then(m => m.listen<string>("step", e => setStep(e.payload))),
      api.onLog(l => setLogs(x => [...x.slice(-1999), l])),
      api.onPhase(p => { setPhase(p.phase); setProgress(p.progress); if (p.phase === "ready") setTimeout(refresh, 3000); }),
    ];
    return () => subs.forEach(s => s.then(off => off()));
  }, []);
  useEffect(() => { try { localStorage.setItem("settings", JSON.stringify(settings)); } catch { /* sin almacenamiento */ } }, [settings]);

  async function play() {
    if (!active || phase !== "ready") return;
    if (api.desktop) {
      setPhase("verifying");
      try { await api.launch(active.id, settings); }
      catch (e) { log("ERROR", String(e)); setPhase("ready"); setTab("Consola"); }
      return;
    }
    // Vista previa en navegador: simula los estados, no abre Minecraft.
    log("INFO", `[demo] Preparando ${active.name}`);
    let p = 0;
    timer.current = window.setInterval(() => {
      p += 4;
      setProgress(p % 100);
      setPhase(p < 40 ? "verifying" : p < 100 ? "downloading" : "running");
      if (p >= 100) {
        clearInterval(timer.current);
        log("WARN", "[demo] Sin proceso real");
        timer.current = window.setTimeout(() => setPhase("ready"), 2000);
      }
    }, 100);
  }

  const busy = phase === "verifying" || phase === "downloading";
  const info = remotes.find(r => r.id === active?.id);
  const movie = /\.(mp4|webm)(\?|$)/i.test(info?.video ?? "");
  const open = (url: string) => invoke("open_link", { url }).catch(e => log("ERROR", String(e)));
  return (
    <div className="shell">
      <nav aria-label="Principal">
        <strong>Infinity Studio</strong>
        {tabs.filter(t => t !== "Admin" || admin).map(t => <button key={t} aria-current={tab === t ? "page" : undefined} onClick={() => setTab(t)}>{t === "Ajustes" ? "⚙ Ajustes" : t}</button>)}
        {!api.desktop && <small>Vista de demostración</small>}
      </nav>
      <main key={tab}>
        {tab === "Jugar" && (active ? <>
          {!offline && <Board />}
          <section className="hero" style={info?.background ? { backgroundImage: `url(${base}/files/${info.background})`, backgroundSize: "cover", backgroundPosition: "center" } : undefined}>
            {movie && <video key={info!.video} src={info!.video} autoPlay muted loop playsInline />}
            <div className="info">
              <h1>{active.name}</h1>
              <p>Minecraft {active.version} con {active.loader}, {active.mods} mods</p>
              {info?.ip && <Status id={info.id} />}
              {!!info?.myMinutes && <p>Has jugado {time(info.myMinutes)}</p>}
              {info?.description && <p className="desc">{info.description}</p>}
              <div className="row">
                {info?.video && !movie && <button onClick={() => open(info.video!)}>▶ Ver video</button>}
                {api.desktop && <button disabled={phase !== "ready"} onClick={() => invoke("repair", { id: active.id }).then(() => log("INFO", "Reparada: se volverá a descargar al jugar")).catch(e => log("ERROR", String(e)))}>Reparar</button>}
                {info?.links?.map(l => <button key={l.url} onClick={() => open(l.url)}>{l.label}</button>)}
              </div>
            </div>
          </section>
          <div className="playbar">
            <select aria-label="Instancia" value={active.id} disabled={phase !== "ready"} onChange={e => setId(e.target.value)}>
              {list.map(i => <option key={i.id} value={i.id}>{i.name} ({i.version})</option>)}
            </select>
            <button className="play" disabled={phase !== "ready"} onClick={play}>{label[phase]}</button>
          </div>
          {busy && <div role="status"><progress max={100} value={progress} /><small>{step || label[phase]}{phase === "downloading" && ` (${progress}%)`}</small></div>}
        </> : <p>No hay instancias. Crea una en la pestaña Instancias.</p>)}
        {tab === "Instancias" && (offline ? <PremiumOnly title="Instancias" text="Las instancias compartidas requieren una cuenta Premium, porque el servidor comprueba la identidad de cada jugador. Las instancias de este equipo siguen disponibles en Jugar." /> : <><Shared admin={admin} list={remotes} base={base} onChange={refresh} onPlay={i => { setId(i); setTab("Jugar"); }} />{note && <p role="alert">{note}</p>}</>)}
        {tab === "Admin" && admin && <Panel />}
        {tab === "Skin" && (offline ? <PremiumOnly title="Skin" text="Cambiar la skin usa la API oficial de Minecraft y requiere una cuenta Premium." /> : <Skins />)}
        {tab === "Ajustes" && <Config s={settings} set={p => setSettings(s => ({ ...s, ...p }))} user={user} offline={offline} onSignOut={onSignOut} running={phase !== "ready"} admin={admin} onAdmin={refresh} />}
        {tab === "Consola" && <Console logs={logs} />}
      </main>
    </div>
  );
}

function PremiumOnly({ title, text }: { title: string; text: string }) {
  return <div className="form"><h2>{title}</h2><p>{text}</p></div>;
}

function Config({ s, set, user, offline, onSignOut, running, admin, onAdmin }: { s: Settings; set(p: Partial<Settings>): void; user: string; offline: boolean; onSignOut(): void; running: boolean; admin: boolean; onAdmin(): Promise<unknown> }) {
  const [code, setCode] = useState("");
  const [codeNote, setCodeNote] = useState("");
  const claim = async () => {
    try {
      await invoke("server_call", { method: "POST", path: "admin-claim", body: { code } });
      setCode(""); setCodeNote("");
      await onAdmin();
    } catch (e) { setCodeNote(String(e)); }
  };
  const [sure, setSure] = useState(false);
  const [javas, setJavas] = useState<string[]>([]);
  const [note, setNote] = useState("");
  const detect = async () => {
    const found = await api.detectJava();
    setJavas(found);
    if (found[0]) set({ javaPath: found[0] });
    setNote(found.length ? `${found.length} encontrados` : "No se encontró Java. Escribe la ruta a javaw.exe.");
  };
  return <div className="form">
    <h2>Ajustes</h2>
    <label>Memoria asignada: {(s.ramMb / 1024).toFixed(1)} GB
      <input type="range" min={1024} max={16384} step={512} value={s.ramMb} onChange={e => set({ ramMb: +e.target.value })} />
    </label>
    <div className="row">{[2, 4, 6, 8].map(g => <button key={g} aria-pressed={s.ramMb === g * 1024} onClick={() => set({ ramMb: g * 1024 })}>{g} GB</button>)}</div>
    <label>Ruta de Java
      <input list="javas" value={s.javaPath} placeholder="Automático (se descarga solo)" onChange={e => set({ javaPath: e.target.value })} />
    </label>
    <datalist id="javas">{javas.map(j => <option key={j} value={j} />)}</datalist>
    <div className="row"><button onClick={detect}>Detectar Java</button><small>{note}</small></div>
    <label>Argumentos JVM<input value={s.jvmArgs} onChange={e => set({ jvmArgs: e.target.value })} /></label>
    <div className="row">
      <label>Ancho<input type="number" value={s.width} onChange={e => set({ width: +e.target.value })} /></label>
      <label>Alto<input type="number" value={s.height} onChange={e => set({ height: +e.target.value })} /></label>
    </div>
    <label className="row"><input type="checkbox" checked={s.fullscreen} onChange={e => set({ fullscreen: e.target.checked })} />Pantalla completa</label>
    <h2>Cuenta</h2>
    <div className="row"><span>{user} ({offline ? "No Premium" : "Premium"})</span><button disabled={running} onClick={onSignOut}>Cerrar sesión</button></div>
    <small>Para cambiar de cuenta o de modalidad, cierra la sesión.</small>
    <h2>Administrador</h2>
    {offline ? <p>Requiere una cuenta Premium.</p> : admin ? <p>Ya eres administrador.</p> : <div className="row">
      <input type="password" aria-label="Código de administrador" placeholder="Código especial" value={code} onChange={e => setCode(e.target.value)} />
      <button disabled={!code || !api.desktop} onClick={claim}>Activar admin</button>
    </div>}
    <p role="status">{codeNote}</p>
    <h2>Desinstalar</h2>
    <small>En el desinstalador, marcar la opción de borrar datos elimina también tus mundos.</small>
    <div className="row">
      {!sure ? <button disabled={running || !api.desktop} onClick={() => setSure(true)}>Desinstalar launcher</button> : <>
        <button onClick={() => invoke("uninstall").catch(e => { setNote(String(e)); setSure(false); })}>Sí, desinstalar</button>
        <button onClick={() => setSure(false)}>Cancelar</button>
      </>}
    </div>
    <p role="status">{note}</p>
  </div>;
}

function Console({ logs }: { logs: LogLine[] }) {
  const [level, setLevel] = useState<"Todos" | Level>("Todos");
  const [q, setQ] = useState("");
  const shown = logs.filter(l => (level === "Todos" || l.level === level) && l.text.toLowerCase().includes(q.toLowerCase()));
  const text = () => shown.map(l => `${l.time} [${l.level}] ${l.text}`).join("\n");
  const exportLog = () => {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([text()], { type: "text/plain" }));
    a.download = "infinity-launcher.log";
    a.click();
    URL.revokeObjectURL(a.href);
  };
  return <>
    <h2>Consola</h2>
    <div className="row">
      {(["Todos", "INFO", "WARN", "ERROR"] as const).map(v => <button key={v} aria-pressed={level === v} onClick={() => setLevel(v)}>{v}</button>)}
      <input placeholder="Buscar" aria-label="Buscar" value={q} onChange={e => setQ(e.target.value)} />
      <button onClick={() => navigator.clipboard.writeText(text())}>Copiar</button>
      <button onClick={exportLog}>Exportar</button>
    </div>
    <pre>{shown.length ? shown.map((l, n) => <div key={n} className={l.level}>{l.time} [{l.level}] {l.text}</div>) : "Sin registros que mostrar."}</pre>
  </>;
}

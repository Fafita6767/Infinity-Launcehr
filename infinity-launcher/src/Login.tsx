import { useEffect, useRef, useState, type FormEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { desktop } from "./api";
import App from "./App";
import { Head } from "./Online";

interface Code { user_code: string; device_code: string; interval: number; attempt: number }
interface User { name: string; offline: boolean }

const lastName = () => { try { return localStorage.getItem("offlineName") ?? ""; } catch { return ""; } };

/** Puerta de entrada: sin cuenta Premium o perfil No Premium no se muestra el launcher. */
export default function Login() {
  const [user, setUser] = useState<User>();
  const [offline, setOffline] = useState(false);
  const [name, setName] = useState(lastName);
  const attempt = useRef(0);
  const [checking, setChecking] = useState(false);
  const [code, setCode] = useState<string>();
  const [busy, setBusy] = useState(desktop);
  const [error, setError] = useState("");
  const [splash, setSplash] = useState(true);
  const [step, setStep] = useState("");
  useEffect(() => {
    const wait = new Promise(r => setTimeout(r, 2400));
    const check = desktop ? listen<string>("step", e => setStep(e.payload)).then(async off => { await invoke("update").catch(() => {}); off(); }) : Promise.resolve();
    Promise.all([wait, check]).then(() => setSplash(false));
  }, []);

  useEffect(() => {
    if (desktop) invoke<User | null>("restore").then(u => u && setUser(u)).catch(e => setError(String(e))).finally(() => setBusy(false));
  }, []);

  async function signIn() {
    if (!desktop) return setUser({ name: "Demo", offline: false });
    const mine = ++attempt.current;
    setBusy(true); setError("");
    try {
      const c = await invoke<Code>("login_start");
      if (mine !== attempt.current) return;
      setCode(c.user_code);
      const name = await invoke<string>("login_wait", { deviceCode: c.device_code, interval: c.interval, attempt: c.attempt });
      if (mine !== attempt.current) return;
      setUser({ name, offline: false });
    } catch (e) {
      if (mine !== attempt.current) return;
      setError(String(e));
    }
    setCode(undefined); setBusy(false);
  }
  /** Cambiar de modalidad abandona un inicio con Microsoft que esté a medias. */
  function choose(value: boolean) {
    attempt.current++;
    setOffline(value); setCode(undefined); setBusy(false); setError("");
  }
  async function playOffline(e: FormEvent) {
    e.preventDefault();
    const wanted = name.trim();
    if (!/^[A-Za-z0-9_]{3,16}$/.test(wanted)) return setError("El nombre debe tener de 3 a 16 caracteres: letras sin acentos, números o _");
    setError(""); setChecking(true);
    try {
      const saved = desktop ? await invoke<string>("login_offline", { name: wanted }) : wanted;
      try { localStorage.setItem("offlineName", saved); } catch { /* sin almacenamiento */ }
      setUser({ name: saved, offline: true });
    } catch (e) { setError(String(e)); }
    setChecking(false);
  }
  async function signOut() {
    if (desktop) await invoke("logout");
    setOffline(!!user?.offline);
    setUser(undefined); setError("");
  }

  if (splash) return <div className="splash" role="img" aria-label="Infinity Studio">
    <svg viewBox="0 0 200 100"><path pathLength={1} d="M100 50C80 20 20 10 20 50S80 80 100 50S180 10 180 50S120 80 100 50Z" /></svg>
    <p>{step}</p>
  </div>;
  if (user) return <><App user={user.name} offline={user.offline} onSignOut={signOut} /><div className="account"><Head />{user.name}{user.offline && <small>No Premium</small>}</div></>;
  // Mientras se restaura la sesión no se puede cambiar de modalidad; durante el código de Microsoft, sí.
  const restoring = busy && !code && attempt.current === 0;
  return <main className="login">
    <h1>Infinity Studio</h1>
    <div className="modes" role="group" aria-label="Tipo de cuenta">
      <button aria-pressed={!offline} disabled={restoring || checking} onClick={() => choose(false)}>Premium</button>
      <button aria-pressed={offline} disabled={restoring || checking} onClick={() => choose(true)}>No Premium</button>
    </div>
    {offline ? <form onSubmit={playOffline}>
      <p>Juega con un nombre propio que no esté registrado, sin cuenta de Microsoft. No sirve en servidores que verifican cuentas.</p>
      <input aria-label="Nombre de jugador" placeholder="Nombre de jugador" maxLength={16} autoFocus autoComplete="off" spellCheck={false} value={name} onChange={e => { setName(e.target.value); setError(""); }} />
      <button className="play" type="submit" disabled={!name.trim() || restoring || checking}>{checking ? "Comprobando…" : desktop ? "Entrar sin cuenta" : "Entrar en la demo"}</button>
    </form> : <>
      <p>Inicia sesión con la cuenta de Microsoft que tiene Minecraft: Java Edition.</p>
      <button className="play" disabled={busy} onClick={signIn}>{desktop ? "Iniciar sesión con Microsoft" : "Entrar en la demo"}</button>
      {code && <p role="status">Escribe este código en microsoft.com/link<strong>{code}</strong></p>}
    </>}
    {error && <p role="alert" className="ERROR">{error}</p>}
  </main>;
}

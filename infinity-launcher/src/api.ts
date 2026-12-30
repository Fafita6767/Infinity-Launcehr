import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Loader = "Vanilla" | "Forge" | "Fabric" | "NeoForge" | "Quilt";
export interface Instance { id: string; name: string; version: string; loader: Loader; mods: number; lastPlayed: string }
export interface Settings { ramMb: number; javaPath: string; jvmArgs: string; width: number; height: number; fullscreen: boolean }
export type Level = "INFO" | "WARN" | "ERROR";
export interface LogLine { time: string; level: Level; text: string }
export type Phase = "ready" | "verifying" | "downloading" | "running";

export const desktop = isTauri();
export const demo: Instance[] = [
  { id: "infinity", name: "Infinity Games", version: "1.21.1", loader: "Fabric", mods: 20, lastPlayed: "Nunca" },
];
export const listInstances = () => desktop ? invoke<Instance[]>("list_instances") : Promise.resolve(demo);
export const saveInstance = async (i: Instance) => { if (desktop) await invoke("save_instance", { instance: i }); };
export const detectJava = () => desktop ? invoke<string[]>("detect_java") : Promise.resolve([] as string[]);
export const launch = (id: string, settings: Settings) => invoke<void>("launch", { id, settings });
export const onLog = (f: (l: LogLine) => void) => listen<LogLine>("log", e => f(e.payload));
export const onPhase = (f: (p: { phase: Phase; progress: number }) => void) =>
  listen<{ phase: Phase; progress: number }>("phase", e => f(e.payload));

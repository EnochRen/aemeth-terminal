export type ShellKind = "powershell" | "pwsh" | "cmd" | "bash" | "zsh" | "sh";

export interface ShellInfo {
  kind: ShellKind;
  label: string;
  path: string | null;
  available: boolean;
  defaultArgs: string[];
}

export interface PresetCommand {
  command: string;
  /** Extra pause after this command succeeds, before the next command. */
  delayMs: number;
}

export interface AppConfig {
  id: string;
  name: string;
  shell: ShellKind;
  cwd: string | null;
  commands: PresetCommand[];
  /** Extra delay after shell initialization, before the first preset command. */
  startupDelayMs: number;
  /** Tags used to group apps together (workspace). */
  tags?: string[];
  /** Health‑check URL (any 2xx response is considered healthy). */
  healthCheckUrl?: string;
  /** Application kind — long-lived service or fire-and-forget script. */
  kind: "service" | "script";
  /** Launch automatically when Aemeth starts. */
  autoStart: boolean;
  /** Environment variables injected into the shell. */
  envVars?: Record<string, string>;
  /** Accent color used for the app avatar & status accents. */
  color: string;
  sortOrder: number;
  createdAt: number;
  updatedAt: number;
}

/**
 * Lifecycle of a PTY session.
 *
 * `running` and `exited` are authoritative — they originate from the Rust
 * backend. `starting` and `stopping` are frontend-only optimistic states held
 * between a user action and the backend event that confirms it, so the UI can
 * show progress without blocking on IPC.
 */
export type SessionState = "running" | "exited" | "starting" | "stopping";

export interface SessionStatus {
  sessionId: string;
  appId: string;
  name: string;
  shell: ShellKind;
  state: SessionState;
  exitCode?: number;
  pid?: number;
  /** True when killed by the user (stop/close) instead of exiting naturally. */
  killed?: boolean;
  /** TCP ports the session's process tree listens on (live-updated). */
  ports?: number[];
  /** Whether the last health check passed (undefined while deferred or unconfigured). */
  healthy?: boolean;
  /** Runtime duration in ms (set on exit for script-type apps). */
  durationMs?: number;
  startedAt: number;
}

export type AppRuntimeState = "stopped" | "starting" | "running" | "exited";

export interface ProcessInfo {
  pid: number;
  ppid: number | null;
  name: string;
  /** Full command line, arguments joined by spaces. */
  cmd: string;
  exe: string | null;
  /** Resident memory in bytes. */
  memory: number;
  cpu: number;
  /** Start time, seconds since the epoch. */
  startTime: number;
  ports: number[];
}

export interface ProcessDetail {
  pid: number;
  ppid: number | null;
  name: string;
  cmd: string;
  exe: string | null;
  memory: number;
  cpu: number;
  startTime: number;
  ports: number[];
  threads?: number;
  environ: string[];
  diskReadBytes: number;
  diskWriteBytes: number;
}

/** Sort strategy for the application list. */
export type AppsSortMode = "recent" | "name";

export interface AppSettings {
  terminalFontSize: number;
  scrollback: number;
  copyOnSelect: boolean;
  confirmClose: boolean;
  defaultShell: ShellKind | "auto";
  /** Apps page layout preference. */
  appsViewMode: "card" | "table";
  /** Whether to automatically download and install updates. */
  autoUpdate: boolean;
  /** Sort strategy for the application list. */
  appsSortMode: AppsSortMode;
  /** When true, the current sort is reversed (Z→A / oldest first). */
  appsSortAsc: boolean;
  /** User-defined ordering of tag filter chips (does not include the "all" chip). */
  tagOrder: string[];
}

export const DEFAULT_SETTINGS: AppSettings = {
  terminalFontSize: 13,
  scrollback: 10_000,
  copyOnSelect: false,
  confirmClose: true,
  defaultShell: "auto",
  appsViewMode: "card",
  autoUpdate: true,
  appsSortMode: "recent",
  appsSortAsc: false,
  tagOrder: [],
};

export const APP_COLORS = [
  "#ededed",
  "#0072f5",
  "#46a758",
  "#ffb224",
  "#e5484d",
  "#8e4ec6",
  "#12a594",
  "#d6409f",
] as const;

// --------------- Updater types ---------------

export interface UpdateInfo {
  hasUpdate: boolean;
  versionName: string;
  releaseNote: string;
  downloadUrl?: string;
  fileSize?: number;
  filename?: string;
}

export interface DownloadProgress {
  downloadedSize: number;
  totalSize: number;
  speed: number;
  progress: number; // 0-100
}

export type DownloadStatus = "idle" | "downloading" | "completed" | "failed";

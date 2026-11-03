// Management credentials live in memory only (never browser storage); a reload requires signing in again.
import { create } from "zustand";

export type Session =
  | { kind: "none" }
  | { kind: "admin"; username: string; token: string; csrf: string; expiresAt: number; mustChangePassword: boolean }
  | { kind: "key"; token: string; csrf: string | null };

/**
 * The configuration graph the console reads and writes. `revision` is the If-Match token of `working`.
 * `loaded` turns true once the version list has been read, so a fresh gateway with no versions at all can be
 * told apart from a context that has not arrived yet.
 */
export type ConfigContext = { active: string | null; working: string | null; workingStatus: "draft" | "active" | "archived" | null; revision: string | null; loaded: boolean };

type State = { session: Session; config: ConfigContext };
const EMPTY_CONFIG: ConfigContext = { active: null, working: null, workingStatus: null, revision: null, loaded: false };
// Memory only: no persist middleware, so a reload signs out by design.
const useStore = create<State>(() => ({ session: { kind: "none" }, config: EMPTY_CONFIG }));

export const store = {
  get: () => useStore.getState(),
  subscribe: (l: () => void) => useStore.subscribe(l),
  setSession(session: Session) { useStore.setState({ session }); },
  setConfig(patch: Partial<ConfigContext>) { useStore.setState((s) => ({ config: { ...s.config, ...patch } })); },
  signOut() { useStore.setState({ session: { kind: "none" }, config: EMPTY_CONFIG }); },
  /** Resolves once the version list has been read for this session; rejects if the session ends first. */
  whenConfigLoaded(): Promise<void> {
    if (useStore.getState().config.loaded) return Promise.resolve();
    return new Promise((resolve, reject) => {
      const off = useStore.subscribe((s) => {
        if (s.config.loaded) { off(); resolve(); }
        else if (s.session.kind === "none") { off(); reject(new Error("signed out")); }
      });
    });
  },
};

export const useSession = () => useStore((s) => s.session);
export const useConfigContext = () => useStore((s) => s.config);

/** Values follow the contract patterns: mgmt_ key (32–512 safe chars), session_/csrf_ + 64 hex. */
export const KEY_PATTERN = /^mgmt_[A-Za-z0-9._~-]{32,512}$/;
export const CSRF_PATTERN = /^csrf_[A-Za-z0-9._~-]{16,512}$/;

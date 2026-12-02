import { createContext, useContext, useEffect, useReducer, useRef, useState, type ReactNode } from "react";
import {
  wizardReducer,
  INITIAL_STATE,
  type WizardAction,
  type WizardState,
} from "./wizard-reducer";
import { loadRecentTargets, loadSettings, saveRecentTargets, saveSettings } from "../lib/local-storage";
import {
  onProgress,
  onCookieReceived,
  onLoginInvalid,
  onLoginWindowClosed,
  getSavedSession,
  getCurrentUserInfo,
  setCookie,
} from "../lib/tauri-bridge";

interface WizardContextValue {
  state: WizardState;
  dispatch: React.Dispatch<WizardAction>;
  /** False until the saved session was read, so the first screen is the right one. */
  initialized: boolean;
}

const WizardContext = createContext<WizardContextValue | null>(null);

export function useWizard(): WizardContextValue {
  const ctx = useContext(WizardContext);
  if (!ctx) throw new Error("useWizard must be used within WizardProvider");
  return ctx;
}

/**
 * Subscribes `handler` to a backend event for as long as the component is mounted. The latest
 * `handler` is used without resubscribing, so the subscription is set up exactly once per
 * `subscribe` function.
 */
function useBridgeEvent<Args extends unknown[]>(
  subscribe: (callback: (...args: Args) => void) => Promise<() => void>,
  handler: (...args: Args) => void,
) {
  const handlerRef = useRef(handler);
  handlerRef.current = handler;

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    subscribe((...args) => {
      if (!cancelled) handlerRef.current(...args);
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlisten = fn;
      }
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [subscribe]);
}

interface WizardProviderProps {
  children: ReactNode;
}

function createInitialState(): WizardState {
  // Hydrate persisted preferences synchronously on first render so the save effect never
  // overwrites localStorage with empty defaults (including under React StrictMode double-mount).
  return wizardReducer(INITIAL_STATE, {
    type: "RESTORE_PREFERENCES",
    settings: loadSettings(),
    recentTargets: loadRecentTargets(),
  });
}

/** Owns the one `WizardState`: feeds it backend events and stored preferences, and stores the
 * preferences again when they change. */
export function WizardProvider({ children }: WizardProviderProps) {
  const [state, dispatch] = useReducer(wizardReducer, undefined, createInitialState);
  const [initialized, setInitialized] = useState(false);

  useBridgeEvent(onProgress, (event) => {
    dispatch({ type: "UPDATE_PROGRESS", ...event });
  });

  useBridgeEvent(onCookieReceived, async (cookie) => {
    dispatch({ type: "LOGIN_SUCCESS", cookie });
    // The window only gets the cookie from the sign-in page; who it belongs to is a second question.
    const user = await getCurrentUserInfo().catch(() => null);
    if (user?.screen_name) {
      dispatch({ type: "SET_USERNAME", username: user.screen_name, uid: user.uid });
    } else {
      dispatch({ type: "USERNAME_FETCH_FAILED" });
    }
  });

  useBridgeEvent(onLoginWindowClosed, () => dispatch({ type: "LOGIN_CANCEL" }));

  useBridgeEvent(onLoginInvalid, (message) => dispatch({ type: "LOGIN_INVALID", message }));

  useEffect(() => {
    saveSettings({
      postFilter: state.postFilter,
      includeImages: state.includeImages,
      downloadRange: state.downloadRange,
      ignoreDeleted: state.ignoreDeleted,
      minTextLength: state.minTextLength,
      outputDir: state.outputDir,
    });
    saveRecentTargets(state.recentTargets);
  }, [
    state.postFilter,
    state.includeImages,
    state.downloadRange,
    state.ignoreDeleted,
    state.minTextLength,
    state.outputDir,
    state.recentTargets,
  ]);

  // The backend forgets its session when it starts; the one it saved on disk is handed back to it,
  // and the account it belongs to is shown if Weibo still accepts it.
  useEffect(() => {
    const restoreSession = async () => {
      try {
        const session = await getSavedSession();
        const cookie = session?.cookie;
        if (cookie) {
          dispatch({ type: "SET_COOKIE", cookie });
          try {
            await setCookie(cookie);
            const user = await getCurrentUserInfo();
            if (user?.screen_name) {
              dispatch({ type: "LOGIN_SUCCESS", cookie, username: user.screen_name, uid: user.uid });
            } else if (session?.screen_name) {
              // Weibo would not say who this is; the name saved with the session is the best guess.
              dispatch({
                type: "LOGIN_SUCCESS",
                cookie,
                username: session.screen_name,
                uid: session.uid ?? undefined,
              });
            }
          } catch {
            // The cookie no longer works; the user signs in again.
          }
        }
      } catch {
        // Storage can be read later; the window still shows.
      } finally {
        setInitialized(true);
      }
    };
    void restoreSession();
  }, []);

  return (
    <WizardContext.Provider value={{ state, dispatch, initialized }}>
      {children}
    </WizardContext.Provider>
  );
}

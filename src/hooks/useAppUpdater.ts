import { useCallback, useEffect, useRef, useState } from "react";
import { checkForAppUpdate, relaunchApp, type AppUpdate, type UpdateProgressEvent } from "../lib/tauri-bridge";

export type UpdateToastStatus = "hidden" | "available" | "downloading" | "installing" | "up-to-date" | "error";

export interface UpdateToastState {
  status: UpdateToastStatus;
  version: string;
  notes: string;
  downloadedBytes: number;
  totalBytes: number;
  chunkCount: number;
  errorMessage: string;
}

export const INITIAL_UPDATE_TOAST: UpdateToastState = {
  status: "hidden",
  version: "",
  notes: "",
  downloadedBytes: 0,
  totalBytes: 0,
  chunkCount: 0,
  errorMessage: "",
};

/** How long an "up-to-date" toast stays up. */
const UP_TO_DATE_MS = 3000;
/** The quiet check on window focus happens at most this often. */
const FOCUS_RECHECK_MS = 15 * 60 * 1000;
/** The startup check waits for the first paint. */
const STARTUP_DELAY_MS = 500;

/**
 * Checks for a newer release on startup and on focus, and when asked; downloads and installs one
 * on request. The toast state is the whole UI for it.
 */
export function useAppUpdater() {
  const [availableUpdate, setAvailableUpdate] = useState<AppUpdate | null>(null);
  const [toast, setToast] = useState<UpdateToastState>(INITIAL_UPDATE_TOAST);
  const [isChecking, setIsChecking] = useState(false);
  const checkingRef = useRef(false);
  const lastCheckRef = useRef(0);

  const check = useCallback(async (manual: boolean) => {
    if (checkingRef.current) return;
    checkingRef.current = true;
    lastCheckRef.current = Date.now();
    if (manual) setIsChecking(true);

    try {
      const update = await checkForAppUpdate();
      if (update) {
        setAvailableUpdate(update);
        setToast({
          status: "available",
          version: update.version,
          notes: update.body?.trim() ?? "",
          downloadedBytes: 0,
          totalBytes: 0,
          chunkCount: 0,
          errorMessage: "",
        });
      } else if (manual) {
        setToast({ ...INITIAL_UPDATE_TOAST, status: "up-to-date" });
      }
    } catch (err: unknown) {
      // A quiet check that fails says nothing; only a check the user asked for reports the error.
      if (manual) {
        const message = err instanceof Error ? err.message : String(err);
        setToast({ ...INITIAL_UPDATE_TOAST, status: "error", errorMessage: `检查更新失败：${message}` });
      }
    } finally {
      checkingRef.current = false;
      if (manual) setIsChecking(false);
    }
  }, []);

  const dismiss = useCallback(() => {
    setToast(INITIAL_UPDATE_TOAST);
    setAvailableUpdate(null);
  }, []);

  const install = useCallback(async () => {
    if (!availableUpdate) return;

    let downloadedBytes = 0;
    let totalBytes = 0;
    let chunkCount = 0;

    try {
      setToast((current) => ({ ...current, status: "downloading", errorMessage: "" }));

      await availableUpdate.downloadAndInstall((event: UpdateProgressEvent) => {
        switch (event.event) {
          case "Started":
            totalBytes = event.data.contentLength ?? 0;
            downloadedBytes = 0;
            chunkCount = 0;
            break;
          case "Progress":
            downloadedBytes += event.data.chunkLength;
            chunkCount += 1;
            break;
          case "Finished":
            downloadedBytes = totalBytes > 0 ? totalBytes : downloadedBytes;
            break;
        }
        setToast((current) => ({
          ...current,
          status: event.event === "Finished" ? "installing" : "downloading",
          totalBytes,
          downloadedBytes,
          chunkCount,
        }));
      });

      await relaunchApp();
    } catch (err: unknown) {
      const message = err instanceof Error ? err.message : String(err);
      setToast((current) => ({ ...current, status: "error", errorMessage: message }));
    }
  }, [availableUpdate]);

  useEffect(() => {
    const timer = setTimeout(() => void check(false), STARTUP_DELAY_MS);

    const handleFocus = () => {
      if (Date.now() - lastCheckRef.current >= FOCUS_RECHECK_MS) {
        void check(false);
      }
    };

    window.addEventListener("focus", handleFocus);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("focus", handleFocus);
    };
  }, [check]);

  useEffect(() => {
    if (toast.status !== "up-to-date") return;
    const timer = setTimeout(() => setToast(INITIAL_UPDATE_TOAST), UP_TO_DATE_MS);
    return () => clearTimeout(timer);
  }, [toast.status]);

  const version = availableUpdate?.version ?? "";
  return { toast, version, isChecking, check, dismiss, install };
}

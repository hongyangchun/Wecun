import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import pkg from "../package.json";
import StepLogin from "./components/StepLogin";
import WorkspaceForm from "./components/WorkspaceForm";
import StepProcessing from "./components/StepProcessing";
import ProfilePanel from "./components/ProfilePanel";
import UpdateToast from "./components/UpdateToast";
import { WizardProvider, useWizard } from "./state/wizard-context";
import type { ProcessStatus } from "./state/wizard-reducer";
import {
  startDownload,
  cancelDownload,
  exportPosts,
  getLogDir,
  inspectBackup,
  openOutputDir,
  clearSavedCookie,
} from "./lib/tauri-bridge";
import { buildDownloadRequest, extractUidFromUrl, isValidProfileUrl } from "./lib/validation";
import { APP_NAME } from "./lib/app-config";
import { useAppUpdater } from "./hooks/useAppUpdater";
import { useProfileAnalysis } from "./hooks/useProfileAnalysis";
import type { ExportFormat } from "./types/contracts";
import "./App.css";

const APP_VERSION = pkg.version;

function isMacPlatform(): boolean {
  if (typeof navigator === "undefined") return true;
  return /mac/i.test(navigator.platform || navigator.userAgent || "");
}

function formatLabel(fmt: ExportFormat): string {
  const labels: Record<ExportFormat, string> = {
    html: "HTML",
    "md-single": "Markdown",
    "md-obsidian": "Markdown (Obsidian)",
  };
  return labels[fmt];
}

/** What the form currently says cannot start a download, or `null` when it can. */
function useFormValidation() {
  const { state } = useWizard();
  return useMemo(() => {
    if (!state.isLoggedIn) return "请先扫码登录微博";
    if (state.sourceType === "profile") {
      if (!state.profileUrl || !isValidProfileUrl(state.profileUrl)) {
        return "请输入有效的微博主页链接或 UID";
      }
      if (state.downloadRange === "range") {
        if (!state.dateStart || !state.dateEnd) return "请选择开始和结束日期";
        if (state.dateStart > state.dateEnd) return "开始日期不能晚于结束日期";
      }
    }
    if (!state.outputDir) return "请选择保存目录";
    return null;
  }, [
    state.isLoggedIn,
    state.sourceType,
    state.profileUrl,
    state.downloadRange,
    state.dateStart,
    state.dateEnd,
    state.outputDir,
  ]);
}

function AppShell() {
  const { state, dispatch, initialized } = useWizard();
  const updater = useAppUpdater();
  const profile = useProfileAnalysis();
  const validationError = useFormValidation();
  const isProcessing = state.processStatus !== "idle";
  const [confirmLogout, setConfirmLogout] = useState(false);
  const modKey = useMemo(() => (isMacPlatform() ? "⌘" : "Ctrl+"), []);

  const canStartDownload = validationError === null && !isProcessing;
  const startInFlightRef = useRef(false);

  // Runs a download with the current form. "开始下载" and "继续下载" share it; the ref keeps a double
  // click or a repeated shortcut from starting two downloads before React has re-rendered.
  const runDownload = useCallback(async () => {
    if (startInFlightRef.current) return;
    startInFlightRef.current = true;
    dispatch({ type: "START_PROCESSING" });

    try {
      // Favorites belong to the signed-in account. Sending its uid keeps one account's checkpoint
      // from being resumed by another.
      const uid = state.sourceType === "favorites" ? state.currentUid : extractUidFromUrl(state.profileUrl) || "";
      if (state.sourceType === "profile" && !uid) {
        dispatch({ type: "PROCESS_ERROR", message: "无法从链接中提取用户ID" });
        return;
      }

      if (state.sourceType === "profile") {
        const displayName =
          state.resolvedAuthor && state.resolvedAuthor.uid === uid
            ? state.resolvedAuthor.screenName
            : state.recentTargets.find((t) => t.uid === uid)?.screenName || uid;
        dispatch({ type: "ADD_RECENT_TARGET", uid, screenName: displayName });
      }

      const outcome = await startDownload(
        buildDownloadRequest({
          uid,
          filter: state.postFilter,
          includeImages: state.includeImages,
          downloadRange: state.downloadRange,
          dateStart: state.dateStart,
          dateEnd: state.dateEnd,
          outputDir: state.outputDir,
          ignoreDeleted: state.ignoreDeleted,
          minTextLength: state.minTextLength,
          sourceType: state.sourceType,
          fresh: state.freshDownload,
        }),
      );

      // The backend's completion event already logged the outcome summary; the result screen needs
      // the outcome itself to say what could not be fetched.
      dispatch({ type: "DOWNLOAD_COMPLETE", outcome });
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      if (msg.includes("已取消")) {
        dispatch({ type: "PROCESS_CANCEL" });
      } else {
        dispatch({ type: "PROCESS_ERROR", message: msg });
      }
    } finally {
      startInFlightRef.current = false;
    }
  }, [state, dispatch]);

  const handleStartDownload = useCallback(async () => {
    if (!canStartDownload) return;
    await runDownload();
  }, [canStartDownload, runDownload]);

  const handleExport = useCallback(
    async (format: ExportFormat) => {
      dispatch({ type: "EXPORT_START" });
      dispatch({ type: "ADD_LOG", message: `正在导出 ${formatLabel(format)}...` });

      try {
        const exportResult = await exportPosts({ output_dir: state.outputDir, export_format: format });
        dispatch({ type: "MARK_EXPORTED", format });
        dispatch({ type: "ADD_LOG", message: exportResult });
        dispatch({ type: "PROCESS_COMPLETE" });
      } catch (err: unknown) {
        dispatch({ type: "PROCESS_ERROR", message: err instanceof Error ? err.message : String(err) });
      }
    },
    [state.outputDir, dispatch],
  );

  const handleCloseProcessing = useCallback(() => dispatch({ type: "CLOSE_PROCESSING" }), [dispatch]);

  // A stopped download left a checkpoint behind; starting again with the same form continues from it.
  const handleResume = useCallback(async () => {
    handleCloseProcessing();
    await runDownload();
  }, [handleCloseProcessing, runDownload]);

  const handleGoToLogin = useCallback(() => {
    dispatch({ type: "LOGOUT" });
    handleCloseProcessing();
  }, [dispatch, handleCloseProcessing]);

  const handleOpenOutputDir = useCallback(async () => {
    if (state.outputDir) await openOutputDir(state.outputDir);
  }, [state.outputDir]);

  // The log file is what makes a "下载失败" report actionable.
  const handleOpenLogDir = useCallback(async () => {
    try {
      await openOutputDir(await getLogDir());
    } catch (err: unknown) {
      dispatch({ type: "ADD_LOG", message: `无法打开日志文件夹：${err instanceof Error ? err.message : String(err)}` });
    }
  }, [dispatch]);

  const handleLogout = useCallback(async () => {
    await clearSavedCookie();
    dispatch({ type: "LOGOUT" });
    setConfirmLogout(false);
  }, [dispatch]);

  // Lets the workspace offer an update or an export when the chosen directory already holds the
  // current target's backup. Runs again after a download, so the card shows what is there now.
  const targetUid = state.sourceType === "favorites" ? state.currentUid : extractUidFromUrl(state.profileUrl);
  useEffect(() => {
    if (!state.outputDir || !targetUid) {
      dispatch({ type: "SET_EXISTING_BACKUP", backup: null });
      return;
    }

    let cancelled = false;
    const outputDir = state.outputDir;
    const sourceType = state.sourceType;
    const timer = setTimeout(() => {
      inspectBackup(outputDir)
        .then((backup) => {
          if (cancelled) return;
          dispatch({
            type: "SET_EXISTING_BACKUP",
            backup: backup && backup.uid === targetUid && backup.source_type === sourceType ? backup : null,
          });
        })
        .catch(() => {
          if (!cancelled) dispatch({ type: "SET_EXISTING_BACKUP", backup: null });
        });
    }, 300);

    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [state.outputDir, targetUid, state.sourceType, state.processStatus, dispatch]);

  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
        if (canStartDownload) {
          e.preventDefault();
          void handleStartDownload();
        }
        return;
      }

      if (e.key === "Escape") {
        if (profile.result) {
          e.preventDefault();
          profile.close();
        }
        return;
      }

      if ((e.metaKey || e.ctrlKey) && e.key === ".") {
        if (state.outputDir) {
          e.preventDefault();
          void handleOpenOutputDir();
        }
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [canStartDownload, handleStartDownload, profile.result, profile.close, state.outputDir, handleOpenOutputDir]);

  const footerSummary = useMemo(() => {
    if (validationError) return validationError;
    const targetPart =
      state.sourceType === "favorites"
        ? "我的收藏"
        : state.resolvedAuthor && state.resolvedAuthor.uid === extractUidFromUrl(state.profileUrl)
          ? `@${state.resolvedAuthor.screenName}`
          : `UID ${extractUidFromUrl(state.profileUrl)}`;
    const rangePart =
      state.sourceType === "favorites" || state.downloadRange === "all"
        ? "全部时间"
        : `${state.dateStart} ~ ${state.dateEnd}`;
    const imgPart = state.includeImages ? "含图" : "纯文本";
    return `${targetPart} · ${rangePart} · ${imgPart}`;
  }, [validationError, state.sourceType, state.profileUrl, state.downloadRange, state.dateStart, state.dateEnd, state.includeImages, state.resolvedAuthor]);

  if (!initialized) {
    return (
      <div className="app-shell">
        <div className="app-window" style={{ display: "flex", alignItems: "center", justifyContent: "center", minHeight: "80vh" }}>
          <div style={{ textAlign: "center" }}>
            <div style={{ fontSize: 14, color: "var(--color-text-secondary)", marginBottom: 12 }}>{APP_NAME}</div>
            <div style={{ width: 32, height: 32, border: "2px solid var(--color-border)", borderTopColor: "var(--color-accent)", borderRadius: "50%", animation: "spin 1s linear infinite", margin: "0 auto" }} />
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="app-shell">
      <UpdateToast
        state={updater.toast}
        currentVersion={APP_VERSION}
        onInstall={() => void updater.install()}
        onDismiss={updater.dismiss}
      />
      <div className="app-window">
        <header className="app-header">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <h1 className="app-title">{APP_NAME}</h1>
            <button
              className="version-pill-btn"
              onClick={() => void updater.check(true)}
              disabled={updater.isChecking}
              type="button"
              title="点击检查新版本"
            >
              {updater.isChecking ? "检查中..." : `v${APP_VERSION} · 检查更新`}
            </button>
          </div>
          {state.isLoggedIn && (
            <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
              <span className="auth-badge" title={state.currentUid ? `UID: ${state.currentUid}` : undefined}>
                <span className="auth-dot" />
                {state.username ? `@${state.username}` : "已登录"}
              </span>
              {confirmLogout ? (
                <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                  <button
                    className="logout-btn"
                    style={{ color: "var(--color-danger)" }}
                    onClick={() => void handleLogout()}
                    type="button"
                  >
                    确认退出
                  </button>
                  <button className="logout-btn" onClick={() => setConfirmLogout(false)} type="button">
                    取消
                  </button>
                </div>
              ) : (
                <button className="logout-btn" onClick={() => setConfirmLogout(true)} type="button">
                  退出账号
                </button>
              )}
            </div>
          )}
        </header>

        <div className="step-content" style={{ padding: state.isLoggedIn ? "20px 24px" : "32px 28px" }}>
          {!state.isLoggedIn ? (
            <StepLogin />
          ) : (
            <WorkspaceForm canStart={canStartDownload} onStartDownload={handleStartDownload} />
          )}
        </div>

        {state.isLoggedIn && !isProcessing && (
          <div className="step-footer">
            <span className="footer-summary" title={footerSummary}>
              {footerSummary}
            </span>
            <button
              className="btn btn-primary"
              onClick={handleStartDownload}
              disabled={!canStartDownload}
              type="button"
              title={`快捷键: ${modKey}Enter`}
            >
              开始下载
              {canStartDownload && (
                <kbd style={{ fontSize: 10, opacity: 0.65, fontFamily: "var(--font-sans)", marginLeft: 4 }}>
                  {modKey}↵
                </kbd>
              )}
            </button>
          </div>
        )}

        {isProcessing && !profile.result && (
          <StepProcessing
            processStatus={state.processStatus as Exclude<ProcessStatus, "idle">}
            phase={profile.isAnalyzing ? "正在分析博主画像..." : state.phase}
            progress={state.progress}
            current={state.current}
            total={state.total}
            errorMessage={state.errorMessage}
            exportedFormats={state.exportedFormats}
            logs={state.logs}
            onStop={async () => {
              await cancelDownload();
              dispatch({ type: "ADD_LOG", message: "正在取消..." });
            }}
            onReset={handleCloseProcessing}
            onGoToLogin={handleGoToLogin}
            onExport={handleExport}
            onContinueExport={() => dispatch({ type: "DOWNLOAD_COMPLETE" })}
            onOpenOutputDir={handleOpenOutputDir}
            onAnalyze={() => void profile.analyze()}
            sourceType={state.sourceType}
            outcome={state.outcome ?? null}
            resumeHint={state.resumeHint ?? null}
            onResume={handleResume}
            onOpenLogDir={handleOpenLogDir}
            viewingExisting={state.viewingExisting}
          />
        )}

        {profile.result && (
          <div className="processing-overlay">
            <div className="processing-dialog" style={{ maxWidth: 520 }}>
              <ProfilePanel
                profile={profile.result}
                authorName={profile.authorName}
                onExportReport={profile.exportReport}
                onClose={profile.close}
                onAnalyze={() => void profile.analyze()}
                onAiKeyCleared={profile.clearAiState}
              />
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

function App() {
  return (
    <WizardProvider>
      <AppShell />
    </WizardProvider>
  );
}

export default App;

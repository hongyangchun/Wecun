import { usePrefersReducedMotion } from "../hooks/usePrefersReducedMotion";
import type { UpdateToastState } from "../hooks/useAppUpdater";
import { APP_NAME } from "../lib/app-config";

interface UpdateToastProps {
  state: UpdateToastState;
  currentVersion: string;
  onInstall: () => void;
  onDismiss: () => void;
}

const toastStyle: React.CSSProperties = {
  position: "fixed",
  top: 16,
  right: 16,
  zIndex: 80,
  width: "min(360px, calc(100vw - 32px))",
  padding: 16,
  borderRadius: "var(--radius-lg)",
  border: "1px solid var(--color-border)",
  background: "var(--color-bg-elevated)",
  boxShadow: "0 20px 60px oklch(0 0 0 / 0.16)",
  display: "flex",
  flexDirection: "column",
  gap: 12,
};

const trackStyle: React.CSSProperties = {
  width: "100%",
  height: 8,
  borderRadius: 999,
  background: "var(--color-bg-inset)",
  overflow: "hidden",
};

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;

  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unitIndex = 0;

  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }

  const rounded = value >= 100 ? value.toFixed(0) : value >= 10 ? value.toFixed(1) : value.toFixed(2);
  return `${rounded} ${units[unitIndex]}`;
}

function percent(done: number, total: number): number {
  if (total <= 0) return 0;
  return Math.max(0, Math.min(100, Math.round((done / total) * 100)));
}

/** The corner notice about a newer release: found, downloading, installing, or failed. */
export default function UpdateToast({ state, currentVersion, onInstall, onDismiss }: UpdateToastProps) {
  const prefersReducedMotion = usePrefersReducedMotion();
  if (state.status === "hidden") return null;

  const progress = percent(state.downloadedBytes, state.totalBytes);
  const busy = state.status === "downloading" || state.status === "installing";

  const title = {
    available: `发现新版本 ${state.version}`,
    downloading: "正在下载更新…",
    installing: "正在安装更新…",
    "up-to-date": "已是最新版本",
    error: "更新失败",
  }[state.status];

  const details = {
    available: state.notes || "新版本已可用，可立即下载并安装。",
    downloading: `${formatBytes(state.downloadedBytes)} / ${state.totalBytes > 0 ? formatBytes(state.totalBytes) : "未知大小"}`,
    installing: "下载完成，正在应用更新…",
    "up-to-date": `当前${APP_NAME} v${currentVersion} 已是最新版本。`,
    error: state.errorMessage,
  }[state.status];

  return (
    <div aria-live="polite" role="status" style={toastStyle}>
      <div style={{ display: "flex", justifyContent: "space-between", gap: 12, alignItems: "flex-start" }}>
        <div style={{ display: "flex", flexDirection: "column", gap: 4, minWidth: 0 }}>
          <strong style={{ fontSize: 14, color: "var(--color-text)" }}>{title}</strong>
          <span style={{ fontSize: 12, color: "var(--color-text-secondary)", lineHeight: 1.5 }}>{details}</span>
        </div>
        {!busy && (
          <button className="btn btn-ghost" onClick={onDismiss} type="button" style={{ height: 28, padding: "0 10px", flexShrink: 0 }}>
            关闭
          </button>
        )}
      </div>

      {state.status === "downloading" && (
        <>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
            <span style={{ fontSize: 12, color: "var(--color-text-tertiary)" }}>{progress}%</span>
            <span style={{ fontSize: 12, color: "var(--color-text-tertiary)" }}>已接收 {state.chunkCount} 个数据块</span>
          </div>
          <div style={trackStyle}>
            <div
              style={{
                width: `${progress}%`,
                height: "100%",
                borderRadius: 999,
                background: "var(--color-accent)",
                transition: prefersReducedMotion ? "none" : "width 160ms cubic-bezier(0.16, 1, 0.3, 1)",
              }}
            />
          </div>
        </>
      )}

      {state.status === "available" && (
        <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
          <button className="btn btn-secondary" onClick={onDismiss} type="button">
            稍后
          </button>
          <button className="btn btn-primary" onClick={onInstall} type="button">
            下载并安装
          </button>
        </div>
      )}
    </div>
  );
}

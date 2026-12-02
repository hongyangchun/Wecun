import { fireEvent, render, screen } from "@testing-library/react";
import { useEffect } from "react";
import { describe, expect, it, vi } from "vitest";
import WorkspaceForm from "../components/WorkspaceForm";
import { WizardProvider, useWizard } from "../state/wizard-context";
import type { WizardAction, WizardState } from "../state/wizard-reducer";
import type { BackupMeta } from "../types/contracts";

vi.mock("../lib/tauri-bridge", () => ({
  lookupUserInfo: vi.fn().mockResolvedValue({ uid: "2166767661", screen_name: "测试博主" }),
  pickDirectory: vi.fn(),
  openOutputDir: vi.fn(),
  onProgress: vi.fn().mockResolvedValue(vi.fn()),
  onCookieReceived: vi.fn().mockResolvedValue(vi.fn()),
  onLoginInvalid: vi.fn().mockResolvedValue(vi.fn()),
  onLoginWindowClosed: vi.fn().mockResolvedValue(vi.fn()),
  getSavedSession: vi.fn().mockResolvedValue(null),
  getCurrentUserInfo: vi.fn().mockResolvedValue(null),
  setCookie: vi.fn().mockResolvedValue(undefined),
}));

const backup: BackupMeta = {
  uid: "2166767661",
  source_type: "profile",
  post_count: 12,
  author: "测试博主",
  filter: "all",
  min_text_length: 0,
  ignore_deleted: false,
  start_timestamp: null,
  end_timestamp: null,
};

let latestState: WizardState | null = null;

/** Applies `actions` once after the provider mounted, the way the app would, and keeps the latest state readable. */
function Harness({ actions }: { actions: WizardAction[] }) {
  const { state, dispatch } = useWizard();
  useEffect(() => {
    for (const action of actions) dispatch(action);
    // The actions are the test's setup and are applied exactly once.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useEffect(() => {
    latestState = state;
  }, [state]);
  return null;
}

function renderForm(...actions: WizardAction[]) {
  latestState = null;
  return render(
    <WizardProvider>
      <Harness actions={actions} />
      <WorkspaceForm canStart onStartDownload={() => undefined} />
    </WizardProvider>,
  );
}

describe("WorkspaceForm with a backup already in the directory", () => {
  it("says whose backup is there and opens its export screen", async () => {
    renderForm({ type: "SET_EXISTING_BACKUP", backup });

    expect(await screen.findByText(/已有 @测试博主 的备份，共 12 条/)).toBeTruthy();
    fireEvent.click(screen.getByText("导出已有备份"));

    expect(latestState?.processStatus).toBe("downloaded");
    expect(latestState?.viewingExisting).toBe(true);
    expect(latestState?.outcome?.saved).toBe(12);
  });

  it("lets the user ask for a full download instead, under the advanced options", async () => {
    renderForm({ type: "SET_EXISTING_BACKUP", backup });

    fireEvent.click(await screen.findByText("高级筛选"));
    fireEvent.click(screen.getByRole("checkbox", { name: /重新完整下载/ }));

    expect(latestState?.freshDownload).toBe(true);
  });

  it("mentions no backup when the directory holds none", async () => {
    renderForm();

    fireEvent.click(await screen.findByText("高级筛选"));
    expect(screen.queryByText("导出已有备份")).toBeNull();
    expect(screen.queryByRole("checkbox", { name: /重新完整下载/ })).toBeNull();
  });

  it("warns that the backup will be replaced when the rules differ from the backup's", async () => {
    renderForm({ type: "SET_EXISTING_BACKUP", backup: { ...backup, filter: "original" } });

    expect(await screen.findByText(/会重新完整下载并替换它/)).toBeTruthy();
    expect(screen.queryByText(/只会补上新微博/)).toBeNull();
  });

  it("says a full download was asked for, instead of promising an update", async () => {
    renderForm({ type: "SET_EXISTING_BACKUP", backup }, { type: "SET_FRESH_DOWNLOAD", value: true });

    expect(await screen.findByText(/已勾选「重新完整下载」/)).toBeTruthy();
    expect(screen.queryByText(/只会补上新微博/)).toBeNull();
  });
});

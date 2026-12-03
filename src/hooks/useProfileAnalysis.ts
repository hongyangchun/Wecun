import { useCallback, useState } from "react";
import { analyzeProfile, exportProfile } from "../lib/tauri-bridge";
import { extractUidFromUrl } from "../lib/validation";
import type { ProfileResult } from "../types/contracts";
import { useWizard } from "../state/wizard-context";

const ANALYZING_MESSAGE = "正在分析博主画像...";

/**
 * The profile panel: runs the analysis over the backup in the chosen directory, names the blogger
 * it is about, and exports the report. The panel is open exactly while `result` is set.
 */
export function useProfileAnalysis() {
  const { state, dispatch } = useWizard();
  const [result, setResult] = useState<ProfileResult | null>(null);
  const [authorName, setAuthorName] = useState("");
  /** Where the analysed backup lives, in case the directory is changed while the panel is open. */
  const [analyzedDir, setAnalyzedDir] = useState("");
  const [isAnalyzing, setIsAnalyzing] = useState(false);

  const analyze = useCallback(async () => {
    const outputDir = state.outputDir;
    setIsAnalyzing(true);
    setResult(null);
    setAnalyzedDir(outputDir);
    dispatch({ type: "EXPORT_START" });
    dispatch({ type: "ADD_LOG", message: ANALYZING_MESSAGE });

    try {
      const profile = await analyzeProfile(outputDir);
      setResult(profile);
      const name =
        profile.authorName || state.resolvedAuthor?.screenName || extractUidFromUrl(state.profileUrl) || "博主";
      setAuthorName(name);
      dispatch({ type: "DOWNLOAD_COMPLETE" });
    } catch (err: unknown) {
      dispatch({ type: "PROCESS_ERROR", message: err instanceof Error ? err.message : String(err) });
    } finally {
      setIsAnalyzing(false);
    }
  }, [state.outputDir, state.resolvedAuthor, state.profileUrl, dispatch]);

  const exportReport = useCallback(async () => {
    if (!result) throw new Error("没有可导出的画像分析");
    try {
      const path = await exportProfile(analyzedDir || state.outputDir, result);
      dispatch({ type: "ADD_LOG", message: `已导出画像分析到 ${path}` });
      return path;
    } catch (err: unknown) {
      dispatch({ type: "PROCESS_ERROR", message: err instanceof Error ? err.message : String(err) });
      throw err;
    }
  }, [result, analyzedDir, state.outputDir, dispatch]);

  const close = useCallback(() => {
    setResult(null);
    setAuthorName("");
    setAnalyzedDir("");
  }, []);

  const clearAiState = useCallback(() => {
    setResult((current) => (current ? { ...current, aiConfigured: false, aiError: null } : current));
  }, []);

  return { result, authorName, isAnalyzing, analyze, exportReport, close, clearAiState };
}

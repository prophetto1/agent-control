import { useEffect, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";

export type Family = "hermes" | "codex";

export interface PromptSlot {
  id: string;
  text: string;
  label?: string;
  families?: Family[];
}

interface AppState {
  version: 1;
  prompts: PromptSlot[];
  coordinator: string | null;
}

type Storage = "webview" | "native";

const EMPTY_STATE: AppState = { version: 1, prompts: [], coordinator: null };
const FALLBACK_KEY = "ac.appState";
const MIGRATED_KEY = "ac.appState.migrated";

function isSessionKey(key: unknown): key is string {
  return typeof key === "string" && /^(hermes|codex):.+$/.test(key);
}

function checkedState(state: AppState): AppState {
  if (
    state?.version !== 1 ||
    (state.coordinator !== null && !isSessionKey(state.coordinator)) ||
    !Array.isArray(state.prompts) ||
    !state.prompts.every(
      (slot) =>
        typeof slot?.id === "string" &&
        typeof slot.text === "string" &&
        (slot.label == null || typeof slot.label === "string") &&
        (slot.families == null ||
          (Array.isArray(slot.families) &&
            slot.families.every((family) => family === "hermes" || family === "codex"))),
    )
  ) {
    throw new Error("Invalid app settings");
  }
  return state;
}

function readFallback(): AppState {
  const saved = localStorage.getItem(FALLBACK_KEY);
  if (saved !== null) return checkedState(JSON.parse(saved));

  let legacy: unknown;
  try {
    legacy = JSON.parse(localStorage.getItem("hc.prompts") ?? "[]");
  } catch {
    legacy = [];
  }
  const coordinator = localStorage.getItem("hc.gate");
  return {
    version: 1,
    prompts: Array.isArray(legacy)
      ? legacy.flatMap((text, index) =>
          typeof text === "string" && text.trim()
            ? [{ id: `legacy-${index + 1}`, text }]
            : [],
        )
      : [],
    coordinator: isSessionKey(coordinator) ? coordinator : null,
  };
}

export function useAppState() {
  const [state, setState] = useState<AppState>(EMPTY_STATE);
  const [storage, setStorage] = useState<Storage | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const writePending = useRef(false);

  useEffect(() => {
    let active = true;

    const load = async () => {
      try {
        let native: AppState | null = null;
        if (isTauri()) {
          try {
            native = checkedState(await invoke<AppState>("get_app_state"));
          } catch (error) {
            // TODO: Remove the WebView fallback after get_app_state and set_app_state ship.
            if (!String(error).includes("Command get_app_state not found")) throw error;
          }
        }
        if (!active) return;

        if (native && localStorage.getItem(MIGRATED_KEY) === null) {
          if (native.prompts.length === 0 && native.coordinator === null) {
            const previous = readFallback();
            if (previous.prompts.length > 0 || previous.coordinator !== null) {
              await invoke<void>("set_app_state", { state: previous });
              if (!active) return;
              native = previous;
            }
          }
          localStorage.setItem(MIGRATED_KEY, "1");
        }

        setState(native ?? readFallback());
        setStorage(native ? "native" : "webview");
      } catch {
        if (active) setError("Could not load saved prompts and Coordinator.");
      }
    };

    void load();
    return () => {
      active = false;
    };
  }, []);

  const update = async (edit: (state: AppState) => AppState): Promise<boolean> => {
    if (!storage || writePending.current) return false;

    const next = edit(state);
    writePending.current = true;
    setSaving(true);
    try {
      if (storage === "native") {
        await invoke<void>("set_app_state", { state: next });
      } else {
        localStorage.setItem(FALLBACK_KEY, JSON.stringify(next));
      }
      setState(next);
      setError(null);
      return true;
    } catch {
      setError("Could not save prompts or Coordinator. Try again.");
      return false;
    } finally {
      writePending.current = false;
      setSaving(false);
    }
  };

  return { state, update, settingsBusy: storage === null || saving, settingsError: error };
}

import { useState } from "react";
import { EditorView } from "./components/EditorView";
import { ProjectListView } from "./components/ProjectListView";
import { SettingsModal } from "./components/SettingsModal";
import type { EditorStatePayload } from "./types";

export default function App() {
  const [editor, setEditor] = useState<EditorStatePayload | null>(null);
  const [showSettings, setShowSettings] = useState(false);
  const [settingsVersion, setSettingsVersion] = useState(0);

  return (
    <>
      {editor ? (
        <EditorView
          editor={editor}
          onChange={setEditor}
          onBack={() => setEditor(null)}
          onOpenSettings={() => setShowSettings(true)}
        />
      ) : (
        <ProjectListView
          refreshKey={settingsVersion}
          onOpened={setEditor}
          onOpenSettings={() => setShowSettings(true)}
        />
      )}
      {showSettings && (
        <SettingsModal
          onSaved={() => setSettingsVersion((v) => v + 1)}
          onClose={() => setShowSettings(false)}
        />
      )}
    </>
  );
}

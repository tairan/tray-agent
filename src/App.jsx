import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { register, unregisterAll } from "@tauri-apps/plugin-global-shortcut";
import "./App.css";

const appWindow = getCurrentWebviewWindow();

function App() {
  const inputRef = useRef(null);
  const [config, setConfig] = useState(null);
  const [messages, setMessages] = useState([]);
  const [input, setInput] = useState("");
  const [error, setError] = useState("");
  const [streamingId, setStreamingId] = useState(null);
  const [view, setView] = useState("chat");
  const [draftConfig, setDraftConfig] = useState(null);
  const [draftError, setDraftError] = useState("");
  const [isSaving, setIsSaving] = useState(false);
  const [isDirty, setIsDirty] = useState(false);
  const [newProviderId, setNewProviderId] = useState("");

  const messagesRef = useRef(messages);
  const streamingIdRef = useRef(streamingId);
  const configRef = useRef(config);
  const viewRef = useRef(view);
  const dirtyRef = useRef(isDirty);

  useEffect(() => {
    messagesRef.current = messages;
  }, [messages]);

  useEffect(() => {
    streamingIdRef.current = streamingId;
  }, [streamingId]);

  useEffect(() => {
    configRef.current = config;
  }, [config]);

  useEffect(() => {
    viewRef.current = view;
  }, [view]);

  useEffect(() => {
    dirtyRef.current = isDirty;
  }, [isDirty]);

  const focusInput = useCallback(() => {
    window.setTimeout(() => inputRef.current?.focus(), 50);
  }, []);

  const openSettings = useCallback(() => {
    const current = configRef.current;
    if (!current) {
      return;
    }
    const cloned = JSON.parse(JSON.stringify(current));
    setDraftConfig(cloned);
    setDraftError("");
    setIsSaving(false);
    setIsDirty(false);
    setView("settings");
  }, []);

  const closeSettings = useCallback(() => {
    setView("chat");
    setDraftError("");
  }, []);

  const updateDraft = useCallback((updater) => {
    setDraftConfig((prev) => {
      if (!prev) {
        return prev;
      }
      return updater(prev);
    });
    setIsDirty(true);
  }, []);

  const updateSetting = useCallback(
    (key, value) => {
      updateDraft((prev) => ({
        ...prev,
        settings: {
          ...prev.settings,
          [key]: value,
        },
      }));
    },
    [updateDraft]
  );

  const updateProviderField = useCallback(
    (key, value) => {
      updateDraft((prev) => {
        const providerId = prev.default_provider;
        const currentProvider = prev.providers?.[providerId] || {
          kind: "openai",
          base_url: "",
          api_key: "",
          model: "",
          max_tokens: null,
        };
        return {
          ...prev,
          providers: {
            ...prev.providers,
            [providerId]: {
              ...currentProvider,
              [key]: value,
            },
          },
        };
      });
    },
    [updateDraft]
  );

  const handleProviderSelect = useCallback(
    (providerId) => {
      updateDraft((prev) => ({
        ...prev,
        default_provider: providerId,
      }));
    },
    [updateDraft]
  );

  const handleAddProvider = useCallback(() => {
    const trimmed = newProviderId.trim();
    if (!trimmed || !draftConfig) {
      return;
    }
    if (draftConfig.providers?.[trimmed]) {
      setDraftError("Provider id already exists.");
      return;
    }
    updateDraft((prev) => ({
      ...prev,
      providers: {
        ...prev.providers,
        [trimmed]: {
          kind: "openai",
          base_url: "https://api.openai.com/v1",
          api_key: "",
          model: "gpt-4-turbo",
          max_tokens: null,
        },
      },
      default_provider: trimmed,
    }));
    setNewProviderId("");
    setDraftError("");
  }, [draftConfig, newProviderId, updateDraft]);

  const handleRemoveProvider = useCallback(() => {
    if (!draftConfig) {
      return;
    }
    const providerId = draftConfig.default_provider;
    const providerKeys = Object.keys(draftConfig.providers || {});
    if (providerKeys.length <= 1) {
      setDraftError("At least one provider is required.");
      return;
    }
    updateDraft((prev) => {
      const { [providerId]: _, ...rest } = prev.providers;
      const nextDefault = Object.keys(rest)[0] || "";
      return {
        ...prev,
        providers: rest,
        default_provider: nextDefault,
      };
    });
  }, [draftConfig, updateDraft]);

  const saveConfig = useCallback(async () => {
    if (!draftConfig) {
      return;
    }
    setIsSaving(true);
    setDraftError("");
    try {
      await invoke("set_config", { config: draftConfig });
      setIsSaving(false);
      setIsDirty(false);
      setView("chat");
    } catch (err) {
      setIsSaving(false);
      setDraftError(String(err));
    }
  }, [draftConfig]);

  const toggleWindow = useCallback(async () => {
    const visible = await appWindow.isVisible();
    if (visible) {
      await appWindow.hide();
      return;
    }
    await appWindow.show();
    await appWindow.setFocus();
    focusInput();
  }, [focusInput]);

  useEffect(() => {
    let unlistenFocus = null;
    let unlistenClear = null;
    let unlistenChunk = null;
    let unlistenEnd = null;
    let unlistenError = null;
    let unlistenConfig = null;
    let unlistenOpenSettings = null;

    const bootstrap = async () => {
      try {
        const current = await invoke("get_config");
        setConfig(current);
      } catch (err) {
        setError(String(err));
      }

      if (typeof appWindow.onFocusChanged === "function") {
        unlistenFocus = await appWindow.onFocusChanged((event) => {
          if (event?.payload) {
            focusInput();
          }
        });
      } else if (typeof appWindow.onWindowEvent === "function") {
        unlistenFocus = await appWindow.onWindowEvent((event) => {
          if (event?.event === "tauri://focus") {
            focusInput();
          }
        });
      }

      unlistenClear = await listen("clear-messages", () => {
        setMessages([]);
        setInput("");
        setStreamingId(null);
        setError("");
        setView("chat");
      });

      unlistenChunk = await listen("chat-stream-chunk", (event) => {
        const { request_id, delta } = event.payload;
        if (request_id !== streamingIdRef.current) {
          return;
        }
        setMessages((prev) =>
          prev.map((msg) =>
            msg.id === request_id
              ? { ...msg, content: msg.content + delta }
              : msg
          )
        );
      });

      unlistenEnd = await listen("chat-stream-end", (event) => {
        const { request_id } = event.payload;
        if (request_id === streamingIdRef.current) {
          setStreamingId(null);
        }
      });

      unlistenError = await listen("chat-stream-error", (event) => {
        const { request_id, message } = event.payload;
        if (request_id === streamingIdRef.current) {
          setStreamingId(null);
        }
        setError(message);
      });

      unlistenConfig = await listen("config-updated", (event) => {
        setConfig(event.payload);
        if (viewRef.current !== "settings") {
          setDraftConfig(null);
        } else if (!dirtyRef.current) {
          setDraftConfig(JSON.parse(JSON.stringify(event.payload)));
        }
      });

      unlistenOpenSettings = await listen("open-settings", () => {
        openSettings();
      });
    };

    bootstrap();

    return () => {
      unlistenFocus?.();
      unlistenClear?.();
      unlistenChunk?.();
      unlistenEnd?.();
      unlistenError?.();
      unlistenConfig?.();
      unlistenOpenSettings?.();
    };
  }, [focusInput, openSettings]);

  useEffect(() => {
    if (!config?.settings?.hotkey) {
      return undefined;
    }

    const registerShortcut = async () => {
      await unregisterAll();
      await register(config.settings.hotkey, toggleWindow);
    };

    registerShortcut();

    return () => {
      unregisterAll();
    };
  }, [config?.settings?.hotkey, toggleWindow]);

  useEffect(() => {
    const enabled = view !== "settings";
    invoke("set_auto_hide", { enabled }).catch((err) => {
      console.warn("Failed to update auto hide", err);
    });
  }, [view]);

  const sendMessage = useCallback(async () => {
    const content = input.trim();
    if (!content || streamingIdRef.current) {
      return;
    }

    const userMessage = {
      id: crypto.randomUUID(),
      role: "user",
      content,
    };
    const assistantId = crypto.randomUUID();
    const assistantMessage = {
      id: assistantId,
      role: "assistant",
      content: "",
    };
    const nextMessages = [...messagesRef.current, userMessage, assistantMessage];

    setMessages(nextMessages);
    setInput("");
    setStreamingId(assistantId);
    setError("");
    focusInput();

    try {
      await invoke("stream_chat", {
        messages: nextMessages.map(({ role, content: messageContent }) => ({
          role,
          content: messageContent,
        })),
        requestId: assistantId,
      });
    } catch (err) {
      setStreamingId(null);
      setError(String(err));
    }
  }, [focusInput, input]);

  const activeProviderId = draftConfig?.default_provider || "";
  const activeProvider =
    (draftConfig?.providers && draftConfig.providers[activeProviderId]) || null;

  return (
    <div className="app-shell">
      <header className="app-header">
        <div>
          <p className="app-title">Tray Agent</p>
          <p className="app-subtitle">
            {config?.providers?.[config?.default_provider]?.model || "model"} ·{" "}
            {config?.providers?.[config?.default_provider]?.base_url ||
              "endpoint"}
          </p>
        </div>
        <div className="app-meta">
          <button
            type="button"
            className="ghost-button"
            onClick={view === "settings" ? closeSettings : openSettings}
          >
            {view === "settings" ? "Back" : "Settings"}
          </button>
          <span className="badge">
            {config?.settings?.hotkey || "Hotkey"}
          </span>
          <span className="badge">
            {streamingId ? "Streaming" : "Idle"}
          </span>
        </div>
      </header>

      {view === "settings" ? (
        <section className="settings">
          <div className="settings-section">
            <h2>General</h2>
            <label>
              Hotkey
              <input
                type="text"
                value={draftConfig?.settings?.hotkey || ""}
                onChange={(event) =>
                  updateSetting("hotkey", event.target.value)
                }
              />
            </label>
            <label>
              Theme
              <select
                value={draftConfig?.settings?.theme || "system"}
                onChange={(event) =>
                  updateSetting("theme", event.target.value)
                }
              >
                <option value="system">system</option>
                <option value="light">light</option>
                <option value="dark">dark</option>
              </select>
            </label>
            <label className="checkbox-row">
              <input
                type="checkbox"
                checked={!!draftConfig?.settings?.always_on_top}
                onChange={(event) =>
                  updateSetting("always_on_top", event.target.checked)
                }
              />
              Always on top
            </label>
          </div>

          <div className="settings-section">
            <h2>Provider</h2>
            <label>
              Active provider
              <select
                value={activeProviderId}
                onChange={(event) => handleProviderSelect(event.target.value)}
              >
                {Object.keys(draftConfig?.providers || {}).map((key) => (
                  <option key={key} value={key}>
                    {key}
                  </option>
                ))}
              </select>
            </label>
            <div className="settings-row">
              <input
                type="text"
                placeholder="New provider id"
                value={newProviderId}
                onChange={(event) => setNewProviderId(event.target.value)}
              />
              <button type="button" onClick={handleAddProvider}>
                Add
              </button>
              <button type="button" onClick={handleRemoveProvider}>
                Remove
              </button>
            </div>
            <label>
              Kind
              <select
                value={activeProvider?.kind || "openai"}
                onChange={(event) =>
                  updateProviderField("kind", event.target.value)
                }
              >
                <option value="openai">openai</option>
                <option value="anthropic">anthropic</option>
              </select>
            </label>
            <label>
              Base URL
              <input
                type="text"
                value={activeProvider?.base_url || ""}
                onChange={(event) =>
                  updateProviderField("base_url", event.target.value)
                }
              />
            </label>
            <label>
              API Key
              <input
                type="password"
                value={activeProvider?.api_key || ""}
                onChange={(event) =>
                  updateProviderField("api_key", event.target.value)
                }
              />
            </label>
            <label>
              Model
              <input
                type="text"
                value={activeProvider?.model || ""}
                onChange={(event) =>
                  updateProviderField("model", event.target.value)
                }
              />
            </label>
            <label>
              Max Tokens
              <input
                type="number"
                min="1"
                value={activeProvider?.max_tokens ?? ""}
                onChange={(event) => {
                  const raw = event.target.value;
                  const parsed = raw === "" ? null : Number(raw);
                  updateProviderField(
                    "max_tokens",
                    Number.isNaN(parsed) ? null : parsed
                  );
                }}
              />
            </label>
          </div>

          {draftError ? <div className="error">{draftError}</div> : null}

          <div className="settings-actions">
            <button type="button" onClick={closeSettings}>
              Cancel
            </button>
            <button
              type="button"
              className="primary"
              onClick={saveConfig}
              disabled={isSaving || !isDirty}
            >
              {isSaving ? "Saving..." : "Save"}
            </button>
          </div>
        </section>
      ) : (
        <section className="chat">
          {messages.length === 0 ? (
            <div className="chat-empty">
              <p>Ready when you are.</p>
              <p className="muted">Focus switches reset the session.</p>
            </div>
          ) : (
            <div className="chat-list">
              {messages.map((msg) => (
                <div
                  key={msg.id}
                  className={`chat-bubble ${msg.role === "user" ? "user" : "assistant"}`}
                >
                  <p>{msg.content || (msg.role === "assistant" ? "…" : "")}</p>
                </div>
              ))}
            </div>
          )}
        </section>
      )}

      {view === "chat" ? (
        <>
          {error ? <div className="error">{error}</div> : null}
          <footer className="composer">
            <textarea
              ref={inputRef}
              value={input}
              onChange={(event) => setInput(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter" && !event.shiftKey) {
                  event.preventDefault();
                  sendMessage();
                }
              }}
              placeholder="Ask anything..."
              rows={2}
            />
            <button type="button" onClick={sendMessage} disabled={!!streamingId}>
              Send
            </button>
          </footer>
        </>
      ) : null}
    </div>
  );
}

export default App;

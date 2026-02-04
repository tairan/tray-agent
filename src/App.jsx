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

  const messagesRef = useRef(messages);
  const streamingIdRef = useRef(streamingId);

  useEffect(() => {
    messagesRef.current = messages;
  }, [messages]);

  useEffect(() => {
    streamingIdRef.current = streamingId;
  }, [streamingId]);

  const focusInput = useCallback(() => {
    window.setTimeout(() => inputRef.current?.focus(), 50);
  }, []);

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
    };
  }, [focusInput]);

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
          <span className="badge">
            {config?.settings?.hotkey || "Hotkey"}
          </span>
          <span className="badge">
            {streamingId ? "Streaming" : "Idle"}
          </span>
        </div>
      </header>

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
    </div>
  );
}

export default App;

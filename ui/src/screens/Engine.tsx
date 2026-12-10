import { useCallback, useEffect, useState } from "react";
import { getPluginApi, usePluginI18n } from "../host/runtime";
import { useScreenReady } from "../host/ready";

type Call = { at: string; text: string; caller: Record<string, string | null>; micros: number };
type EngineSnapshot = {
  package: { status: "ready" | "error" | "waiting"; path?: string; error?: string };
  folder: string;
  loaded: string | null;
  route: string;
  served: number;
  calls: Call[];
};

const KEY_STORAGE = "pom-plugin-base.engine-key";

/** Calls the example route the way any client does: the public `/v1` path and an API key. */
export async function callEcho(key: string, model: string, text: string): Promise<{ status: number; body: unknown }> {
  const response = await fetch("/v1/engines/base/echo", {
    method: "POST",
    headers: { "content-type": "application/json", authorization: `Bearer ${key}` },
    body: JSON.stringify({ model, text }),
  });
  const raw = await response.text();
  let body: unknown = raw;
  try {
    body = JSON.parse(raw);
  } catch {
    // keep the text
  }
  return { status: response.status, body };
}

export function Engine() {
  const { t } = usePluginI18n();
  const [snapshot, setSnapshot] = useState<EngineSnapshot | null>(null);
  const [failed, setFailed] = useState(false);
  const [key, setKey] = useState(() => sessionStorage.getItem(KEY_STORAGE) ?? "");
  const [text, setText] = useState("Hello from the base plugin");
  const [result, setResult] = useState<{ status: number; body: unknown } | null>(null);
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(() => {
    getPluginApi<EngineSnapshot>("engine")
      .then((value) => { setSnapshot(value); setFailed(false); })
      .catch(() => setFailed(true));
  }, []);
  useEffect(() => {
    refresh();
    const timer = setInterval(refresh, 4000);
    return () => clearInterval(timer);
  }, [refresh]);
  useScreenReady(snapshot !== null || failed);

  const send = async () => {
    setBusy(true);
    sessionStorage.setItem(KEY_STORAGE, key);
    try {
      setResult(await callEcho(key.trim(), snapshot?.loaded ?? snapshot?.folder ?? "pom-plugin-base-echo", text));
    } catch (error) {
      setResult({ status: 0, body: String(error) });
    } finally {
      setBusy(false);
      refresh();
    }
  };

  return (
    <main className="pb-page">
      <section className="pb-hero pb-hero-compact pb-hero-lit">
        <p className="pb-eyebrow pb-eyebrow-hero"><span className="pb-tick" aria-hidden="true" />{t("engine.eyebrow")}</p>
        <h1 className="pb-hero-title">
          <span>{t("engine.titleA")}</span>
          <span className="pb-gradient-text">{t("engine.titleB")}</span>
        </h1>
        <p className="pb-hero-sub">{t("engine.body")}</p>
      </section>

      <section className="pb-section">
        <ol className="pb-steps">
          {(["package", "deploy", "key", "call"] as const).map((step, index) => (
            <li key={step} className="pb-step">
              <span className="pb-step-num" aria-hidden="true">{index + 1}</span>
              <div>
                <h3 className="pb-h3">{t(`engine.step.${step}.title`)}</h3>
                <p>{t(`engine.step.${step}.body`)}</p>
              </div>
            </li>
          ))}
        </ol>
      </section>

      <section className="pb-section">
        <div className="pb-card">
          <div className="pb-response">
            <span className="pb-response-label">{t("engine.package")}</span>
            <span className="pb-response-value" data-testid="engine-package">
              {snapshot?.package.status === "ready" ? <code className="pb-path">{snapshot.package.path}</code>
                : snapshot?.package.status === "error" ? t("engine.packageError", { error: snapshot.package.error ?? "" })
                : t("engine.packageWaiting")}
            </span>
          </div>
          <div className="pb-response" style={{ marginTop: 10 }}>
            <span className="pb-response-label">{t("engine.state")}</span>
            <span className={`pb-response-value ${snapshot?.loaded ? "pb-response-accepted" : "pb-response-cancelled"}`}>
              {snapshot?.loaded ? t("engine.loaded", { model: snapshot.loaded }) : t("engine.notLoaded")}
            </span>
            <code className="pb-path">POST {snapshot?.route ?? "/v1/engines/base/echo"}</code>
          </div>
        </div>
      </section>

      <section className="pb-section">
        <div className="pb-card">
          <label className="pb-h3" htmlFor="pb-engine-key">{t("engine.keyLabel")}</label>
          <p>{t("engine.keyHint")}</p>
          <input id="pb-engine-key" className="pb-path" style={{ width: "100%" }} type="password" autoComplete="off"
            value={key} onChange={(event) => setKey(event.target.value)} placeholder="pom-..." />
          <label className="pb-h3" htmlFor="pb-engine-text" style={{ display: "block", marginTop: 14 }}>{t("engine.textLabel")}</label>
          <input id="pb-engine-text" className="pb-path" style={{ width: "100%" }} value={text} onChange={(event) => setText(event.target.value)} />
          <div className="pb-btn-row">
            <button type="button" className="pb-btn" disabled={busy || !key.trim() || !text} onClick={() => void send()}>
              {busy ? t("engine.calling") : t("engine.call")}
            </button>
          </div>
          {result && (
            <div className="pb-code-card" data-testid="engine-result">
              <p className="pb-code-label">{t("engine.answer", { status: result.status })}</p>
              <pre className="pb-code"><code>{typeof result.body === "string" ? result.body : JSON.stringify(result.body, null, 2)}</code></pre>
            </div>
          )}
          <p className="pb-empty">{t("engine.recordHint")}</p>
        </div>
      </section>

      <section className="pb-section">
        <p className="pb-eyebrow"><span className="pb-tick" aria-hidden="true" />{t("engine.calls", { count: snapshot?.served ?? 0 })}</p>
        {snapshot && snapshot.calls.length > 0 ? (
          <ul className="pb-event-list">
            {snapshot.calls.map((call) => (
              <li key={`${call.at}-${call.caller.request_id ?? call.text}`}>
                <span className="pb-event-type">{call.caller.role ?? "-"}</span>
                <span className="pb-event-summary">{call.text}</span>
                <span className="pb-event-summary">{call.at}</span>
              </li>
            ))}
          </ul>
        ) : (
          <p className="pb-empty">{t("engine.noCalls")}</p>
        )}
      </section>
    </main>
  );
}

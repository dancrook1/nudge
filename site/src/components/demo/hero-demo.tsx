"use client";

import { useEffect, useReducer, useRef, useSyncExternalStore } from "react";
import { initialState, reducer } from "./model";
import { NudgeWindow } from "./nudge-window";

const TRY = ["Call Sam tomorrow 3pm", "Ship the release in 2h", "Water the plants tonight"];
const BANNER_FOR_MS = 7_000;
const AGENT_AFTER_MS = 2_500;

const noSubscribe = () => () => {};

/**
 * The hero's stage with the live window on it. The server renders the screenshot, which shows the
 * same list, so the page reads the same before the script runs and without it.
 */
export function HeroDemo() {
  const client = useSyncExternalStore(noSubscribe, () => true, () => false);
  return client ? <LiveDemo /> : <Fallback />;
}

function Fallback() {
  return (
    <div className="stage">
      {/* eslint-disable-next-line @next/next/no-img-element -- same size as the window it stands in for */}
      <img
        className="shot"
        src="/shots/list.png"
        width={600}
        height={664}
        alt="The Nudge window. Tasks sorted into Now, Today, Later, Anytime and Done today. One overdue task shows its time in red, and two tasks carry the name of the agent that added them."
      />
      <Helpers />
    </div>
  );
}

function LiveDemo() {
  const [state, dispatch] = useReducer(reducer, null, () => initialState(new Date()));
  const stage = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const timer = setInterval(() => dispatch({ type: "tick", now: new Date() }), 1000);
    return () => clearInterval(timer);
  }, []);

  // One agent task arrives on its own, the first time the window is in view.
  useEffect(() => {
    const el = stage.current;
    if (!el) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const seen = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) return;
      seen.disconnect();
      timer = setTimeout(() => dispatch({
        type: "agentAdd",
        author: "claude-code",
        text: "Rebase the payments branch onto main in 1h",
        notes: "Two conflicts in the webhook handler.",
        steps: ["Resolve the webhook conflicts", "Rerun the e2e suite"],
      }), AGENT_AFTER_MS);
    }, { threshold: 0.2 });
    seen.observe(el);
    return () => { seen.disconnect(); clearTimeout(timer); };
  }, []);

  const bannerIds = state.banners.map((b) => b.id).join();
  useEffect(() => {
    if (!bannerIds) return;
    const timers = bannerIds.split(",").map((id) =>
      setTimeout(() => dispatch({ type: "banner", id: Number(id), action: "dismiss" }), BANNER_FOR_MS));
    return () => timers.forEach(clearTimeout);
  }, [bannerIds]);

  return (
    <div ref={stage} className="stage">
      <div className="nd-banners" aria-live="polite">
        {state.banners.map((b) => (
          <div className="nd-banner" key={b.id} role="status">
            <div className="nd-banner-icon"><svg aria-hidden><use href="#mark" /></svg></div>
            <div className="nd-banner-text">
              <div className="nd-banner-head"><b>Nudge</b><span>now</span></div>
              <div>{b.title}</div>
            </div>
            <div className="nd-banner-actions">
              <button onClick={() => dispatch({ type: "banner", id: b.id, action: "done" })}>Done</button>
              <button onClick={() => dispatch({ type: "banner", id: b.id, action: "snooze" })}>Snooze</button>
            </div>
          </div>
        ))}
      </div>
      <NudgeWindow state={state} dispatch={dispatch} />
      <Helpers
        onTry={(text) => {
          dispatch({ type: "tab", tab: "tasks" });
          dispatch({ type: "type", field: "quickAdd", value: text });
          dispatch({ type: "focus", focus: "quickAdd" });
        }}
        onRemindSoon={() => dispatch({ type: "remindIn", title: "Take the bread out of the oven", ms: 5_000 })}
      />
    </div>
  );
}

function Helpers({ onTry, onRemindSoon }: { onTry?: (text: string) => void; onRemindSoon?: () => void }) {
  return (
    <>
      <p className="caption">This is the app, running in your browser. Click in and press n, or try j k x s.</p>
      <div className="tries">
        <span className="caption">Try</span>
        {TRY.map((text) => <button key={text} className="try" disabled={!onTry} onClick={() => onTry?.(text)}>{text}</button>)}
        <button className="try" disabled={!onRemindSoon} onClick={onRemindSoon}>A reminder in 5s</button>
      </div>
    </>
  );
}

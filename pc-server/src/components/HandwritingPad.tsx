import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  CornerDownLeft,
  Delete,
  Eraser,
  GripHorizontal,
  Languages,
  PenTool,
  X,
} from "lucide-react";
import type { Messages } from "../i18n";
import type {
  HandwritingOpenedPayload,
  RecognitionResultDto,
  RecognizerInfoDto,
  ServerStatusDto,
} from "../types";

interface InkPt {
  x: number;
  y: number;
}

interface Props {
  t: Messages;
}

export function HandwritingPadView({ t }: Props) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const strokesRef = useRef<InkPt[][]>([]);
  const activeStrokeRef = useRef<InkPt[] | null>(null);
  const lastDrawPtRef = useRef<InkPt | null>(null);
  const activePointerIdRef = useRef<number | null>(null);
  const autoCommitTimerRef = useRef<number | null>(null);
  const recogSeqRef = useRef<number>(0);
  const dragOriginRef = useRef<{ x: number; y: number } | null>(null);

  const [candidates, setCandidates] = useState<string[]>([]);
  const [committedText, setCommittedText] = useState<string | null>(null);
  const [hasInk, setHasInk] = useState(false);
  const [recognizing, setRecognizing] = useState(false);
  const [isPassword, setIsPassword] = useState(false);
  const [autoCommitMs, setAutoCommitMs] = useState(750);
  const [recognizers, setRecognizers] = useState<RecognizerInfoDto[]>([]);
  const [activeRecognizer, setActiveRecognizer] = useState<string>("");

  const autoCommitMsRef = useRef(autoCommitMs);
  autoCommitMsRef.current = autoCommitMs;
  const activeRecognizerRef = useRef(activeRecognizer);
  activeRecognizerRef.current = activeRecognizer;
  const committedTextRef = useRef(committedText);
  committedTextRef.current = committedText;

  // Transparent background for the frameless floating overlay
  useEffect(() => {
    const prevHtmlBg = document.documentElement.style.background;
    const prevBodyBg = document.body.style.background;
    document.documentElement.style.background = "transparent";
    document.body.style.background = "transparent";
    return () => {
      document.documentElement.style.background = prevHtmlBg;
      document.body.style.background = prevBodyBg;
    };
  }, []);

  const cancelAutoCommit = () => {
    if (autoCommitTimerRef.current !== null) {
      window.clearTimeout(autoCommitTimerRef.current);
      autoCommitTimerRef.current = null;
    }
  };

  const clearCanvasVisual = () => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    ctx?.clearRect(0, 0, canvas.width, canvas.height);
  };

  const resetAllInk = (clearCandidatesToo: boolean) => {
    cancelAutoCommit();
    recogSeqRef.current += 1;
    strokesRef.current = [];
    activeStrokeRef.current = null;
    lastDrawPtRef.current = null;
    activePointerIdRef.current = null;
    clearCanvasVisual();
    setHasInk(false);
    setRecognizing(false);
    if (clearCandidatesToo) {
      setCandidates([]);
      setCommittedText(null);
    }
  };

  // Sync canvas backing store to CSS size * DPR
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const syncSize = () => {
      const rect = canvas.getBoundingClientRect();
      const dpr = window.devicePixelRatio || 1;
      const w = Math.max(1, Math.round(rect.width * dpr));
      const h = Math.max(1, Math.round(rect.height * dpr));
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
    };
    syncSize();
    const ro = new ResizeObserver(syncSize);
    ro.observe(canvas);
    return () => ro.disconnect();
  }, []);

  // Load initial recognizer config & listen for show/hide events from Rust UIA watcher
  useEffect(() => {
    invoke<ServerStatusDto>("get_server_status")
      .then((st) => {
        setAutoCommitMs(st.handwriting_config.auto_commit_ms);
        setRecognizers(st.installed_recognizers);
        setActiveRecognizer(
          st.handwriting_config.recognizer_name ||
            st.installed_recognizers[0]?.name ||
            ""
        );
      })
      .catch(() => {});

    const unOpened = listen<HandwritingOpenedPayload>(
      "handwriting-pad-opened",
      (ev) => {
        resetAllInk(true);
        setIsPassword(ev.payload.is_password);
        setAutoCommitMs(ev.payload.auto_commit_ms);
        if (ev.payload.installed_recognizers.length > 0) {
          setRecognizers(ev.payload.installed_recognizers);
        }
        if (ev.payload.recognizer_name) {
          setActiveRecognizer(ev.payload.recognizer_name);
        }
      }
    );

    const unHidden = listen("handwriting-pad-hidden", () => {
      resetAllInk(true);
    });

    return () => {
      cancelAutoCommit();
      unOpened.then((u) => u());
      unHidden.then((u) => u());
    };
  }, []);

  const commitTopCandidate = (text: string) => {
    if (!text) return;
    cancelAutoCommit();
    strokesRef.current = [];
    activeStrokeRef.current = null;
    lastDrawPtRef.current = null;
    clearCanvasVisual();
    setHasInk(false);
    setRecognizing(false);
    setCommittedText(text);
    invoke("commit_handwriting_text", { text }).catch(() => {});
  };

  const runRecognition = async (
    liftTimestamp: number,
    recognizerOverride?: string
  ) => {
    const snapshot = strokesRef.current.map((s) => s.slice());
    if (snapshot.length === 0) return;

    const seq = ++recogSeqRef.current;
    setRecognizing(true);
    try {
      const res = await invoke<RecognitionResultDto>("recognize_handwriting", {
        strokes: snapshot,
        recognizerName: recognizerOverride ?? activeRecognizerRef.current,
      });
      if (seq !== recogSeqRef.current) return;
      setRecognizing(false);
      setCandidates(res.candidates);

      if (
        res.candidates.length > 0 &&
        activeStrokeRef.current === null &&
        strokesRef.current.length > 0
      ) {
        cancelAutoCommit();
        const elapsed = performance.now() - liftTimestamp;
        const remaining = Math.max(80, autoCommitMsRef.current - elapsed);
        const top = res.candidates[0];
        autoCommitTimerRef.current = window.setTimeout(() => {
          autoCommitTimerRef.current = null;
          if (activeStrokeRef.current !== null || strokesRef.current.length === 0) {
            return;
          }
          commitTopCandidate(top);
        }, remaining);
      }
    } catch {
      if (seq === recogSeqRef.current) {
        setRecognizing(false);
      }
    }
  };

  const drawSegment = (
    ctx: CanvasRenderingContext2D,
    from: InkPt | null,
    to: InkPt,
    pressure: number
  ) => {
    const dpr = window.devicePixelRatio || 1;
    const width = Math.max(2.0, Math.min(5.5, 2.2 + pressure * 3.2)) * dpr;
    ctx.strokeStyle = "#a5b4fc";
    ctx.fillStyle = "#a5b4fc";
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.lineWidth = width;

    if (from) {
      ctx.beginPath();
      ctx.moveTo(from.x * dpr, from.y * dpr);
      ctx.lineTo(to.x * dpr, to.y * dpr);
      ctx.stroke();
    } else {
      ctx.beginPath();
      ctx.arc(to.x * dpr, to.y * dpr, width / 2, 0, Math.PI * 2);
      ctx.fill();
    }
  };

  const handleCanvasPointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    e.preventDefault();
    cancelAutoCommit();

    // Starting a fresh word clears the previous committed candidate highlight
    if (committedTextRef.current !== null) {
      setCommittedText(null);
      setCandidates([]);
    }

    try {
      canvas.setPointerCapture(e.pointerId);
    } catch {
      // ignore
    }
    activePointerIdRef.current = e.pointerId;

    const rect = canvas.getBoundingClientRect();
    const pt: InkPt = { x: e.clientX - rect.left, y: e.clientY - rect.top };
    activeStrokeRef.current = [pt];
    lastDrawPtRef.current = pt;
    setHasInk(true);

    const pressure = e.pointerType === "pen" && e.pressure > 0 ? e.pressure : 0.55;
    drawSegment(ctx, null, pt, pressure);
  };

  const handleCanvasPointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (activeStrokeRef.current === null) return;
    if (
      activePointerIdRef.current !== null &&
      e.pointerId !== activePointerIdRef.current
    ) {
      return;
    }
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    e.preventDefault();
    const rect = canvas.getBoundingClientRect();
    const nativeEv = e.nativeEvent as PointerEvent;
    const coalesced =
      typeof nativeEv.getCoalescedEvents === "function"
        ? nativeEv.getCoalescedEvents()
        : [];
    const list = coalesced.length > 0 ? coalesced : [nativeEv];

    for (const ev of list) {
      const pt: InkPt = { x: ev.clientX - rect.left, y: ev.clientY - rect.top };
      const prev = lastDrawPtRef.current;
      if (prev && Math.hypot(pt.x - prev.x, pt.y - prev.y) < 1.2) {
        continue;
      }
      const pressure = ev.pointerType === "pen" && ev.pressure > 0 ? ev.pressure : 0.55;
      drawSegment(ctx, prev, pt, pressure);
      activeStrokeRef.current.push(pt);
      lastDrawPtRef.current = pt;
    }
  };

  const handleCanvasPointerUp = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (activeStrokeRef.current === null) return;
    if (
      activePointerIdRef.current !== null &&
      e.pointerId !== activePointerIdRef.current
    ) {
      return;
    }
    e.preventDefault();
    const finished = activeStrokeRef.current;
    activeStrokeRef.current = null;
    lastDrawPtRef.current = null;
    activePointerIdRef.current = null;

    if (finished.length > 0) {
      strokesRef.current.push(finished);
      void runRecognition(performance.now());
    }
  };

  const handleCandidateClick = (cand: string) => {
    cancelAutoCommit();
    const prev = committedTextRef.current;
    if (prev === null) {
      // User tapped a candidate before auto-commit fired -> commit immediately
      commitTopCandidate(cand);
    } else if (prev !== cand) {
      // Replace previously auto-committed text with the newly selected candidate
      const deleteChars = Array.from(prev).length;
      setCommittedText(cand);
      invoke("replace_handwriting_text", { deleteChars, newText: cand }).catch(
        () => {}
      );
    }
  };

  const handleCycleRecognizer = () => {
    if (recognizers.length <= 1) return;
    const idx = recognizers.findIndex((r) => r.name === activeRecognizer);
    const next = recognizers[(idx + 1) % recognizers.length];
    setActiveRecognizer(next.name);
    invoke("set_handwriting_config", {
      config: {
        enabled: true,
        auto_commit_ms: autoCommitMs,
        recognizer_name: next.name,
      },
    }).catch(() => {});
    if (strokesRef.current.length > 0) {
      void runRecognition(performance.now(), next.name);
    }
  };

  const handleKeyAction = (action: "backspace" | "enter" | "space") => {
    cancelAutoCommit();
    if (action === "enter" && strokesRef.current.length > 0 && candidates[0]) {
      commitTopCandidate(candidates[0]);
    }
    if (action === "backspace") {
      setCommittedText(null);
      setCandidates([]);
    }
    invoke("handwriting_key_action", { action }).catch(() => {});
  };

  // Drag floating window without activating/stealing focus
  const handleDragDown = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    try {
      e.currentTarget.setPointerCapture(e.pointerId);
    } catch {
      // ignore
    }
    dragOriginRef.current = { x: e.screenX, y: e.screenY };
  };

  const handleDragMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragOriginRef.current) return;
    const dpr = window.devicePixelRatio || 1;
    const dx = Math.round((e.screenX - dragOriginRef.current.x) * dpr);
    const dy = Math.round((e.screenY - dragOriginRef.current.y) * dpr);
    if (dx !== 0 || dy !== 0) {
      dragOriginRef.current = { x: e.screenX, y: e.screenY };
      invoke("move_handwriting_pad", { dx, dy }).catch(() => {});
    }
  };

  const handleDragUp = () => {
    dragOriginRef.current = null;
  };

  const currentShortLabel =
    recognizers.find((r) => r.name === activeRecognizer)?.short_label ?? "中";

  const noFocus = (e: React.MouseEvent) => e.preventDefault();

  return (
    <div
      className="flex h-screen w-screen flex-col overflow-hidden rounded-2xl border border-indigo-400/35 bg-slate-950/92 text-slate-100 shadow-2xl backdrop-blur-md"
      onMouseDown={noFocus}
    >
      {/* Top Candidate & Controls Bar */}
      <div className="flex h-11 shrink-0 items-center gap-1.5 border-b border-slate-800/90 bg-slate-900/85 px-2">
        {/* Drag Handle */}
        <div
          onPointerDown={handleDragDown}
          onPointerMove={handleDragMove}
          onPointerUp={handleDragUp}
          onPointerCancel={handleDragUp}
          title={t.hwDragHint}
          className="flex h-7 w-6 shrink-0 cursor-move items-center justify-center rounded-lg text-slate-500 hover:bg-slate-800 hover:text-slate-300"
        >
          <GripHorizontal className="h-4 w-4" />
        </div>

        {/* Candidates Strip */}
        <div className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto py-1">
          {candidates.length > 0 ? (
            candidates.map((cand, idx) => {
              const isCommitted = committedText === cand;
              const isTopPending = committedText === null && idx === 0;
              return (
                <button
                  key={`${cand}-${idx}`}
                  type="button"
                  onMouseDown={noFocus}
                  onClick={() => handleCandidateClick(cand)}
                  className={`shrink-0 rounded-lg px-2.5 py-1 text-xs font-medium transition ${
                    isCommitted
                      ? "bg-emerald-500/25 text-emerald-200 ring-1 ring-emerald-400/60"
                      : isTopPending
                        ? "bg-indigo-500/25 text-indigo-100 ring-1 ring-indigo-400/50 hover:bg-indigo-500/35"
                        : "bg-slate-800/90 text-slate-200 hover:bg-slate-700"
                  }`}
                >
                  <span className="mr-1 text-[10px] text-slate-400">{idx + 1}</span>
                  {cand}
                </button>
              );
            })
          ) : (
            <span className="flex items-center gap-1.5 truncate px-1 text-[11px] text-slate-400">
              <PenTool className="h-3 w-3 shrink-0 text-indigo-400" />
              {recognizing
                ? t.hwRecognizing
                : isPassword
                  ? t.hwPasswordHint
                  : t.hwWriteHint}
            </span>
          )}
        </div>

        {/* Action Buttons */}
        <div className="flex shrink-0 items-center gap-1">
          {recognizers.length > 0 && (
            <button
              type="button"
              onMouseDown={noFocus}
              onClick={handleCycleRecognizer}
              title={activeRecognizer}
              className="inline-flex h-7 items-center gap-1 rounded-lg bg-slate-800 px-2 text-[11px] font-semibold text-indigo-300 hover:bg-slate-700"
            >
              <Languages className="h-3 w-3" />
              {currentShortLabel}
            </button>
          )}
          <button
            type="button"
            onMouseDown={noFocus}
            onClick={() => handleKeyAction("backspace")}
            title={t.hwBackspace}
            className="flex h-7 w-7 items-center justify-center rounded-lg bg-slate-800 text-slate-300 hover:bg-slate-700 hover:text-white"
          >
            <Delete className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onMouseDown={noFocus}
            onClick={() => handleKeyAction("enter")}
            title={t.hwEnter}
            className="flex h-7 w-7 items-center justify-center rounded-lg bg-slate-800 text-slate-300 hover:bg-slate-700 hover:text-white"
          >
            <CornerDownLeft className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onMouseDown={noFocus}
            onClick={() => resetAllInk(false)}
            title={t.clear}
            className="flex h-7 w-7 items-center justify-center rounded-lg bg-slate-800 text-slate-300 hover:bg-slate-700 hover:text-white"
          >
            <Eraser className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onMouseDown={noFocus}
            onClick={() => {
              resetAllInk(true);
              invoke("hide_handwriting_pad").catch(() => {});
            }}
            title={t.hwClose}
            className="flex h-7 w-7 items-center justify-center rounded-lg bg-slate-800 text-slate-400 hover:bg-rose-500/25 hover:text-rose-200"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {/* Handwriting Ink Area */}
      <div className="relative flex-1 bg-slate-950/60">
        {/* Subtle horizontal baseline guide */}
        <div className="pointer-events-none absolute inset-x-4 top-1/2 border-t border-dashed border-slate-800/90" />

        {!hasInk && (
          <div className="pointer-events-none absolute inset-0 flex items-center justify-center">
            <span className="text-xs text-slate-500/80">
              {committedText
                ? t.hwCommittedHint(committedText)
                : t.hwCanvasPlaceholder}
            </span>
          </div>
        )}

        <canvas
          ref={canvasRef}
          onPointerDown={handleCanvasPointerDown}
          onPointerMove={handleCanvasPointerMove}
          onPointerUp={handleCanvasPointerUp}
          onPointerCancel={handleCanvasPointerUp}
          className="h-full w-full touch-none cursor-crosshair"
        />
      </div>
    </div>
  );
}

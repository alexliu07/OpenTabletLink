import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { QRCodeSVG } from "qrcode.react";
import {
  Activity,
  Cpu,
  Gamepad2,
  Globe,
  Keyboard,
  Monitor,
  PenTool,
  QrCode,
  RefreshCw,
  ShieldCheck,
  Trash2,
  Usb,
  Wifi,
} from "lucide-react";
import { AppProfilesTab } from "./components/AppProfilesTab";
import { HandwritingPadView } from "./components/HandwritingPad";
import {
  getMessages,
  LANGUAGE_OPTIONS,
  loadLanguageSetting,
  saveLanguageSetting,
  type LanguageSetting,
  type Messages,
} from "./i18n";
import type {
  AdbOverview,
  HandwritingConfig,
  PairingPayloadDto,
  PenSampleEvent,
  ServerStatusDto,
} from "./types";

type TabId = "connect" | "monitors" | "profiles" | "settings" | "diagnostics";

function useI18n(): [LanguageSetting, (next: LanguageSetting) => void, Messages] {
  const [lang, setLangState] = useState<LanguageSetting>(() => loadLanguageSetting());

  useEffect(() => {
    const onStorage = () => setLangState(loadLanguageSetting());
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);

  const setLang = (next: LanguageSetting) => {
    saveLanguageSetting(next);
    setLangState(next);
  };

  return [lang, setLang, getMessages(lang)];
}

function PenTestView() {
  const [, , t] = useI18n();
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const lastPtRef = useRef<{ x: number; y: number } | null>(null);
  const activePointerIdRef = useRef<number | null>(null);
  const [sample, setSample] = useState<PenSampleEvent | null>(null);

  // Sync canvas backing store to actual CSS size * devicePixelRatio for sharp 1:1 dots & strokes
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const syncSize = () => {
      const rect = canvas.getBoundingClientRect();
      const dpr = window.devicePixelRatio || 1;
      const targetW = Math.max(1, Math.round(rect.width * dpr));
      const targetH = Math.max(1, Math.round(rect.height * dpr));
      if (canvas.width !== targetW || canvas.height !== targetH) {
        canvas.width = targetW;
        canvas.height = targetH;
      }
    };
    syncSize();
    const ro = new ResizeObserver(syncSize);
    ro.observe(canvas);
    return () => ro.disconnect();
  }, []);

  const clearCanvas = () => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    ctx?.clearRect(0, 0, canvas.width, canvas.height);
    lastPtRef.current = null;
    activePointerIdRef.current = null;
  };

  const drawPointerSample = (
    ctx: CanvasRenderingContext2D,
    rect: DOMRect,
    ev: { clientX: number; clientY: number; pressure: number; buttons: number; pointerType: string },
    forceDown: boolean
  ) => {
    const dpr = window.devicePixelRatio || 1;
    const x = (ev.clientX - rect.left) * dpr;
    const y = (ev.clientY - rect.top) * dpr;
    const isEraser = (ev.buttons & 32) !== 0;
    const isDown = forceDown || (ev.buttons & 1) !== 0 || isEraser;
    const pressure = ev.pointerType === "pen" ? ev.pressure : isDown ? 0.6 : 0;

    if (!isDown) {
      lastPtRef.current = null;
      return;
    }

    const color = isEraser
      ? "#f43f5e"
      : ev.pointerType === "pen"
        ? "#818cf8"
        : "#38bdf8";
    const lineWidth = Math.max(2, pressure * 16) * dpr;

    if (lastPtRef.current) {
      ctx.strokeStyle = color;
      ctx.lineCap = "round";
      ctx.lineJoin = "round";
      ctx.lineWidth = lineWidth;
      ctx.beginPath();
      ctx.moveTo(lastPtRef.current.x, lastPtRef.current.y);
      ctx.lineTo(x, y);
      ctx.stroke();
    } else {
      // Single tap / stroke start: render a crisp round dot instead of skipping
      ctx.fillStyle = color;
      ctx.beginPath();
      ctx.arc(x, y, lineWidth / 2, 0, Math.PI * 2);
      ctx.fill();
    }
    lastPtRef.current = { x, y };
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    e.preventDefault();
    try {
      canvas.setPointerCapture(e.pointerId);
    } catch {
      // ignore if capture unavailable
    }
    activePointerIdRef.current = e.pointerId;
    lastPtRef.current = null;

    const rect = canvas.getBoundingClientRect();
    const nx = (e.clientX - rect.left) / Math.max(1, rect.width);
    const ny = (e.clientY - rect.top) / Math.max(1, rect.height);
    const isEraser = (e.buttons & 32) !== 0;
    const pressure = e.pointerType === "pen" ? e.pressure : 0.6;

    setSample({
      x: Math.max(0, Math.min(1, nx)),
      y: Math.max(0, Math.min(1, ny)),
      pressure,
      tilt_x: e.tiltX || 0,
      tilt_y: e.tiltY || 0,
      tip_down: true,
      in_range: true,
      barrel: (e.buttons & 2) !== 0,
      eraser: isEraser,
      mode: e.pointerType === "pen" ? "win_pen" : "win_mouse",
    });

    drawPointerSample(ctx, rect, e, true);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const rect = canvas.getBoundingClientRect();
    const nx = (e.clientX - rect.left) / Math.max(1, rect.width);
    const ny = (e.clientY - rect.top) / Math.max(1, rect.height);
    const isEraser = (e.buttons & 32) !== 0;
    const isDown = (e.buttons & 1) !== 0 || isEraser;
    const pressure = e.pointerType === "pen" ? e.pressure : isDown ? 0.6 : 0;

    setSample({
      x: Math.max(0, Math.min(1, nx)),
      y: Math.max(0, Math.min(1, ny)),
      pressure,
      tilt_x: e.tiltX || 0,
      tilt_y: e.tiltY || 0,
      tip_down: isDown,
      in_range: true,
      barrel: (e.buttons & 2) !== 0,
      eraser: isEraser,
      mode: e.pointerType === "pen" ? "win_pen" : "win_mouse",
    });

    if (!isDown) {
      lastPtRef.current = null;
      return;
    }

    if (activePointerIdRef.current !== null && activePointerIdRef.current !== e.pointerId) {
      return;
    }

    const coalesced = e.nativeEvent.getCoalescedEvents?.();
    if (coalesced && coalesced.length > 0) {
      for (const ce of coalesced) {
        drawPointerSample(ctx, rect, ce, false);
      }
    } else {
      drawPointerSample(ctx, rect, e, false);
    }
  };

  const handlePointerEnd = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (activePointerIdRef.current === e.pointerId) {
      activePointerIdRef.current = null;
    }
    lastPtRef.current = null;
    setSample((prev) => (prev ? { ...prev, pressure: 0, tip_down: false } : prev));
  };

  return (
    <div className="flex h-screen flex-col bg-slate-950 p-4 text-slate-100">
      <div className="mb-3 flex items-center justify-between rounded-2xl border border-slate-800 bg-slate-900/80 px-4 py-3">
        <div className="flex items-center gap-3">
          <PenTool className="h-5 w-5 text-indigo-400" />
          <div>
            <h1 className="text-sm font-semibold">{t.penTestTitle}</h1>
          </div>
        </div>
        <div className="flex items-center gap-4 text-xs font-mono text-slate-300">
          <span>
            {t.pos}:{" "}
            {sample ? `${(sample.x * 100).toFixed(1)}%, ${(sample.y * 100).toFixed(1)}%` : "--"}
          </span>
          <span>
            {t.pressure}: {sample ? `${(sample.pressure * 100).toFixed(0)}%` : "--"}
          </span>
          <span>
            {t.tilt}:{" "}
            {sample ? `${sample.tilt_x.toFixed(0)}°, ${sample.tilt_y.toFixed(0)}°` : "--"}
          </span>
          <span className="rounded-full bg-slate-800 px-2.5 py-1 text-indigo-300">
            {sample ? sample.mode.toUpperCase() : t.ready}
          </span>
          <button
            onClick={clearCanvas}
            className="rounded-xl bg-slate-800 px-3 py-1.5 font-sans text-xs font-medium hover:bg-slate-700"
          >
            {t.clear}
          </button>
        </div>
      </div>

      <div className="relative flex-1 overflow-hidden rounded-2xl border border-slate-800 bg-slate-900/50">
        <canvas
          ref={canvasRef}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerEnd}
          onPointerCancel={handlePointerEnd}
          onPointerLeave={() => {
            lastPtRef.current = null;
          }}
          className="h-full w-full touch-none cursor-crosshair"
        />
      </div>
    </div>
  );
}

function HandwritingWindowRoot() {
  const [, , t] = useI18n();
  return <HandwritingPadView t={t} />;
}

export default function App() {
  const modeParam = new URLSearchParams(window.location.search).get("mode");
  const windowLabel = (() => {
    try {
      return getCurrentWebviewWindow().label;
    } catch {
      return "";
    }
  })();

  if (modeParam === "handwriting" || windowLabel === "handwriting") {
    return <HandwritingWindowRoot />;
  }

  const isPenTest =
    modeParam === "pen-test" ||
    window.location.hash === "#pen-test" ||
    windowLabel === "pen-test";

  if (isPenTest) {
    return <PenTestView />;
  }
  return <MainConsoleView />;
}

function MainConsoleView() {
  const [lang, setLang, t] = useI18n();
  const [tab, setTab] = useState<TabId>("connect");
  const [status, setStatus] = useState<ServerStatusDto | null>(null);
  const [pairing, setPairing] = useState<PairingPayloadDto | null>(null);
  const [adb, setAdb] = useState<AdbOverview | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const [nowSec, setNowSec] = useState(() => Math.floor(Date.now() / 1000));
  const hwTestInputRef = useRef<HTMLInputElement | null>(null);

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 3500);
  };

  const loadAll = async () => {
    try {
      const [s, a] = await Promise.all([
        invoke<ServerStatusDto>("get_server_status"),
        invoke<AdbOverview>("list_adb_devices"),
      ]);
      setStatus(s);
      setAdb(a);
    } catch (err) {
      console.error(err);
    }
  };

  const refreshPairing = async () => {
    try {
      const p = await invoke<PairingPayloadDto>("issue_pairing");
      setPairing(p);
    } catch (err) {
      showToast(String(err));
    }
  };

  useEffect(() => {
    loadAll();
    refreshPairing();
    const unlistenPromise = listen<ServerStatusDto>("server-status", (ev) => {
      setStatus(ev.payload);
    });
    const clock = setInterval(() => setNowSec(Math.floor(Date.now() / 1000)), 1000);
    return () => {
      unlistenPromise.then((u) => u());
      clearInterval(clock);
    };
  }, []);

  const remainingPairingSec = pairing ? Math.max(0, pairing.expires_at_unix - nowSec) : 0;

  const handleSelectMonitor = async (idx: number) => {
    const s = await invoke<ServerStatusDto>("select_monitor", { index: idx });
    setStatus(s);
    showToast(idx < 0 ? t.toastAllDisplays : t.toastDisplayN(idx + 1));
  };

  const handleBackendChange = async (backend: string) => {
    try {
      const s = await invoke<ServerStatusDto>("set_pen_backend", { backend });
      setStatus(s);
      showToast(t.toastBackendSwitched(backend));
    } catch (err) {
      showToast(String(err));
    }
  };

  const handleSensitivity = async (value: number) => {
    const s = await invoke<ServerStatusDto>("set_pressure_sensitivity", {
      sensitivity: value,
    });
    setStatus(s);
  };

  const handleHandwritingConfig = async (patch: Partial<HandwritingConfig>) => {
    if (!status) return;
    try {
      const nextCfg: HandwritingConfig = {
        ...status.handwriting_config,
        ...patch,
      };
      const s = await invoke<ServerStatusDto>("set_handwriting_config", {
        config: nextCfg,
      });
      setStatus(s);
    } catch (err) {
      showToast(String(err));
    }
  };

  const handlePreviewHandwritingPad = async () => {
    hwTestInputRef.current?.focus();
    try {
      await invoke("show_handwriting_pad_preview");
    } catch (err) {
      showToast(String(err));
    }
  };

  const handleConnectUsb = async (serial: string) => {
    try {
      const msg = await invoke<string>("connect_adb_usb", { serial });
      showToast(msg);
      const a = await invoke<AdbOverview>("list_adb_devices");
      setAdb(a);
    } catch (err) {
      showToast(String(err));
    }
  };

  const handleRemoveDevice = async (clientId: string) => {
    await invoke<boolean>("remove_paired_device", { clientId });
    await loadAll();
    showToast(t.toastDeviceRemoved);
  };

  const handleResetSecurity = async () => {
    const s = await invoke<ServerStatusDto>("reset_security");
    setStatus(s);
    await refreshPairing();
    showToast(t.toastSecurityReset);
  };

  const gradeBadge = (grade: string) => {
    switch (grade) {
      case "excellent":
        return "bg-emerald-500/15 text-emerald-300 border-emerald-500/30";
      case "good":
        return "bg-sky-500/15 text-sky-300 border-sky-500/30";
      case "fair":
        return "bg-amber-500/15 text-amber-300 border-amber-500/30";
      default:
        return "bg-rose-500/15 text-rose-300 border-rose-500/30";
    }
  };

  const gradeLabel = (grade: string) => {
    switch (grade) {
      case "excellent":
        return t.gradeExcellent;
      case "good":
        return t.gradeGood;
      case "fair":
        return t.gradeFair;
      default:
        return t.gradePoor;
    }
  };

  return (
    <div className="flex h-screen bg-slate-950 text-slate-100">
      {/* Sidebar */}
      <aside className="flex w-60 flex-col border-r border-slate-800/80 bg-slate-900/60 p-4">
        <div className="mb-6 flex items-center gap-3 px-2">
          <div className="flex h-10 w-10 items-center justify-center rounded-2xl bg-indigo-500/20 text-indigo-400 ring-1 ring-indigo-500/30">
            <PenTool className="h-5 w-5" />
          </div>
          <div>
            <div className="text-sm font-bold tracking-tight">OpenTabletLink</div>
          </div>
        </div>

        <nav className="flex flex-1 flex-col gap-1.5">
          {[
            { id: "connect" as TabId, label: t.navConnect, icon: QrCode },
            { id: "monitors" as TabId, label: t.navMonitors, icon: Monitor },
            { id: "profiles" as TabId, label: t.navProfiles, icon: Keyboard },
            { id: "settings" as TabId, label: t.navSettings, icon: Cpu },
            { id: "diagnostics" as TabId, label: t.navDiagnostics, icon: Activity },
          ].map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              onClick={() => setTab(id)}
              className={`flex items-center gap-3 rounded-xl px-3 py-2.5 text-sm font-medium transition ${
                tab === id
                  ? "bg-indigo-500/20 text-indigo-200 ring-1 ring-indigo-500/40"
                  : "text-slate-400 hover:bg-slate-800/70 hover:text-slate-200"
              }`}
            >
              <Icon className="h-4 w-4" />
              {label}
            </button>
          ))}
        </nav>

        <button
          onClick={() => invoke("open_pen_test_window")}
          className="mb-3 flex items-center justify-center gap-2 rounded-xl border border-indigo-500/30 bg-indigo-500/10 px-3 py-2.5 text-xs font-semibold text-indigo-300 transition hover:bg-indigo-500/20"
        >
          <PenTool className="h-3.5 w-3.5" />
          {t.openPenTest}
        </button>

        {/* Live Status Pill */}
        <div className="rounded-xl border border-slate-800 bg-slate-950/70 p-3 text-xs">
          <div className="flex items-center justify-between">
            <span className="text-slate-400">{t.serverStatusLabel}</span>
            <span
              className={`inline-flex items-center gap-1.5 font-medium ${
                status?.server_running ? "text-emerald-400" : "text-rose-400"
              }`}
            >
              <span
                className={`h-2 w-2 rounded-full ${
                  status?.server_running ? "bg-emerald-400" : "bg-rose-400"
                }`}
              />
              {status?.server_running ? t.online : t.error}
            </span>
          </div>
          <div className="mt-1.5 text-[11px] text-slate-400">
            {status?.connected_client
              ? t.connectedTo(
                  status.connected_client.client_name,
                  status.connected_client.transport_mode.toUpperCase()
                )
              : t.waitingTablet}
          </div>
          <div className="mt-2 border-t border-slate-800/80 pt-2 text-[11px]">
            <div className="flex items-center justify-between text-slate-500">
              <span>{t.activeAppLabel}</span>
              {status?.active_profile_name && (
                <span className="truncate pl-2 font-medium text-indigo-300">
                  {status.active_profile_name}
                </span>
              )}
            </div>
            <div className="mt-0.5 truncate font-mono text-[10px] text-slate-300">
              {status?.foreground_app?.process_name ?? t.noActiveApp}
            </div>
          </div>
        </div>
      </aside>

      {/* Main Content */}
      <main className="relative flex-1 overflow-y-auto p-6">
        {toast && (
          <div className="fixed right-6 top-5 z-50 rounded-xl border border-indigo-500/40 bg-slate-900 px-4 py-2.5 text-xs font-medium text-indigo-200 shadow-lg">
            {toast}
          </div>
        )}

        {status?.server_error && (
          <div className="mb-4 rounded-xl border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-200">
            {status.server_error}
          </div>
        )}

        {tab === "connect" && (
          <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
            {/* Wi-Fi QR Pairing Card */}
            <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-5">
              <div className="mb-4 flex items-center justify-between">
                <div className="flex items-center gap-2.5">
                  <Wifi className="h-5 w-5 text-indigo-400" />
                  <div>
                    <h2 className="text-base font-semibold">{t.wifiPairing}</h2>
                    <p className="text-xs text-slate-400">{t.scanWithAndroid}</p>
                  </div>
                </div>
                <button
                  onClick={refreshPairing}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-slate-800 px-3 py-1.5 text-xs font-medium hover:bg-slate-700"
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                  {t.newQr}
                </button>
              </div>

              <div className="flex flex-col items-center rounded-2xl bg-slate-950/70 p-5">
                {pairing ? (
                  <>
                    <div className="rounded-2xl bg-white p-3.5 shadow-md">
                      <QRCodeSVG value={pairing.pair_url} size={184} level="M" />
                    </div>
                    <div className="mt-4 flex items-center gap-3">
                      <span className="rounded-lg bg-indigo-500/15 px-3 py-1 font-mono text-base font-bold tracking-widest text-indigo-300 ring-1 ring-indigo-500/30">
                        {pairing.short_code}
                      </span>
                      <span className="text-xs text-slate-400">
                        {remainingPairingSec > 0
                          ? t.expiresIn(
                              `${Math.floor(remainingPairingSec / 60)}:${String(
                                remainingPairingSec % 60
                              ).padStart(2, "0")}`
                            )
                          : t.expiredClickNewQr}
                      </span>
                    </div>
                    <div className="mt-3 w-full space-y-1 text-center text-[11px] font-mono text-slate-400">
                      <div>
                        {t.lanLabel}: {pairing.lan_ips.join(", ") || t.noIpv4} :{pairing.lan_port}
                      </div>
                      <div className="truncate">
                        {t.certSha}: {pairing.cert_fingerprint.slice(0, 24)}...
                      </div>
                    </div>
                  </>
                ) : (
                  <div className="py-12 text-xs text-slate-400">{t.generatingQr}</div>
                )}
              </div>
            </section>

            {/* USB Cable Card */}
            <section className="flex flex-col justify-between rounded-2xl border border-slate-800 bg-slate-900/60 p-5">
              <div>
                <div className="mb-4 flex items-center justify-between">
                  <div className="flex items-center gap-2.5">
                    <Usb className="h-5 w-5 text-cyan-400" />
                    <h2 className="text-base font-semibold">{t.usbCable}</h2>
                  </div>
                  <button
                    onClick={loadAll}
                    className="inline-flex items-center gap-1.5 rounded-xl bg-slate-800 px-3 py-1.5 text-xs font-medium hover:bg-slate-700"
                  >
                    <RefreshCw className="h-3.5 w-3.5" />
                    {t.scanUsb}
                  </button>
                </div>

                <div className="mb-3 rounded-xl border border-slate-800 bg-slate-950/60 p-3 text-xs text-slate-300">
                  {adb?.diagnostic ?? t.checkingAdb}
                </div>

                <div className="space-y-2">
                  {adb?.devices.map((dev) => (
                    <div
                      key={dev.serial}
                      className="flex items-center justify-between rounded-xl border border-slate-800 bg-slate-950/70 px-3.5 py-2.5"
                    >
                      <div>
                        <div className="text-sm font-medium">{dev.model}</div>
                        <div className="font-mono text-[11px] text-slate-400">
                          {dev.serial} · {dev.state}
                        </div>
                      </div>
                      {dev.state === "device" ? (
                        <button
                          onClick={() => handleConnectUsb(dev.serial)}
                          className={`rounded-xl px-3 py-1.5 text-xs font-semibold ${
                            dev.reverse_active
                              ? "bg-emerald-500/20 text-emerald-300 ring-1 ring-emerald-500/40"
                              : "bg-cyan-500/20 text-cyan-200 ring-1 ring-cyan-500/40 hover:bg-cyan-500/30"
                          }`}
                        >
                          {dev.reverse_active ? t.tunnelActive : t.connectUsb}
                        </button>
                      ) : (
                        <span className="text-xs text-amber-400">{t.authorizeOnTablet}</span>
                      )}
                    </div>
                  ))}
                </div>
              </div>

              {/* Paired Devices List */}
              <div className="mt-6 border-t border-slate-800 pt-4">
                <div className="mb-2 flex items-center justify-between">
                  <span className="flex items-center gap-1.5 text-xs font-semibold text-slate-300">
                    <ShieldCheck className="h-4 w-4 text-emerald-400" />
                    {t.pairedDevices(status?.paired_devices.length ?? 0)}
                  </span>
                  <button
                    onClick={handleResetSecurity}
                    className="text-[11px] text-rose-400 hover:underline"
                  >
                    {t.resetCertPairings}
                  </button>
                </div>
                {status?.paired_devices.length ? (
                  <div className="max-h-36 space-y-1.5 overflow-y-auto">
                    {status.paired_devices.map((d) => (
                      <div
                        key={d.client_id}
                        className="flex items-center justify-between rounded-lg bg-slate-950/60 px-3 py-2 text-xs"
                      >
                        <div>
                          <div className="font-medium text-slate-200">{d.client_name}</div>
                          <div className="font-mono text-[10px] text-slate-500">
                            {d.client_id.slice(0, 14)}...
                          </div>
                        </div>
                        <button
                          onClick={() => handleRemoveDevice(d.client_id)}
                          className="rounded-lg p-1.5 text-slate-400 hover:bg-rose-500/15 hover:text-rose-300"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    ))}
                  </div>
                ) : (
                  <p className="text-xs text-slate-500">{t.noPairedYet}</p>
                )}
              </div>
            </section>
          </div>
        )}

        {tab === "monitors" && status && (
          <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-5">
            <div className="mb-4 flex items-center justify-between">
              <h2 className="text-base font-semibold">{t.targetDisplayMapping}</h2>
              <div className="flex gap-2">
                <button
                  onClick={() => handleSelectMonitor(-1)}
                  className={`rounded-xl px-3 py-1.5 text-xs font-medium ${
                    status.selected_monitor_index < 0
                      ? "bg-indigo-500 text-white"
                      : "bg-slate-800 text-slate-300 hover:bg-slate-700"
                  }`}
                >
                  {t.allDisplays}
                </button>
                <button
                  onClick={async () => setStatus(await invoke("refresh_monitors"))}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-slate-800 px-3 py-1.5 text-xs font-medium hover:bg-slate-700"
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                  {t.refresh}
                </button>
              </div>
            </div>

            <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
              {status.monitors.map((m) => {
                const selected = status.selected_monitor_index === m.index;
                return (
                  <button
                    key={m.index}
                    onClick={() => handleSelectMonitor(m.index)}
                    className={`flex flex-col items-start rounded-2xl border p-4 text-left transition ${
                      selected
                        ? "border-indigo-400 bg-indigo-500/15 ring-1 ring-indigo-500/40"
                        : "border-slate-800 bg-slate-950/60 hover:border-slate-700"
                    }`}
                  >
                    <div className="flex w-full items-center justify-between">
                      <span className="text-sm font-semibold">{m.name}</span>
                      {m.is_primary && (
                        <span className="rounded-full bg-indigo-500/20 px-2 py-0.5 text-[10px] font-medium text-indigo-300">
                          {t.primary}
                        </span>
                      )}
                    </div>
                    <div className="mt-2 font-mono text-xs text-slate-400">
                      {m.width} × {m.height} · {t.offset} ({m.x}, {m.y})
                    </div>
                    <div className="mt-1 text-[11px] text-slate-500">
                      {t.scale} {(m.scale_factor * 100).toFixed(0)}% · {t.rotation}{" "}
                      {m.rotation_degrees}°
                    </div>
                  </button>
                );
              })}
            </div>
          </section>
        )}

        {tab === "profiles" && status && (
          <AppProfilesTab
            status={status}
            t={t}
            onStatusUpdated={setStatus}
            showToast={showToast}
          />
        )}

        {tab === "settings" && status && (
          <div className="space-y-6">
            {/* Language Setting Card */}
            <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-5">
              <div className="mb-3 flex items-center gap-2">
                <Globe className="h-4 w-4 text-indigo-400" />
                <div>
                  <h2 className="text-base font-semibold">{t.language}</h2>
                  <p className="text-xs text-slate-400">{t.languageDesc}</p>
                </div>
              </div>
              <div className="flex flex-wrap gap-2">
                {LANGUAGE_OPTIONS.map((opt) => {
                  const active = lang === opt.value;
                  return (
                    <button
                      key={opt.value}
                      onClick={() => setLang(opt.value)}
                      className={`rounded-xl border px-3.5 py-2 text-xs font-medium transition ${
                        active
                          ? "border-indigo-400 bg-indigo-500/20 text-indigo-200"
                          : "border-slate-800 bg-slate-950/60 text-slate-300 hover:border-slate-700"
                      }`}
                    >
                      {opt.value === "system" ? t.followSystem : opt.nativeLabel}
                    </button>
                  );
                })}
              </div>
            </section>

            {/* Floating Handwriting Input Pad Card */}
            <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-5">
              <div className="mb-4 flex flex-wrap items-start justify-between gap-3">
                <div className="flex items-start gap-2.5">
                  <PenTool className="mt-0.5 h-4 w-4 text-indigo-400" />
                  <div>
                    <h2 className="text-base font-semibold">{t.hwSettingsTitle}</h2>
                    <p className="text-xs text-slate-400">{t.hwSettingsDesc}</p>
                  </div>
                </div>
                <label className="inline-flex cursor-pointer items-center gap-2 rounded-xl border border-slate-800 bg-slate-950/70 px-3 py-1.5 text-xs font-medium text-slate-200">
                  <input
                    type="checkbox"
                    checked={status.handwriting_config.enabled}
                    onChange={(e) =>
                      handleHandwritingConfig({ enabled: e.target.checked })
                    }
                    className="h-4 w-4 accent-indigo-500"
                  />
                  {t.hwEnableLabel}
                </label>
              </div>

              <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
                <div className="rounded-xl border border-slate-800 bg-slate-950/60 p-3.5">
                  <label className="mb-1.5 block text-xs font-medium text-slate-300">
                    {t.hwRecognizerLabel}
                  </label>
                  {status.installed_recognizers.length > 0 ? (
                    <select
                      value={status.handwriting_config.recognizer_name}
                      onChange={(e) =>
                        handleHandwritingConfig({ recognizer_name: e.target.value })
                      }
                      className="w-full rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-100 focus:border-indigo-400 focus:outline-none"
                    >
                      {status.installed_recognizers.map((r) => (
                        <option key={r.name} value={r.name}>
                          [{r.short_label}] {r.name}
                        </option>
                      ))}
                    </select>
                  ) : (
                    <div className="text-xs text-amber-300/80">{t.hwNoRecognizer}</div>
                  )}
                </div>

                <div className="rounded-xl border border-slate-800 bg-slate-950/60 p-3.5">
                  <div className="mb-1.5 flex items-center justify-between text-xs">
                    <span className="font-medium text-slate-300">
                      {t.hwAutoCommitLabel}
                    </span>
                    <span className="font-mono font-semibold text-indigo-300">
                      {status.handwriting_config.auto_commit_ms} ms
                    </span>
                  </div>
                  <input
                    type="range"
                    min={400}
                    max={1500}
                    step={50}
                    value={status.handwriting_config.auto_commit_ms}
                    onChange={(e) =>
                      handleHandwritingConfig({
                        auto_commit_ms: parseInt(e.target.value, 10),
                      })
                    }
                    className="w-full accent-indigo-500"
                  />
                </div>
              </div>

              <div className="mt-4 flex flex-wrap items-center gap-3">
                <input
                  ref={hwTestInputRef}
                  type="text"
                  placeholder={t.hwTestInputPlaceholder}
                  className="min-w-[240px] flex-1 rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-100 placeholder:text-slate-500 focus:border-indigo-400 focus:outline-none"
                />
                <button
                  type="button"
                  onClick={handlePreviewHandwritingPad}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-500/20 px-3.5 py-2 text-xs font-semibold text-indigo-200 ring-1 ring-indigo-500/40 hover:bg-indigo-500/30"
                >
                  <PenTool className="h-3.5 w-3.5" />
                  {t.hwPreviewBtn}
                </button>
              </div>
            </section>

            <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-5">
              <h2 className="mb-1 text-base font-semibold">{t.penBackendTitle}</h2>
              <p className="mb-4 text-xs text-slate-400">{t.penBackendDesc}</p>
              <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
                <button
                  onClick={() => handleBackendChange("synthetic")}
                  className={`rounded-2xl border p-4 text-left transition ${
                    status.active_pen_backend === "synthetic"
                      ? "border-indigo-400 bg-indigo-500/15"
                      : "border-slate-800 bg-slate-950/60 hover:border-slate-700"
                  }`}
                >
                  <div className="flex items-center justify-between">
                    <span className="text-sm font-semibold">{t.syntheticRecommended}</span>
                    <span className="rounded-full bg-emerald-500/15 px-2 py-0.5 text-[10px] text-emerald-300">
                      {status.subpixel_pen_available ? t.subpixelReady : t.standard}
                    </span>
                  </div>
                  <p className="mt-1.5 text-xs text-slate-400">{t.syntheticDesc}</p>
                </button>

                <button
                  onClick={() => handleBackendChange("vmulti")}
                  className={`rounded-2xl border p-4 text-left transition ${
                    status.active_pen_backend === "vmulti"
                      ? "border-indigo-400 bg-indigo-500/15"
                      : "border-slate-800 bg-slate-950/60 hover:border-slate-700"
                  }`}
                >
                  <div className="flex items-center justify-between">
                    <span className="text-sm font-semibold">{t.vmultiDriver}</span>
                    <span
                      className={`rounded-full px-2 py-0.5 text-[10px] ${
                        status.vmulti_available
                          ? "bg-emerald-500/15 text-emerald-300"
                          : "bg-slate-800 text-slate-400"
                      }`}
                    >
                      {status.vmulti_available ? t.detected : t.notInstalled}
                    </span>
                  </div>
                  <p className="mt-1.5 text-xs text-slate-400">{t.vmultiDesc}</p>
                </button>
              </div>
            </section>

            <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-5">
              <div className="mb-3 flex items-center justify-between">
                <div>
                  <h2 className="text-base font-semibold">{t.pressureCurveTitle}</h2>
                  <p className="text-xs text-slate-400">{t.pressureCurveDesc}</p>
                </div>
                <span className="font-mono text-sm font-semibold text-indigo-300">
                  {(status.pressure_sensitivity * 100).toFixed(0)}%
                </span>
              </div>
              <input
                type="range"
                min={0.5}
                max={3.0}
                step={0.05}
                value={status.pressure_sensitivity}
                onChange={(e) => handleSensitivity(parseFloat(e.target.value))}
                className="w-full accent-indigo-500"
              />
            </section>

            <section className="rounded-2xl border border-cyan-500/30 bg-cyan-500/5 p-5">
              <div className="flex items-center gap-2.5 text-cyan-300">
                <Gamepad2 className="h-5 w-5" />
                <h2 className="text-base font-semibold">{t.osuReadyTitle}</h2>
              </div>
              <p className="mt-1.5 text-xs text-slate-300">{t.osuReadyDesc}</p>
            </section>
          </div>
        )}

        {tab === "diagnostics" && status && (
          <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-5">
            <div className="mb-5 flex items-center justify-between">
              <div>
                <h2 className="text-base font-semibold">{t.linkQualityTitle}</h2>
                <p className="text-xs text-slate-400">{status.link_metrics.diagnosis}</p>
              </div>
              <span
                className={`rounded-full border px-3 py-1 text-xs font-semibold ${gradeBadge(
                  status.link_metrics.grade
                )}`}
              >
                {gradeLabel(status.link_metrics.grade)}
              </span>
            </div>

            <div className="grid grid-cols-2 gap-4 md:grid-cols-4">
              {[
                {
                  label: t.effectiveRate,
                  value: `${status.link_metrics.effective_hz.toFixed(0)} Hz`,
                },
                {
                  label: t.intervalP50,
                  value: `${status.link_metrics.age_p50_ms.toFixed(1)} ms`,
                },
                {
                  label: t.intervalP95,
                  value: `${status.link_metrics.age_p95_ms.toFixed(1)} ms`,
                },
                {
                  label: t.stallsLabel,
                  value: `${status.link_metrics.stalls_in_window} (${t.maxMs(
                    status.link_metrics.longest_stall_ms
                  )})`,
                },
              ].map((m) => (
                <div
                  key={m.label}
                  className="rounded-2xl border border-slate-800 bg-slate-950/70 p-4"
                >
                  <div className="text-[11px] text-slate-400">{m.label}</div>
                  <div className="mt-1 font-mono text-lg font-bold text-slate-100">{m.value}</div>
                </div>
              ))}
            </div>
          </section>
        )}
      </main>
    </div>
  );
}

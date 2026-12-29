import React, { useCallback, useEffect, useState } from "react";
import {
  Mic,
  VolumeX,
  Volume2,
  Settings,
  Power,
  ShieldAlert,
  RotateCcw,
  Radio,
  Waves,
} from "lucide-react";
import {
  DEFAULT_PARAMS,
  DEFAULT_STATUS,
  DeviceList,
  EngineParams,
  EngineStatus,
  FALLBACK_PRESETS,
  HumFilterMode,
  StreamConfig,
  VocalPreset,
} from "./lib/types";
import {
  clearNoiseProfile,
  clearNotches,
  getPresets,
  getStatus,
  learnNoiseProfile,
  listAudioDevices,
  setKeyDetect,
  startEngine,
  startLatencyProbe,
  stopEngine,
  updateParams,
} from "./lib/api";
import { ChannelFader } from "./components/ChannelFader";
import { SpectrumHowlGraph } from "./components/SpectrumHowlGraph";
import { SettingsDrawer } from "./components/SettingsDrawer";
import { AutotunePanel } from "./components/AutotunePanel";

interface KnobRowProps {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  display: string;
  onChange: (v: number) => void;
  accent?: "cyan" | "amber";
}

const KnobRow: React.FC<KnobRowProps> = ({
  label,
  value,
  min,
  max,
  step,
  display,
  onChange,
  accent = "cyan",
}) => (
  <label className="ctrl-row">
    <div className="ctrl-head">
      <span>{label}</span>
      <b>{display}</b>
    </div>
    <input
      type="range"
      className={`h-slider h-${accent}`}
      min={min}
      max={max}
      step={step}
      value={value}
      onChange={(e) => onChange(parseFloat(e.target.value))}
    />
  </label>
);

export function App() {
  const [params, setParams] = useState<EngineParams>(DEFAULT_PARAMS);
  const [presets, setPresets] = useState<VocalPreset[]>(FALLBACK_PRESETS);
  const [activePreset, setActivePreset] = useState<string>("karaoke");
  const [devices, setDevices] = useState<DeviceList>({ inputs: [], outputs: [] });
  const [config, setConfig] = useState<StreamConfig>({
    input_device_id: null,
    output_device_id: null,
    input_mode: "shared_raw",
    output_mode: "shared_low_latency",
    buffer_frames: 256,
  });
  const [status, setStatus] = useState<EngineStatus>(DEFAULT_STATUS);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [uiError, setUiError] = useState<string | null>(null);

  const refreshDevices = useCallback(async () => {
    try {
      const list = await listAudioDevices();
      setDevices(list);
    } catch (e) {
      setUiError(String(e));
    }
  }, []);

  useEffect(() => {
    refreshDevices();
    getPresets().then(setPresets).catch(() => {});
  }, [refreshDevices]);

  // Poll engine telemetry at ~30 fps while running (slow poll when idle)
  useEffect(() => {
    const ms = status.running ? 33 : 250;
    const timer = window.setInterval(async () => {
      try {
        const next = await getStatus();
        setStatus(next);
        const dt = next.telemetry;
        if (
          dt.key_detect_active &&
          dt.detected_key_root !== null &&
          dt.detected_key_confidence >= 0.52
        ) {
          const targetScale = dt.detected_key_minor ? "minor" : "major";
          setParams((prev) => {
            if (
              !prev.autotune_follow_key ||
              (prev.autotune_root === dt.detected_key_root &&
                prev.autotune_scale === targetScale)
            ) {
              return prev;
            }
            return {
              ...prev,
              autotune_root: dt.detected_key_root!,
              autotune_scale: targetScale,
            };
          });
        }
      } catch {
        // ignore transient poll errors
      }
    }, ms);
    return () => window.clearInterval(timer);
  }, [status.running]);

  const handleToggleKeyDetect = useCallback(async () => {
    setUiError(null);
    try {
      await setKeyDetect(!status.telemetry.key_detect_active, config.output_device_id);
      setStatus(await getStatus());
    } catch (e) {
      setUiError(String(e));
    }
  }, [status.telemetry.key_detect_active, config.output_device_id]);

  const patchParams = useCallback((patch: Partial<EngineParams>, custom = false) => {
    setParams((prev) => {
      const next = { ...prev, ...patch };
      updateParams(next).catch(() => {});
      return next;
    });
    if (custom) setActivePreset("custom");
  }, []);

  const applyPreset = useCallback(
    (preset: VocalPreset) => {
      setActivePreset(preset.id);
      patchParams({
        echo_mix: preset.echo_mix,
        echo_time_ms: preset.echo_time_ms,
        echo_feedback: preset.echo_feedback,
        echo_tone_hz: preset.echo_tone_hz,
        reverb_mix: preset.reverb_mix,
        reverb_size: preset.reverb_size,
        reverb_damp: preset.reverb_damp,
        reverb_predelay_ms: preset.reverb_predelay_ms,
        eq_low_db: preset.eq_low_db,
        eq_mid_db: preset.eq_mid_db,
        eq_high_db: preset.eq_high_db,
        comp_amount: preset.comp_amount,
      });
    },
    [patchParams]
  );

  const toggleRun = async () => {
    setBusy(true);
    setUiError(null);
    try {
      if (status.running) {
        await stopEngine();
      } else {
        await updateParams(params);
        await startEngine(config);
      }
      setStatus(await getStatus());
    } catch (e) {
      setUiError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleConfigChange = async (next: StreamConfig) => {
    setConfig(next);
    if (status.running) {
      setUiError(null);
      try {
        await startEngine(next);
        setStatus(await getStatus());
      } catch (e) {
        setUiError(String(e));
      }
    }
  };

  const tel = status.telemetry;
  const totalEstLat = status.running
    ? status.stream_latency_ms + tel.algo_latency_ms
    : tel.algo_latency_ms;
  const shownLat = tel.measured_latency_ms ?? totalEstLat;
  const latClass = !status.running
    ? "lat-idle"
    : shownLat < 18
      ? "lat-good"
      : shownLat < 35
        ? "lat-ok"
        : "lat-bad";

  return (
    <div className="console">
      {/* Top Studio Bar */}
      <header className="topbar">
        <div className="brand">
          <div className="logo-mark">
            <Mic size={18} />
          </div>
          <div>
            <h1>KaraStudio</h1>
            <p>WASAPI Low-Latency Console · 48 kHz</p>
          </div>
        </div>

        <div className="top-status">
          <div className={`lat-badge ${latClass}`}>
            <span className="dot" />
            <span>
              {status.running ? (
                <>
                  {tel.measured_latency_ms !== null ? "Thật" : "Ước tính"}:{" "}
                  <b>{shownLat.toFixed(1)} ms</b>
                </>
              ) : (
                "Chờ bật mic"
              )}
            </span>
          </div>

          {status.running && (
            <span className="mode-chip" title="Chế độ audio Windows đang hoạt động">
              {status.active_output_mode}
            </span>
          )}
        </div>

        <div className="top-actions">
          <button
            className={`btn-mute ${params.muted ? "active" : ""}`}
            onClick={() => patchParams({ muted: !params.muted })}
            title="Tắt tiếng khẩn cấp"
          >
            {params.muted ? <VolumeX size={16} /> : <Volume2 size={16} />}
            <span>{params.muted ? "ĐÃ MUTE" : "MUTE"}</span>
          </button>

          <button
            className="btn-icon"
            onClick={() => setSettingsOpen(true)}
            title="Cài đặt thiết bị & WASAPI"
          >
            <Settings size={17} />
          </button>

          <button
            className={`btn-power ${status.running ? "on" : ""}`}
            onClick={toggleRun}
            disabled={busy}
          >
            <Power size={16} />
            <span>{status.running ? "Dừng" : "Bắt đầu hát"}</span>
          </button>
        </div>
      </header>

      {(uiError || status.error) && (
        <div className="error-banner">{uiError ?? status.error}</div>
      )}

      {/* Main 3-Column Studio Grid */}
      <main className="studio-grid">
        {/* Left: Mixer Strip */}
        <section className="panel mixer-panel">
          <div className="panel-title">
            <span>Mixer</span>
            <span className="mini-tag">Zero-Alloc DSP</span>
          </div>
          <div className="faders-row">
            <ChannelFader
              label="MIC IN"
              sublabel="Đầu vào thô"
              db={tel.mic_in_db}
              peakDb={tel.mic_in_peak_db}
              value={params.mic_gain}
              min={0}
              max={2.5}
              step={0.01}
              valueLabel={`${Math.round(params.mic_gain * 100)}%`}
              accent="cyan"
              onChange={(v) => patchParams({ mic_gain: v })}
            />
            <ChannelFader
              label="VOICE"
              sublabel="Sau xử lý"
              db={tel.voice_db}
              grDb={tel.comp_gr_db}
              accent="amber"
            />
            <ChannelFader
              label="OUT"
              sublabel="Tổng ra loa"
              db={tel.out_db}
              peakDb={tel.out_peak_db}
              value={params.master_gain}
              min={0}
              max={1.5}
              step={0.01}
              valueLabel={`${Math.round(params.master_gain * 100)}%`}
              accent="violet"
              onChange={(v) => patchParams({ master_gain: v })}
            />
          </div>
          <div className="mixer-foot">
            <span className={`pill ${tel.gate_open ? "pill-ok" : "pill-muted"}`}>
              Gate: {params.gate_enabled ? (tel.gate_open ? "Mở" : "Đóng") : "Tắt"}
            </span>
            <span className={`pill ${tel.duck_db < -0.5 ? "pill-danger" : "pill-muted"}`}>
              Duck: {tel.duck_db.toFixed(1)} dB
            </span>
          </div>
        </section>

        {/* Center: Presets + Echo / Reverb / EQ */}
        <section className="panel fx-panel">
          <div className="panel-title">
            <span>
              <Waves size={14} className="inline-ico" /> Hiệu ứng hát
            </span>
            <span className="mini-tag">Ping-Pong + Freeverb</span>
          </div>

          <div className="preset-row">
            {presets.map((pr) => (
              <button
                key={pr.id}
                className={`chip ${activePreset === pr.id ? "active" : ""}`}
                onClick={() => applyPreset(pr)}
                title={pr.description}
              >
                {pr.name}
              </button>
            ))}
          </div>

          <div className="fx-cards">
            <div className="subcard">
              <h3>Echo (Stereo Ping-Pong)</h3>
              <KnobRow
                label="Mức Echo"
                value={params.echo_mix}
                min={0}
                max={1}
                step={0.01}
                display={`${Math.round(params.echo_mix * 100)}%`}
                onChange={(v) => patchParams({ echo_mix: v }, true)}
              />
              <KnobRow
                label="Độ trễ lặp"
                value={params.echo_time_ms}
                min={60}
                max={800}
                step={5}
                display={`${Math.round(params.echo_time_ms)} ms`}
                onChange={(v) => patchParams({ echo_time_ms: v }, true)}
              />
              <KnobRow
                label="Số lần lặp"
                value={params.echo_feedback}
                min={0}
                max={0.85}
                step={0.01}
                display={`${Math.round(params.echo_feedback * 100)}%`}
                onChange={(v) => patchParams({ echo_feedback: v }, true)}
              />
              <KnobRow
                label="Độ ấm (LPF)"
                value={params.echo_tone_hz}
                min={1200}
                max={8000}
                step={50}
                display={`${(params.echo_tone_hz / 1000).toFixed(1)} kHz`}
                onChange={(v) => patchParams({ echo_tone_hz: v }, true)}
              />
            </div>

            <div className="subcard">
              <h3>Reverb (Phòng vang Stereo)</h3>
              <KnobRow
                label="Mức Reverb"
                value={params.reverb_mix}
                min={0}
                max={1}
                step={0.01}
                display={`${Math.round(params.reverb_mix * 100)}%`}
                onChange={(v) => patchParams({ reverb_mix: v }, true)}
              />
              <KnobRow
                label="Độ rộng phòng"
                value={params.reverb_size}
                min={0.05}
                max={0.98}
                step={0.01}
                display={`${Math.round(params.reverb_size * 100)}%`}
                onChange={(v) => patchParams({ reverb_size: v }, true)}
              />
              <KnobRow
                label="Pre-delay"
                value={params.reverb_predelay_ms}
                min={0}
                max={120}
                step={1}
                display={`${Math.round(params.reverb_predelay_ms)} ms`}
                onChange={(v) => patchParams({ reverb_predelay_ms: v }, true)}
              />
              <KnobRow
                label="Độ mượt (Damp)"
                value={params.reverb_damp}
                min={0}
                max={0.95}
                step={0.01}
                display={`${Math.round(params.reverb_damp * 100)}%`}
                onChange={(v) => patchParams({ reverb_damp: v }, true)}
              />
            </div>
          </div>

          <div className="subcard eq-card">
            <h3>EQ 3 dải &amp; Nén giọng (Compressor)</h3>
            <div className="eq-grid">
              <KnobRow
                label="Trầm (Bass)"
                value={params.eq_low_db}
                min={-12}
                max={12}
                step={0.5}
                display={`${params.eq_low_db > 0 ? "+" : ""}${params.eq_low_db.toFixed(1)} dB`}
                onChange={(v) => patchParams({ eq_low_db: v }, true)}
              />
              <KnobRow
                label="Trung (Mid)"
                value={params.eq_mid_db}
                min={-12}
                max={12}
                step={0.5}
                display={`${params.eq_mid_db > 0 ? "+" : ""}${params.eq_mid_db.toFixed(1)} dB`}
                onChange={(v) => patchParams({ eq_mid_db: v }, true)}
              />
              <KnobRow
                label="Cao (Air)"
                value={params.eq_high_db}
                min={-12}
                max={12}
                step={0.5}
                display={`${params.eq_high_db > 0 ? "+" : ""}${params.eq_high_db.toFixed(1)} dB`}
                onChange={(v) => patchParams({ eq_high_db: v }, true)}
              />
              <KnobRow
                label="Độ dày (Comp)"
                value={params.comp_amount}
                min={0}
                max={1}
                step={0.01}
                display={`${Math.round(params.comp_amount * 100)}%`}
                accent="amber"
                onChange={(v) => patchParams({ comp_amount: v }, true)}
              />
            </div>
          </div>
        </section>

        {/* Right: Anti-Feedback, Noise Cleanup, Auto-Tune Roadmap */}
        <section className="panel protect-panel">
          <div className="panel-title">
            <span>
              <ShieldAlert size={14} className="inline-ico" /> Chống hú &amp; Chống ồn
            </span>
            <button
              className="mini-btn"
              onClick={() => clearNotches().catch(() => {})}
              title="Xóa toàn bộ điểm notch đã khóa"
            >
              <RotateCcw size={12} /> Xóa notch
            </button>
          </div>

          <SpectrumHowlGraph
            spectrum={tel.spectrum}
            notches={tel.notches}
            howlDetected={tel.howl_detected}
            afsEnabled={params.afs_enabled}
          />

          {tel.notches.length > 0 && (
            <div className="notch-list">
              {tel.notches.slice(0, 6).map((n, i) => (
                <span key={`${Math.round(n.freq_hz)}-${i}`} className="notch-pill">
                  {Math.round(n.freq_hz)} Hz ({n.depth_db.toFixed(0)} dB)
                </span>
              ))}
            </div>
          )}

          <div className="subcard">
            <div className="toggle-row">
              <span>Chống hú tự động (AFS 12 khe)</span>
              <input
                type="checkbox"
                className="switch"
                checked={params.afs_enabled}
                onChange={(e) => patchParams({ afs_enabled: e.target.checked })}
              />
            </div>

            <div className="toggle-row">
              <span>
                <Radio size={12} className="inline-ico" /> Dò hú phòng (Ring-out)
              </span>
              <input
                type="checkbox"
                className="switch switch-amber"
                checked={params.ringout_mode}
                onChange={(e) => patchParams({ ringout_mode: e.target.checked })}
              />
            </div>

            <KnobRow
              label="Độ nhạy bắt hú"
              value={params.afs_sensitivity}
              min={0}
              max={1}
              step={0.01}
              display={`${Math.round(params.afs_sensitivity * 100)}%`}
              accent="amber"
              onChange={(v) => patchParams({ afs_sensitivity: v })}
            />

            <div className="toggle-row">
              <span>Dịch tần chống hú loa ngoài (±{params.freq_shift_hz.toFixed(1)} Hz)</span>
              <input
                type="checkbox"
                className="switch switch-amber"
                checked={params.freq_shift_enabled}
                onChange={(e) => patchParams({ freq_shift_enabled: e.target.checked })}
              />
            </div>
          </div>

          <div className="subcard">
            <div className="toggle-row">
              <span>Lọc rè điện &amp; nhiễu nền (2.7 ms)</span>
              <input
                type="checkbox"
                className="switch"
                checked={params.denoise_enabled}
                onChange={(e) => patchParams({ denoise_enabled: e.target.checked })}
              />
            </div>

            <KnobRow
              label="Mức khử nhiễu"
              value={params.denoise_strength}
              min={0}
              max={1}
              step={0.01}
              display={`${Math.round(params.denoise_strength * 100)}%`}
              onChange={(v) => patchParams({ denoise_strength: v })}
            />

            <div className="noise-profile-row">
              <button
                className={`mini-btn ${tel.denoise_learning ? "key-btn active" : ""}`}
                onClick={() => learnNoiseProfile().catch(() => {})}
                disabled={!status.running || tel.denoise_learning}
                title="Giữ yên lặng ~1.5 giây để app học đúng tiếng rè/nhiễu nền của mic và trừ ra kể cả khi đang hát"
              >
                {tel.denoise_learning
                  ? `Đang học (${Math.round(tel.denoise_learn_progress * 100)}%)`
                  : "Học ồn nền (1.5s)"}
              </button>
              {tel.denoise_has_profile && (
                <button
                  className="mini-btn"
                  onClick={() => clearNoiseProfile().catch(() => {})}
                >
                  Xóa mẫu
                </button>
              )}
              <span className={`pill ${tel.denoise_has_profile ? "pill-ok" : "pill-muted"}`}>
                {tel.denoise_has_profile ? "Đã học mẫu" : "Tự dò"}
              </span>
            </div>

            <div className="toggle-row">
              <span>Cổng nhiễu (Noise Gate)</span>
              <input
                type="checkbox"
                className="switch"
                checked={params.gate_enabled}
                onChange={(e) => patchParams({ gate_enabled: e.target.checked })}
              />
            </div>

            <KnobRow
              label="Ngưỡng mở mic"
              value={params.gate_threshold_db}
              min={-80}
              max={-25}
              step={1}
              display={`${Math.round(params.gate_threshold_db)} dB`}
              onChange={(v) => patchParams({ gate_threshold_db: v })}
            />

            <div className="toggle-row">
              <span>AI RNNoise (+10 ms)</span>
              <input
                type="checkbox"
                className="switch"
                checked={params.rnnoise_enabled}
                disabled={!tel.rnnoise_available}
                onChange={(e) => patchParams({ rnnoise_enabled: e.target.checked })}
              />
            </div>

            <div className="hum-row">
              <span>Lọc ù 10 hài:</span>
              <div className="seg">
                {(["off", "hz50", "hz60"] as HumFilterMode[]).map((m) => (
                  <button
                    key={m}
                    className={params.hum_filter === m ? "active" : ""}
                    onClick={() => patchParams({ hum_filter: m })}
                  >
                    {m === "off" ? "Tắt" : m === "hz50" ? "50 Hz" : "60 Hz"}
                  </button>
                ))}
              </div>
            </div>
          </div>

          <AutotunePanel
            params={params}
            telemetry={tel}
            onPatch={(patch) => patchParams(patch)}
            onToggleKeyDetect={handleToggleKeyDetect}
          />
        </section>
      </main>

      <SettingsDrawer
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        devices={devices}
        config={config}
        onChangeConfig={handleConfigChange}
        onRefreshDevices={refreshDevices}
        onStartProbe={() => startLatencyProbe().catch(() => {})}
        status={status}
        params={params}
        onImportParams={(p) => patchParams(p, true)}
      />
    </div>
  );
}

export default App;

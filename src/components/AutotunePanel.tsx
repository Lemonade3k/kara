import React from "react";
import { Sparkles, Music } from "lucide-react";
import {
  AutotuneScale,
  EngineParams,
  NOTE_NAMES,
  SCALE_OPTIONS,
  TelemetrySnapshot,
} from "../lib/types";

interface AutotunePanelProps {
  params: EngineParams;
  telemetry: TelemetrySnapshot;
  onPatch: (patch: Partial<EngineParams>) => void;
  onToggleKeyDetect: () => void;
}

const midiToNote = (midi: number) => {
  const r = Math.round(midi);
  const name = NOTE_NAMES[((r % 12) + 12) % 12];
  const oct = Math.floor(r / 12) - 1;
  return `${name}${oct}`;
};

export const AutotunePanel: React.FC<AutotunePanelProps> = ({
  params,
  telemetry,
  onPatch,
  onToggleKeyDetect,
}) => {
  const hasPitch = telemetry.pitch_voiced && telemetry.detected_midi > 20;
  const cents = hasPitch
    ? Math.round((telemetry.detected_midi - telemetry.target_midi) * 100)
    : 0;
  const needlePct = Math.max(0, Math.min(100, 50 + (cents / 50) * 50));

  const detKeyLabel =
    telemetry.detected_key_root !== null
      ? `${NOTE_NAMES[telemetry.detected_key_root % 12]}${telemetry.detected_key_minor ? "m" : ""} · ${Math.round(
          telemetry.detected_key_confidence * 100
        )}%`
      : telemetry.key_detect_active
        ? "Đang nghe nhạc..."
        : "Chưa bật";

  const applyMode = (mode: "natural" | "pop" | "hard") => {
    if (mode === "natural") {
      onPatch({
        autotune_amount: 0.65,
        autotune_retune_ms: 85,
        autotune_humanize: 0.5,
        autotune_keep_vibrato: 0.9,
      });
    } else if (mode === "pop") {
      onPatch({
        autotune_amount: 0.9,
        autotune_retune_ms: 25,
        autotune_humanize: 0.25,
        autotune_keep_vibrato: 0.5,
      });
    } else {
      onPatch({
        autotune_amount: 1.0,
        autotune_retune_ms: 1.0,
        autotune_humanize: 0.0,
        autotune_keep_vibrato: 0.0,
      });
    }
  };

  return (
    <div className={`subcard autotune-card ${params.autotune_enabled ? "at-on" : ""}`}>
      <div className="teaser-head">
        <span>
          <Sparkles size={13} className="inline-ico" /> Auto-tune &amp; Bắt tone nhạc
        </span>
        <input
          type="checkbox"
          className="switch"
          checked={params.autotune_enabled}
          onChange={(e) => onPatch({ autotune_enabled: e.target.checked })}
          aria-label="Bật Auto-tune"
        />
      </div>

      {/* Live Tuner Strip */}
      <div className="tuner-strip">
        <div className="tuner-note">
          <b>{hasPitch ? midiToNote(telemetry.detected_midi) : "–"}</b>
          <span>
            {hasPitch
              ? `${cents > 0 ? "+" : ""}${cents}c → ${midiToNote(telemetry.target_midi)}`
              : params.autotune_enabled
                ? "Hát vào mic để bắt nốt"
                : "Bật để chỉnh cao độ (~5 ms)"}
          </span>
        </div>
        <div className="tuner-bar">
          <div className="tuner-center" />
          {hasPitch && (
            <div
              className={`tuner-needle ${Math.abs(cents) < 10 ? "in-tune" : ""}`}
              style={{ left: `${needlePct}%` }}
            />
          )}
        </div>
      </div>

      {/* Key detection via WASAPI Loopback */}
      <div className="key-detect-row">
        <button
          className={`mini-btn key-btn ${telemetry.key_detect_active ? "active" : ""}`}
          onClick={onToggleKeyDetect}
          title="Nghe âm thanh nhạc nền đang phát trên Windows (YouTube/Spotify) để tự tìm tone"
        >
          <Music size={12} />
          {telemetry.key_detect_active ? "Đang bắt tone" : "Bắt tone nhạc PC"}
        </button>
        <span
          className={`pill ${
            telemetry.detected_key_root !== null ? "pill-ok" : "pill-muted"
          }`}
        >
          {detKeyLabel}
        </span>
      </div>

      <div className="toggle-row small">
        <span>Tự đổi tone theo nhạc (WASAPI Loopback)</span>
        <input
          type="checkbox"
          className="switch"
          checked={params.autotune_follow_key}
          onChange={(e) => onPatch({ autotune_follow_key: e.target.checked })}
        />
      </div>

      <div className="at-selects">
        <select
          value={params.autotune_root}
          onChange={(e) =>
            onPatch({ autotune_root: Number(e.target.value), autotune_follow_key: false })
          }
          aria-label="Tone nhạc"
        >
          {NOTE_NAMES.map((n, i) => (
            <option key={n} value={i}>
              Tone {n}
            </option>
          ))}
        </select>

        <select
          value={params.autotune_scale}
          onChange={(e) =>
            onPatch({
              autotune_scale: e.target.value as AutotuneScale,
              autotune_follow_key: false,
            })
          }
          aria-label="Thang âm"
        >
          {SCALE_OPTIONS.map((opt) => (
            <option key={opt.value} value={opt.value}>
              {opt.label}
            </option>
          ))}
        </select>
      </div>

      <div className="at-presets">
        <button className="mini-btn" onClick={() => applyMode("natural")}>
          Tự nhiên
        </button>
        <button className="mini-btn" onClick={() => applyMode("pop")}>
          Pop mượt
        </button>
        <button className="mini-btn" onClick={() => applyMode("hard")}>
          Hard-tune
        </button>
      </div>

      <div className="at-sliders">
        <label className="ctrl-row">
          <div className="ctrl-head">
            <span>Độ mạnh</span>
            <b>{Math.round(params.autotune_amount * 100)}%</b>
          </div>
          <input
            type="range"
            className="h-slider"
            min={0}
            max={1}
            step={0.01}
            value={params.autotune_amount}
            onChange={(e) => onPatch({ autotune_amount: parseFloat(e.target.value) })}
          />
        </label>

        <label className="ctrl-row">
          <div className="ctrl-head">
            <span>Tốc độ bắt nốt</span>
            <b>{params.autotune_retune_ms.toFixed(0)} ms</b>
          </div>
          <input
            type="range"
            className="h-slider h-amber"
            min={1}
            max={150}
            step={1}
            value={params.autotune_retune_ms}
            onChange={(e) => onPatch({ autotune_retune_ms: parseFloat(e.target.value) })}
          />
        </label>

        <label className="ctrl-row">
          <div className="ctrl-head">
            <span>Giữ rung giọng</span>
            <b>{Math.round(params.autotune_keep_vibrato * 100)}%</b>
          </div>
          <input
            type="range"
            className="h-slider"
            min={0}
            max={1}
            step={0.01}
            value={params.autotune_keep_vibrato}
            onChange={(e) => onPatch({ autotune_keep_vibrato: parseFloat(e.target.value) })}
          />
        </label>

        <label className="ctrl-row">
          <div className="ctrl-head">
            <span>Tự nhiên (Humanize)</span>
            <b>{Math.round(params.autotune_humanize * 100)}%</b>
          </div>
          <input
            type="range"
            className="h-slider"
            min={0}
            max={1}
            step={0.01}
            value={params.autotune_humanize}
            onChange={(e) => onPatch({ autotune_humanize: parseFloat(e.target.value) })}
          />
        </label>
      </div>
    </div>
  );
};

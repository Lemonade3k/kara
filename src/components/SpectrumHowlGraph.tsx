import React, { useEffect, useRef } from "react";
import { NotchInfo } from "../lib/types";

interface SpectrumHowlGraphProps {
  spectrum: number[];
  notches: NotchInfo[];
  howlDetected: boolean;
  afsEnabled: boolean;
}

const MIN_F = 60;
const MAX_F = 16000;
const FREQ_LABELS = [100, 250, 500, 1000, 2500, 5000, 10000];

const freqToX = (hz: number, w: number) =>
  ((Math.log(Math.max(MIN_F, Math.min(MAX_F, hz))) - Math.log(MIN_F)) /
    (Math.log(MAX_F) - Math.log(MIN_F))) *
  w;

export const SpectrumHowlGraph: React.FC<SpectrumHowlGraphProps> = ({
  spectrum,
  notches,
  howlDetected,
  afsEnabled,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const dpr = window.devicePixelRatio || 1;
    const rect = canvas.getBoundingClientRect();
    const w = Math.max(200, Math.round(rect.width));
    const h = Math.max(100, Math.round(rect.height));
    if (canvas.width !== w * dpr || canvas.height !== h * dpr) {
      canvas.width = w * dpr;
      canvas.height = h * dpr;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    // Background
    ctx.fillStyle = "#0b0f14";
    ctx.fillRect(0, 0, w, h);

    // Horizontal dB grid lines
    ctx.strokeStyle = "rgba(255,255,255,0.06)";
    ctx.lineWidth = 1;
    for (let db = -72; db <= -12; db += 18) {
      const y = ((0 - db) / 84) * (h - 18);
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(w, y);
      ctx.stroke();
    }

    // Frequency labels
    ctx.font = "10px system-ui, -apple-system, sans-serif";
    ctx.fillStyle = "rgba(203,213,225,0.45)";
    ctx.textAlign = "center";
    for (const hz of FREQ_LABELS) {
      const x = freqToX(hz, w);
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.lineTo(x, h - 16);
      ctx.stroke();
      ctx.fillText(hz >= 1000 ? `${hz / 1000}k` : `${hz}`, x, h - 4);
    }

    // Spectrum fill
    const n = spectrum.length;
    if (n > 1) {
      const grad = ctx.createLinearGradient(0, 0, 0, h - 16);
      if (howlDetected) {
        grad.addColorStop(0, "rgba(239,68,68,0.65)");
        grad.addColorStop(1, "rgba(239,68,68,0.05)");
      } else {
        grad.addColorStop(0, "rgba(45,212,191,0.55)");
        grad.addColorStop(1, "rgba(45,212,191,0.03)");
      }

      ctx.beginPath();
      ctx.moveTo(0, h - 16);
      for (let i = 0; i < n; i++) {
        const x = (i / (n - 1)) * w;
        const db = Math.max(-84, Math.min(0, spectrum[i]));
        const y = ((0 - db) / 84) * (h - 16);
        ctx.lineTo(x, y);
      }
      ctx.lineTo(w, h - 16);
      ctx.closePath();
      ctx.fillStyle = grad;
      ctx.fill();

      ctx.beginPath();
      for (let i = 0; i < n; i++) {
        const x = (i / (n - 1)) * w;
        const db = Math.max(-84, Math.min(0, spectrum[i]));
        const y = ((0 - db) / 84) * (h - 16);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.strokeStyle = howlDetected ? "#ef4444" : "#2dd4bf";
      ctx.lineWidth = 1.6;
      ctx.stroke();
    }

    // Active AFS Notch overlay markers
    if (afsEnabled && notches.length > 0) {
      for (const nt of notches) {
        const x = freqToX(nt.freq_hz, w);
        const depthPx = Math.min(h - 22, Math.abs(nt.depth_db) * 3.2);
        const grad = ctx.createLinearGradient(x - 8, 0, x + 8, 0);
        grad.addColorStop(0, "rgba(245,165,36,0)");
        grad.addColorStop(0.5, "rgba(245,165,36,0.32)");
        grad.addColorStop(1, "rgba(245,165,36,0)");
        ctx.fillStyle = grad;
        ctx.fillRect(x - 8, 0, 16, h - 16);

        // V-notch curve indicator from top
        ctx.strokeStyle = "#f5a524";
        ctx.lineWidth = 1.8;
        ctx.beginPath();
        ctx.moveTo(x - 10, 4);
        ctx.quadraticCurveTo(x - 2, 4, x, 4 + depthPx);
        ctx.quadraticCurveTo(x + 2, 4, x + 10, 4);
        ctx.stroke();
      }
    }
  }, [spectrum, notches, howlDetected, afsEnabled]);

  return (
    <div className="spectrum-box">
      <canvas ref={canvasRef} className="spectrum-canvas" />
      <div className="spectrum-badge-row">
        <span className={`pill ${howlDetected ? "pill-danger" : afsEnabled ? "pill-ok" : "pill-muted"}`}>
          {howlDetected
            ? "Phát hiện hú — đang cắt"
            : afsEnabled
              ? `AFS bật · ${notches.length}/12 notch`
              : "AFS đang tắt"}
        </span>
      </div>
    </div>
  );
};

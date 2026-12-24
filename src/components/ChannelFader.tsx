import React from "react";

interface ChannelFaderProps {
  label: string;
  sublabel: string;
  db: number;
  peakDb?: number;
  value?: number;
  min?: number;
  max?: number;
  step?: number;
  onChange?: (value: number) => void;
  valueLabel?: string;
  accent?: "cyan" | "amber" | "violet";
  grDb?: number;
}

const dbToPct = (db: number) => Math.max(0, Math.min(100, ((db + 60) / 60) * 100));

export const ChannelFader: React.FC<ChannelFaderProps> = ({
  label,
  sublabel,
  db,
  peakDb,
  value,
  min = 0,
  max = 2,
  step = 0.01,
  onChange,
  valueLabel,
  accent = "cyan",
  grDb,
}) => {
  const rmsPct = dbToPct(db);
  const peakPct = peakDb !== undefined ? dbToPct(peakDb) : rmsPct;
  const clip = peakDb !== undefined && peakDb > -1.0;

  return (
    <div className="channel-strip">
      <div className="channel-head">
        <span className="channel-name">{label}</span>
        <span className="channel-sub">{sublabel}</span>
      </div>

      <div className="channel-body">
        <div className="meter-track" aria-label={`${label} level`}>
          <div
            className={`meter-fill meter-${accent} ${clip ? "meter-clip" : ""}`}
            style={{ height: `${rmsPct}%` }}
          />
          {peakDb !== undefined && (
            <div
              className={`meter-peak ${clip ? "meter-peak-clip" : ""}`}
              style={{ bottom: `${peakPct}%` }}
            />
          )}
        </div>

        {onChange && value !== undefined ? (
          <div className="fader-wrap">
            <input
              type="range"
              className={`v-slider slider-${accent}`}
              min={min}
              max={max}
              step={step}
              value={value}
              onChange={(e) => onChange(parseFloat(e.target.value))}
              aria-label={label}
            />
          </div>
        ) : (
          <div className="gr-column">
            <span className="gr-title">GR</span>
            <div className="gr-track">
              <div
                className="gr-fill"
                style={{
                  height: `${Math.min(100, Math.abs(grDb ?? 0) * 8)}%`,
                }}
              />
            </div>
            <span className="gr-val">{(grDb ?? 0).toFixed(1)}</span>
          </div>
        )}
      </div>

      <div className="channel-foot">
        <span className="channel-db">{db <= -80 ? "-∞" : `${db.toFixed(0)}`} dB</span>
        {valueLabel && <span className="channel-gain">{valueLabel}</span>}
      </div>
    </div>
  );
};

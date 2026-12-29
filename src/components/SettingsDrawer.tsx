import React from "react";
import { X, RefreshCw, Activity, AlertTriangle, Download, Upload } from "lucide-react";
import {
  DeviceList,
  EngineParams,
  EngineStatus,
  InputMode,
  StreamConfig,
} from "../lib/types";

interface SettingsDrawerProps {
  open: boolean;
  onClose: () => void;
  devices: DeviceList;
  config: StreamConfig;
  onChangeConfig: (cfg: StreamConfig) => void;
  onRefreshDevices: () => void;
  onStartProbe: () => void;
  status: EngineStatus;
  params: EngineParams;
  onImportParams: (p: EngineParams) => void;
}

export const SettingsDrawer: React.FC<SettingsDrawerProps> = ({
  open,
  onClose,
  devices,
  config,
  onChangeConfig,
  onRefreshDevices,
  onStartProbe,
  status,
  params,
  onImportParams,
}) => {
  if (!open) return null;

  const selIn = devices.inputs.find((d) => d.id === config.input_device_id);
  const selOut = devices.outputs.find((d) => d.id === config.output_device_id);
  const hasBt = Boolean(selIn?.is_bluetooth_like || selOut?.is_bluetooth_like);
  const srMismatch =
    status.running && status.input_sample_rate !== status.output_sample_rate;

  const handleExport = () => {
    const blob = new Blob([JSON.stringify(params, null, 2)], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "karastudio-preset.json";
    a.click();
    URL.revokeObjectURL(url);
  };

  const handleImport = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      try {
        const parsed = JSON.parse(String(reader.result));
        onImportParams({ ...params, ...parsed });
      } catch {
        alert("File JSON preset không hợp lệ.");
      }
    };
    reader.readAsText(file);
  };

  return (
    <div className="drawer-backdrop" onClick={onClose}>
      <aside className="drawer" onClick={(e) => e.stopPropagation()}>
        <div className="drawer-head">
          <h2>Cài đặt thiết bị &amp; WASAPI</h2>
          <button className="icon-btn" onClick={onClose} aria-label="Đóng">
            <X size={18} />
          </button>
        </div>

        {hasBt && (
          <div className="alert-warn">
            <AlertTriangle size={16} />
            <span>
              Thiết bị Bluetooth thường trễ 150–300 ms. Hãy cắm mic/loa qua lỗ 3.5mm hoặc USB-C có dây.
            </span>
          </div>
        )}

        {srMismatch && (
          <div className="alert-warn">
            <AlertTriangle size={16} />
            <span>
              Lệch tần số: Mic {status.input_sample_rate} Hz / Loa {status.output_sample_rate} Hz. Hãy đặt cả hai về{" "}
              <b>48000 Hz</b> trong Sound Settings để giảm trễ.
            </span>
          </div>
        )}

        <div className="field-group">
          <div className="field-label-row">
            <label>Micro đầu vào</label>
            <button className="mini-btn" onClick={onRefreshDevices}>
              <RefreshCw size={12} /> Làm mới
            </button>
          </div>
          <select
            value={config.input_device_id ?? ""}
            onChange={(e) =>
              onChangeConfig({ ...config, input_device_id: e.target.value || null })
            }
          >
            <option value="">Mặc định Windows</option>
            {devices.inputs.map((d) => (
              <option key={d.id} value={d.id}>
                {d.name} {d.is_default ? "(Mặc định)" : ""}
              </option>
            ))}
          </select>
        </div>

        <div className="field-group">
          <label>Loa / Tai nghe đầu ra</label>
          <select
            value={config.output_device_id ?? ""}
            onChange={(e) =>
              onChangeConfig({ ...config, output_device_id: e.target.value || null })
            }
          >
            <option value="">Mặc định Windows</option>
            {devices.outputs.map((d) => (
              <option key={d.id} value={d.id}>
                {d.name} {d.is_default ? "(Mặc định)" : ""}
              </option>
            ))}
          </select>
          <p className="hint">
            Đầu ra luôn chạy <b>WASAPI Shared Low-Latency (IAudioClient3)</b> để phát song song YouTube/Chrome và tránh nhiễu của Exclusive mode.
          </p>
        </div>

        <div className="grid-2">
          <div className="field-group">
            <label>Chế độ Micro</label>
            <select
              value={config.input_mode}
              onChange={(e) =>
                onChangeConfig({ ...config, input_mode: e.target.value as InputMode })
              }
            >
              <option value="shared_raw">Shared Raw (khuyên dùng)</option>
              <option value="exclusive">Exclusive (chỉ khóa mic)</option>
            </select>
          </div>

          <div className="field-group">
            <label>Kích thước bộ đệm (period)</label>
            <select
              value={config.buffer_frames}
              onChange={(e) =>
                onChangeConfig({ ...config, buffer_frames: Number(e.target.value) })
              }
            >
              <option value={128}>128f (~2.7 ms)</option>
              <option value={256}>256f (~5.3 ms · chuẩn)</option>
              <option value={480}>480f (~10 ms · ổn định)</option>
            </select>
          </div>
        </div>

        {status.running && (
          <div className="diag-card">
            <div className="diag-title">Chẩn đoán độ trễ thực tế</div>
            <div className="diag-grid">
              <span>Mic mode:</span>
              <b>{status.active_input_mode}</b>
              <span>Loa mode:</span>
              <b>{status.active_output_mode}</b>
              <span>Sample rate:</span>
              <b>{status.input_sample_rate} / {status.output_sample_rate} Hz</b>
              <span>Min period driver:</span>
              <b>{status.input_min_period_ms.toFixed(1)} ms / {status.output_min_period_ms.toFixed(1)} ms</b>
              <span>ClockBridge / Driver:</span>
              <b>{status.bridge_fill_ms.toFixed(1)} ms / {status.driver_latency_ms.toFixed(1)} ms</b>
              <span>Raw / Underrun:</span>
              <b>{status.raw_capture_ok ? "RAW OK" : "No RAW"} · {status.underruns}u / {status.overruns}o</b>
            </div>
          </div>
        )}

        <div className="divider" />

        <div className="field-group">
          <label>Đo độ trễ vòng lặp thật</label>
          <button
            className="btn-secondary full"
            onClick={onStartProbe}
            disabled={!status.running || status.telemetry.probe_running}
          >
            <Activity size={15} />
            {status.telemetry.probe_running ? "Đang đo (khoảng 2.5 giây)..." : "Phát 5 tiếng tạch để đo"}
          </button>
          <p className="hint">
            {status.telemetry.measured_latency_ms !== null
              ? `Kết quả thật gần nhất: ${status.telemetry.measured_latency_ms.toFixed(1)} ms`
              : "Hạ nhỏ loa, đưa mic sát loa hoặc tai nghe rồi bấm nút."}
          </p>
        </div>

        <div className="divider" />

        <div className="grid-2">
          <button className="btn-secondary" onClick={handleExport}>
            <Download size={14} /> Xuất Preset JSON
          </button>
          <label className="btn-secondary file-btn">
            <Upload size={14} /> Nhập Preset JSON
            <input type="file" accept="application/json" hidden onChange={handleImport} />
          </label>
        </div>

        <div className="tips-card">
          <h3>Mẹo chống trễ &amp; chống hú trên laptop Windows</h3>
          <ul>
            <li>Vào <b>Sound → Device Properties</b> đặt cả Mic và Loa cùng <b>48000 Hz</b>.</li>
            <li>Tắt <b>Audio Enhancements</b> của Realtek để tránh trễ ẩn và méo tiếng.</li>
            <li>Khi hát loa ngoài: hướng lưng micro về phía loa và bật <b>Dịch tần ±4 Hz</b>.</li>
            <li>Nếu laptop cắm sạc bị rè nền cổng 3.5mm, bật <b>Lọc ù 50 Hz</b>.</li>
          </ul>
        </div>
      </aside>
    </div>
  );
};

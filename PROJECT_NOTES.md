# KaraStudio — Project Notes (Session Handoff)

> Đọc file này trước khi tiếp tục phát triển để nắm nhanh toàn bộ trạng thái và tiết kiệm quota.

## Kiến trúc hiện tại
- **Target:** Windows 10/11 (x64), tối ưu cho laptop cắm mic/loa **3.5mm hoặc USB-C** (không cần ASIO4ALL).
- **License:** MIT (dùng miễn phí).
- **Stack:** Rust DSP (`crates/dsp`) + Native Windows WASAPI (`crates/audio-io`) + Tauri 2 (`src-tauri`) + React/TypeScript/Vite (`src`).
- **Workspace root:** `Cargo.toml` chỉ chứa `crates/dsp` & `crates/audio-io` (`src-tauri` build riêng trên Windows CI vì máy dev Linux không có `webkit2gtk`).

## Bản đồ file chính
- `crates/dsp/src/lib.rs` — `VocalEngine` zero-alloc (HPF/LPF → 10-harmonic HumFilter → SpectralDenoiser → NoiseGate → RNNoise opt → AutoTuner → AFS 12-notch → Hilbert FreqShifter → EQ/Comp → PingPong Echo + Stereo Freeverb → Limiter).
- `crates/dsp/src/biquad.rs` — Biquad `f64` precision + `HumFilter` 10 bậc hài (50..500 Hz / 60..600 Hz).
- `crates/dsp/src/denoise.rs` — Adaptive Spectral Denoiser (STFT 512/128 = **2.67 ms** @ 48 kHz) có chế độ **Học ồn nền (Noise Print Learn 1.5s)** & Wiener smoothing, chuyên trị mic rè điện/coil whine/hiss ngay cả khi đang hát.
- `crates/dsp/src/clock_bridge.rs` — Ring buffer Hermite + adaptive jitter reserve + `base_ratio = capture_sr / render_sr` + deadband (chỉ bật bump sau khi nhận được frame mic thật).
- `crates/dsp/src/autotune/` — YIN `f64` pitch detector + Period-synchronous splice shifter + Krumhansl–Kessler `KeyDetector`.
- `crates/audio-io/src/wasapi_win.rs` — WASAPI backend: **Output dùng Shared Low-Latency (`IAudioClient3`)** (đã gỡ Exclusive Output vì gây nhiễu và chặn YouTube/Chrome); **Input mặc định `Shared Raw` (`AUDCLNT_STREAMOPTIONS_RAW`)** + tùy chọn Exclusive mic; `PollingShared` Loopback cho bắt tone nhạc.
- `src/` — UI Dark Studio tiếng Việt (3 cột, `height: 100vh`, fader tự scale theo cửa sổ).
- `.github/workflows/windows-build.yml` — Test DSP (Ubuntu) → Build Windows NSIS/MSI/portable (Windows) → Auto tạo GitHub Release khi push tag `v*`.

## Kết quả & Phát hiện quan trọng từ test thực tế trên Windows
1. **Độ trễ 3.5mm (~50–60 ms) vs USB-C→3.5mm (110+ ms):**
   - Nguyên nhân phần mềm cũ đã sửa trong `v0.2.0`:
     - `run_render` cũ luôn đổ đầy toàn bộ buffer `get_available_space_in_frames()` (có thể tới 22–50 ms nếu shared buffer lớn) → đã đổi sang giới hạn padding chặt (`get_current_padding()`).
     - `ClockBridge` cũ đặt `target_fill = 2 * period` và bị startup underrun giả làm phình buffer → đã chờ mic có dữ liệu mới arm underrun + siết `target_fill` còn `clamp(192, 480)` + truyền `capture_sr / render_sr`.
     - Fallback `EventsShared` cũ truyền `def_hns` thay vì `min_hns`.
   - Phần còn lại là giới hạn vật lý/driver của dongle USB-C→3.5mm (`usbaudio2` period ≥ 10 ms + USB isochronous buffering). Đã bổ sung **bảng chẩn đoán độ trễ chi tiết** trong Settings Drawer (`capture period`, `render period`, `bridge fill`, `sample rate`, `raw ok`) để người dùng dễ so sánh từng cổng.
2. **Exclusive Output:**
   - Gây nhiễu tiếng và khóa mất âm thanh YouTube/Chrome → đã gỡ khỏi UI & cấu hình, giữ Output thuần `IAudioClient3 Shared Low-Latency`.
3. **Cảnh báo Windows SmartScreen ("Don't Run"):**
   - Nguyên nhân: bản `.exe`/`.msi` miễn phí chưa có chứng chỉ ký số Authenticode.
   - Giải pháp ngắn hạn (đã làm): tạo **GitHub Release chính thức** kèm `SHA256SUMS.txt` + metadata PE rõ ràng trong `tauri.conf.json` + hướng dẫn *More info → Run anyway*.
   - Giải pháp dài hạn miễn phí: nộp đơn **SignPath Foundation** (`https://signpath.org/`) để được ký số OSS miễn phí trực tiếp trong GitHub Actions.
4. **Thanh kéo âm lượng (Faders):**
   - Trước đây dùng `min-height: 360px` / `220px` cứng → đã sửa sang `height: 100vh` + `min-height: 0` + `clamp(...)` để tự scale theo kích thước cửa sổ.

## Lịch sử mốc phiên bản
- `615ccd2` (v0.1.0): Khởi tạo KaraStudio, DSP core + WASAPI + Tauri 2 + CI pass (artifact 9.09 MB).
- `v0.2.0`: Thêm Auto-tune (YIN + splice shifter) + WASAPI Loopback key detection; sửa fader tự scale; nâng cấp lọc ù điện 10 hài + Adaptive Spectral Denoiser (Học ồn nền 2.67 ms); tối ưu WASAPI Shared & gỡ Exclusive Output; thêm GitHub Release pipeline tự động.

## Việc tiếp theo (Backlog tiết kiệm quota)
1. Nhờ user tải bản **Release `v0.2.0`** trên GitHub, test trên Windows 10/11 với cả cổng **3.5mm** và **USB-C→3.5mm**, gửi lại số liệu từ bảng chẩn đoán độ trễ trong Settings Drawer.
2. Dựa trên số liệu thật (period/sample_rate/driver latency), tinh chỉnh thêm `desired_pad` hoặc thêm tùy chọn **ASIO / FlexASIO** nếu dongle USB-C vẫn > 80 ms.
3. Nếu user muốn bỏ hẳn SmartScreen: hướng dẫn nộp đơn **SignPath Foundation** + thêm bước `signpath/github-action-submit-signing-request` vào `windows-build.yml`.
4. Tính năng mở rộng khi ổn định: thu âm WAV (dry/wet/mix), bảo toàn formant (TD-PSOLA).

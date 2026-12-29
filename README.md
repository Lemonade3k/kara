# KaraStudio

Ứng dụng karaoke desktop **miễn phí (MIT)** xử lý âm thanh bằng CPU máy tính, tối ưu cho **laptop Windows 10/11 dùng micro & loa cắm cổng 3.5mm hoặc USB-C**.

## Điểm nổi bật

- **Độ trễ thấp trên Windows 10/11 (không cần cài ASIO4ALL):**
  - Mic: **WASAPI Shared Raw** (`AUDCLNT_STREAMOPTIONS_RAW`, tắt bộ lọc ẩn của Realtek/Windows) hoặc **Exclusive**.
  - Loa: **WASAPI Shared Low-Latency (`IAudioClient3`)** có giới hạn hàng đợi chặt để **YouTube / Spotify / Chrome vẫn phát nhạc song song** và không bị nhiễu tiếng (đã gỡ Exclusive Output).
  - Tự động đồng bộ xung nhịp & lệch tần số (**Clock-Drift Bridge** hỗ trợ 44.1 / 48 kHz) khi mic 3.5mm và loa USB-C chạy 2 đồng hồ rời.
  - Bảng **Chẩn đoán độ trễ thực tế** trong Cài đặt (`Mic/Loa mode`, `min period driver`, `sample rate`, `RAW OK`, `bridge fill ms`).
  - Ưu tiên luồng **`MMCSS Pro Audio`** + tích hợp **đo độ trễ vòng lặp thật** (5 xung 2 kHz).
- **Echo & Reverb chuyên hát:**
  - **Stereo Ping-Pong Echo** có lọc low-pass trong vòng feedback (ấm, không lấn lời).
  - **Stereo Freeverb** có **Pre-delay** & damping (nhẹ CPU, vang thoáng).
  - **EQ 3 dải + Compressor thật + Soft/Brickwall Limiter** bảo vệ loa.
  - 5 Preset 1 chạm: *Phòng karaoke*, *Nhẹ nhàng*, *Sân khấu*, *Hội trường*, *Khô / MC* + xuất/nhập JSON.
- **Chống ồn nền & khử rè điện chuyên sâu:**
  - High-pass 85 Hz + Low-pass 15 kHz.
  - **Lọc ù điện sạc laptop 10 bậc hài (50..500 Hz / 60..600 Hz)** độ chính xác `f64` (0 ms trễ).
  - **Adaptive Spectral Denoiser (2.67 ms @ 48 kHz)** có nút **`Học ồn nền (1.5s)`** — khử rè điện, coil whine USB và nhiễu tĩnh *kể cả khi đang hát*.
  - **Noise Gate / Expander mượt** (hysteresis + hold 90 ms).
  - **Tùy chọn AI RNNoise** (`nnnoiseless`, thuần Rust, +10 ms trễ khi bật).
- **Chống hú loa ngoài đa tầng:**
  - **AFS Notch Bank 12 khe** (0-sample latency trên đường tín hiệu chính), phân tích FFT song song với **PNPR + Relational Harmonic Gate** (không cắt nhầm nốt ngân), **deepen-on-redeploy**, chuyển hệ số click-free.
  - **Chế độ Ring-out** để khóa nhanh các tần số cộng hưởng của phòng trước khi hát.
  - **Frequency Shifter (±4 Hz, Hilbert IIR all-pass)** phá vòng cộng hưởng khi hát loa ngoài.
  - Biểu đồ phổ FFT thời gian thực đánh dấu trực tiếp các khe notch trên giao diện.
- **Auto-tune độ trễ thấp & Bắt tone nhạc tự động:**
  - **YIN Pitch Detector (FFT `f64`)** + **period-synchronous splice pitch shifter** (chỉ thêm ~4–7 ms trễ thuật toán).
  - Hỗ trợ 5 thang âm (*Trưởng, Thứ, Ngũ cung trưởng/thứ, Chromatic*), **giữ rung giọng (Vibrato)**, **Humanize**, và 3 chế độ nhanh (*Tự nhiên / Pop mượt / Hard-tune*).
  - **Bắt tone nhạc hệ thống qua WASAPI Loopback** (Krumhansl–Kessler chromagram) — tự nhận tone từ YouTube/Spotify/app bất kỳ trên Windows và tự khóa tone cho Auto-tune.

## Tải về & Lưu ý cảnh báo Windows SmartScreen ("Don't Run")

Tải bản cài mới nhất tại mục **Releases** trên GitHub (kèm `KaraStudio-Windows-x64-portable.zip` và `SHA256SUMS.txt`).

- **Vì sao hiện "Windows protected your PC / Don't run"?** Do ứng dụng miễn phí chưa có chứng chỉ ký số Authenticode trả phí (EV/OV). Bạn chỉ cần bấm **More info → Run anyway** ở lần mở đầu tiên (hoặc kiểm tra mã băm bằng `SHA256SUMS.txt`).
- **Cách khắc phục triệt để miễn phí cho dự án mã nguồn mở:** Nộp đơn chương trình ký số OSS miễn phí của **[SignPath Foundation](https://signpath.org/)** và gắn bước ký tự động vào `.github/workflows/windows-build.yml`.

## Kiểm thử & Phát triển

```bash
# Chạy toàn bộ unit test DSP (không cần phần cứng âm thanh)
cargo test --workspace

# Render thử một file WAV qua toàn bộ vocal chain
cargo run -p kara-dsp --bin kara-render --features render-cli -- input.wav output.wav [--rnnoise] [--fshift]

# Cài đặt và kiểm tra giao diện React/TypeScript
npm install
npm run build

# Chạy hoặc đóng gói app desktop trên Windows 10/11
npm run app
npm run dist
```

## Hướng mở rộng tiếp theo

- Thu âm trực tiếp (mix / dry / wet WAV).
- Hỗ trợ tùy chọn bảo toàn formant (TD-PSOLA) khi kéo Auto-tune mạnh.
- Phát file nhạc nền cục bộ + lời bài hát LRC đồng bộ.

## Giấy phép

Phát hành miễn phí theo giấy phép [MIT](LICENSE).

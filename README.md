# KaraStudio

Ứng dụng karaoke desktop **miễn phí (MIT)** xử lý âm thanh bằng CPU máy tính, tối ưu cho **laptop Windows 10/11 dùng micro & loa cắm cổng 3.5mm hoặc USB-C**.

## Điểm nổi bật

- **Độ trễ thấp trên Windows 10/11 (không cần cài ASIO4ALL):**
  - Mic: **WASAPI Shared Raw** (`AUDCLNT_STREAMOPTIONS_RAW`, tắt bộ lọc ẩn của Realtek/Windows) hoặc **Exclusive**.
  - Loa: mặc định **`IAudioClient3` Shared Low-Latency** để **YouTube / Spotify / Chrome vẫn phát nhạc song song qua cùng loa**; có tùy chọn **Exclusive** khi cần độ trễ thấp tuyệt đối.
  - Tự động đồng bộ xung nhịp (**Clock-Drift Bridge**) khi mic 3.5mm và loa USB-C chạy 2 đồng hồ rời.
  - Ưu tiên luồng **`MMCSS Pro Audio`** + khóa tần số 48 kHz.
  - Tích hợp **đo độ trễ vòng lặp thật** (5 xung 2 kHz).
- **Echo & Reverb chuyên hát:**
  - **Stereo Ping-Pong Echo** có lọc low-pass trong vòng feedback (ấm, không lấn lời).
  - **Stereo Freeverb** có **Pre-delay** & damping (nhẹ CPU, vang thoáng).
  - **EQ 3 dải + Compressor thật + Soft/Brickwall Limiter** bảo vệ loa.
  - 5 Preset 1 chạm: *Phòng karaoke*, *Nhẹ nhàng*, *Sân khấu*, *Hội trường*, *Khô / MC* + xuất/nhập JSON.
- **Chống ồn nền:**
  - High-pass 85 Hz + Low-pass 15 kHz.
  - **Lọc ù điện sạc laptop 50 Hz / 60 Hz** (3 tầng notch `f64` chính xác cho cổng 3.5mm).
  - **Noise Gate / Expander mượt** (hysteresis + hold 90 ms).
  - **Tùy chọn AI RNNoise** (`nnnoiseless`, thuần Rust, +10 ms trễ khi bật).
- **Chống hú loa ngoài đa tầng:**
  - **AFS Notch Bank 12 khe** (0-sample latency trên đường tín hiệu chính), phân tích FFT song song với **PNPR + Relational Harmonic Gate** (không cắt nhầm nốt ngân), **deepen-on-redeploy**, chuyển hệ số click-free.
  - **Chế độ Ring-out** để khóa nhanh các tần số cộng hưởng của phòng trước khi hát.
  - **Frequency Shifter (±4 Hz, Hilbert IIR all-pass)** phá vòng cộng hưởng khi hát loa ngoài.
  - Biểu đồ phổ FFT thời gian thực đánh dấu trực tiếp các khe notch trên giao diện.

## Lưu ý khi tải bản `.exe` / `.msi`

Bản Windows được build tự động qua GitHub Actions (`Actions → Build Windows Release → Artifacts`). Vì dự án miễn phí không mua chứng chỉ ký số trả phí, Windows SmartScreen có thể cảnh báo lần mở đầu: bấm **More info → Run anyway**.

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

## Lộ trình tiếp theo

- **Giai đoạn 4:** Bắt tone nhạc hệ thống qua **WASAPI Loopback** (không phụ thuộc trình duyệt) + **Auto-tune** độ trễ thấp (YIN / McLeod + formant/vibrato preservation).

## Giấy phép

Phát hành miễn phí theo giấy phép [MIT](LICENSE).

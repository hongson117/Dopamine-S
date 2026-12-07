# Dopamine-S

Bản **Dopamine `3.0.13` mã nguồn mở** tích hợp sẵn **tính năng tự gia hạn chứng chỉ hàng ngày (độc lập 1-slot)** và **bộ cài USB đa nền tảng cho Windows, macOS và Linux**, tối ưu cho phạm vi thiết bị rộng nhất có thể trên cả **iPhone và iPad** (từ **iOS/iPadOS 15.0 đến 18.7.1 & 26.0 – 26.0.1**, bao gồm **iPhone 8 Plus / A11 iOS 16.7.12**).

## Phạm vi hỗ trợ thiết bị & iOS (bám sát `opa334/Dopamine` `3.0.13`)

| Dòng chip / Thiết bị | Phiên bản iOS / iPadOS hỗ trợ | Giao thức tự gia hạn trên máy |
|---|---|---|
| **arm64** (iPhone 6s – **iPhone 8 Plus / iPhone X**, iPad arm64) | **iOS 15.0 – 18.7.1** (iPhone 8 Plus tối đa `16.7.16`, gồm `16.7.12`) | **Classic Lockdown** (`10.7.0.1:62078` + `LocalDevVPN`) |
| **arm64e** (A14 – A17 / M1 – M2) | **iOS 15.0 – 17.3.1** | Classic Lockdown (15–16) / **RemotePairing** (17+) |
| **arm64e A12 / A13** (iPhone XS / XR / 11, iPad A12/A13) | **iOS 15.0 – 18.7.1** & **26.0 – 26.0.1** | Classic Lockdown (15–16) / **RemotePairing** (17–26) |

- Giữ nguyên **100% lõi jailbreak gốc** từ `opa334/Dopamine` commit `5b1d2c1c3bf54dd8e3641d29c60cd3a0c13cde88` (`BaseBin`, `Packages`, và đủ 9 exploit frameworks: `ClearSword`, `DarkSword`, `Titan`, `badRecovery`, `dmaFail`, `kfd`, `momentarius`, `multicast_bytecopy`, `weightBufs`).
- Nếu thiết bị cài qua **TrollStore** (iOS 15.0–16.6.1, 16.7 RC `20H18`, 17.0), `Dopamine-S` tự nhận diện `isInstalledThroughTrollStore` và báo trạng thái vĩnh viễn.

## Tính năng tự gia hạn hàng ngày (độc lập hoàn toàn)
- **Namespace tách biệt hoàn toàn**: Bundle ID `com.hongson117.dopamines` (+ `.TEAM_ID` khi ký 1-slot), Keychain riêng `com.hongson117.dopamines.keychain`, lưu trữ riêng trong `Library/Application Support/Dopamine-S/Storage` (được loại trừ khỏi backup iCloud/iTunes), URL scheme `dopamine-s://refresh`, `BGTaskScheduler` riêng.
- **Gia hạn nhanh ~2 giây qua `misagent`**: Khi chứng chỉ cục bộ trùng khớp, `Dopamine-S` chỉ tải và cài profile 7 ngày (~10 KB) qua `misagent` (chạy trên cả Classic Lockdown iOS 15–16 lẫn RemotePairing iOS 17–26), tốn rất ít RAM & thời gian — tối ưu cho máy 3 GB RAM như iPhone 8 Plus.
- **Dự phòng ký lại đầy đủ (streaming chống Jetsam)**: Nếu chứng chỉ đổi, `Dopamine-S` stream đóng gói ZIP đệm 64 KB (giữ nguyên symlink & đặt `Stored` cho file nén sẵn `.tar.zst`/`.png`/`.car`), ký tuần tự ít RAM toàn bộ 9 exploit `.framework` và tải lên qua AFC streaming 256 KB.
- **Giao diện UIKit thuần iOS 15.0+**: Tích hợp thẳng vào menu chính Dopamine (`Tự gia hạn (7 ngày)`), hỗ trợ cả iPhone màn hình nhỏ (Home button) lẫn iPad.
- **3 lớp tự động hóa**:
  1. Phím tắt hàng ngày (`localdevvpn://enable?scheme=dopamine-s` → chờ 3s → `dopamine-s://refresh`).
  2. Tự gia hạn khi mở app nếu quá 24h hoặc sắp hết hạn và `LocalDevVPN` đang bật.
  3. `BGAppRefreshTask` kiểm tra hạn thực tế từ `embedded.mobileprovision` + thông báo nhắc.

## Bộ cài USB 3 hệ điều hành (Windows / macOS / Linux)
- **Windows (`dopamine-s-windows.zip`)**: `dopamine-s-win.exe` + `Cai-Dopamine-S.bat` (x86_64).
- **macOS (`dopamine-s-macos-universal.zip`)**: `dopamine-s-mac` (Universal `arm64` + `x86_64`) + `Cai-Dopamine-S.command`.
- **Linux (`dopamine-s-linux-x86_64.tar.gz` & `dopamine-s-linux-aarch64.tar.gz`)**: `dopamine-s-linux` + `cai-dopamine-s.sh` (kết nối `/var/run/usbmuxd`).
- Hỗ trợ cả **Apple ID miễn phí/trả phí (1-slot)** lẫn **`.p12` + `.mobileprovision`**, tự bật `EnableWifiDebugging`, tự chọn Classic Lockdown (iOS 15–16) hoặc RemotePairing (iOS 17–26) và chép sẵn `pairing.plist` + khóa ký vào thiết bị.

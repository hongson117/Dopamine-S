<p align="center">
  <img src="docs/assets/dopamine-s-showcase.jpg" alt="Dopamine-S Showcase" width="100%">
</p>

<h1 align="center">Dopamine-S</h1>

<p align="center">
  <strong>Jailbreak Rootless mã nguồn mở dựng trên <code>opa334/Dopamine 3.0.13</code> — Tích hợp sẵn Tự Gia Hạn 7 Ngày ngay trên iPhone/iPad (không cần PC) & Bộ cài USB cho Windows / macOS / Linux</strong>
</p>

<p align="center">
  <a href="https://github.com/hongson117/Dopamine-S/releases/latest"><strong>⬇️ Tải bản mới nhất (v3.0.13-s9)</strong></a>
  &nbsp;•&nbsp;
  <a href="#phạm-vi-thiết-bị--ios-hỗ-trợ">Thiết bị hỗ trợ</a>
  &nbsp;•&nbsp;
  <a href="#hướng-dẫn-cài-đặt-nhanh-3-bước">Hướng dẫn cài nhanh</a>
  &nbsp;•&nbsp;
  <a href="#tự-gia-hạn-7-ngày-không-cần-máy-tính">Tự gia hạn 7 ngày</a>
</p>

---

## Điểm nổi bật của Dopamine-S

- **Giữ nguyên Passcode, Touch ID / Face ID & iCloud**: Khác với `palera1n` trên chip A11 (iPhone 8 / 8 Plus / X iOS 16 bắt buộc bỏ mật khẩu khóa màn hình và mất vân tay), `Dopamine-S` chạy ở chế độ semi-untethered nên **đặt mật khẩu khóa màn hình, dùng Touch ID / Face ID, Apple Pay và đăng nhập iCloud hoạt động nguyên vẹn 100%**.
- **Khởi động lại máy không cần PC kích lại**: Sau khi tắt nguồn mở lại, app `Dopamine-S` và toàn bộ tweak vẫn còn nguyên — chỉ cần mở app trên điện thoại bấm **Jailbreak** vài giây là Sileo lên lại ngay.
- **Tự gia hạn chứng chỉ 7 ngày & tự chuyển từ mọi nguồn cài ban đầu sang Apple ID miễn phí**: Dù bạn cài ban đầu bằng bộ cài USB, ESign, KSign, chứng chỉ Enterprise, `.p12`, Sideloadly hay Apple ID khác — chỉ cần nhập file ghép nối (`pairing.plist` / file `.mobiledevicepairing` sẵn có của SideStore ngay trong app Tệp, hoặc chạy `--pair-only` 5 giây) rồi đăng nhập Apple ID miễn phí và bấm **Gia hạn ngay**. App tự động chuyển sang bản 1-slot mới, tự chép sẵn khóa ký + file ghép nối sang bản mới qua `HouseArrest` trên `LocalDevVPN`, từ đó gia hạn nhanh ~2 giây qua `misagent` mỗi ngày mà không cần PC.
- **Bộ cài USB gọn nhẹ cho cả 3 hệ điều hành**: Chỉ cần tải về giải nén và chạy 1 lần đầu tiên trên **Windows**, **macOS (Apple Silicon & Intel)** hoặc **Linux (`x86_64` & `aarch64`)** — tự ghép nối Trust USB, tự bật Wi-Fi Lockdown, tự ký và chép sẵn khóa ký + file ghép nối vào vùng bảo mật riêng của app.
- **Có đủ 2 phiên bản Rootless & RootHide**:
  - **`Dopamine-S` (Rootless)** — dựng từ `opa334/Dopamine 3.0.13` (`5b1d2c1c3b`), cài trực tiếp hầu hết tweak rootless trên Sileo.
  - **`Dopamine-RH` (RootHide)** — dựng từ `roothide/Dopamine-roothide 3.0.13-30` (`9617d75f47`), đi kèm **RootHide Manager** giúp ẩn jailbreak theo từng app (hỗ trợ qua mặt app ngân hàng / game chống jailbreak tốt hơn).
- **Giữ nguyên 100% lõi jailbreak gốc**: giữ nguyên `BaseBin`, `Packages` và đủ 9 exploit frameworks (`ClearSword`, `DarkSword`, `Titan`, `badRecovery`, `dmaFail`, `kfd`, `momentarius`, `multicast_bytecopy`, `weightBufs`). Nếu cài qua **TrollStore**, app tự nhận diện trạng thái vĩnh viễn.

---

## Phạm vi thiết bị & iOS hỗ trợ

Theo đúng phạm vi hỗ trợ của `opa334/Dopamine 3.0.13`:

| Nhóm chip / Thiết bị | Phiên bản iOS / iPadOS hỗ trợ jailbreak | Giao thức tự gia hạn trên máy |
|---|---|---|
| **arm64** (A8–A11: iPhone 6s / 7 / 8 / 8 Plus / X, iPad arm64) | **iOS / iPadOS 15.0 – 18.7.1** *(iPhone 8/8 Plus/X dừng ở nhánh 16.7.x)* | Classic Lockdown (`10.7.0.1:62078` + `IP_BOUND_IF` + `heartbeat`) |
| **arm64e A12 / A13** (iPhone XS / XR / 11 / SE 2, iPad A12 / A13) | **iOS / iPadOS 15.0 – 18.7.1** và **26.0 – 26.0.1** | Classic Lockdown (15–16) / RemotePairing RSD (17–26) |
| **arm64e A14 trở lên** (iPhone 12 / 13 / 14 / 15, iPad M1 / M2...) | **iOS / iPadOS 15.0 – 17.3.1** | Classic Lockdown (15–16) / RemotePairing RSD (17+) |

> **Trạng thái kiểm chứng thực tế**: Đã xác minh chạy thành công toàn trình trên máy thật **iPhone 8 Plus (`iPhone10,2`, chip A11, iOS `16.7.12`)** — cài USB tự Trust trên Windows, jailbreak Sileo ổn định, giữ Passcode + Touch ID + iCloud, kết nối `LocalDevVPN` (`10.7.0.1`) và tự gia hạn 7 ngày ngay trên thiết bị. Các máy `arm64e` iOS 17–26 sử dụng đường truyền RemotePairing RSD chuẩn của `idevice` và sẽ tiếp tục nhận phản hồi kiểm chứng từ cộng đồng.

---

## Tải về bản phát hành mới nhất

Tải trực tiếp tại trang **[Releases Latest (`v3.0.13-s9`)](https://github.com/hongson117/Dopamine-S/releases/latest)** — chọn **1 trong 2 nhánh** bên dưới:

### Nhánh 1 — `Dopamine-S` (Rootless · `opa334/Dopamine 3.0.13`)
| Hệ điều hành / Gói | File cần tải | Cách chạy |
|---|---|---|
| **Windows (x64)** | `dopamine-s-windows.zip` | Giải nén → chạy `Cai-Dopamine-S.bat` |
| **macOS (Apple Silicon & Intel)** | `dopamine-s-macos-universal.zip` | Giải nén → chạy `Cai-Dopamine-S.command` |
| **Linux (`x86_64` / `aarch64`)** | `dopamine-s-linux-x86_64.tar.gz` / `dopamine-s-linux-aarch64.tar.gz` | Giải nén → chạy `./cai-dopamine-s.sh` |
| **IPA / TrollStore** | `Dopamine-S.ipa` / `Dopamine-S.tipa` | Cài bằng TrollStore hoặc công cụ ký riêng |

### Nhánh 2 — `Dopamine-RH` (RootHide · `roothide/Dopamine-roothide 3.0.13-30`)
| Hệ điều hành / Gói | File cần tải | Cách chạy |
|---|---|---|
| **Windows (x64)** | `dopamine-s-roothide-windows.zip` | Giải nén → chạy `Cai-Dopamine-RH.bat` |
| **macOS (Apple Silicon & Intel)** | `dopamine-s-roothide-macos-universal.zip` | Giải nén → chạy `Cai-Dopamine-RH.command` |
| **Linux (`x86_64` / `aarch64`)** | `dopamine-s-roothide-linux-x86_64.tar.gz` / `dopamine-s-roothide-linux-aarch64.tar.gz` | Giải nén → chạy `./cai-dopamine-rh.sh` |
| **IPA / TrollStore** | `Dopamine-S-Roothide.ipa` / `Dopamine-S-Roothide.tipa` | Cài bằng TrollStore hoặc công cụ ký riêng |

> **Lưu ý khi đổi từ Rootless sang RootHide**: Hãy **khởi động lại máy**, mở bản cũ → **Cài đặt** → bật công tắc **Gỡ Jailbreak** → quay ra bấm **Jailbreak** để xóa sạch `/var/jb` trước, sau đó mới xóa app cũ và cài bản RootHide để không còn dấu vết `/var/jb` và không xung đột Sileo.
>
> **Lưu ý trên Windows**: Bộ cài cần có **Apple Devices** hoặc **iTunes** (bản cài truyền thống) để nhận thiết bị qua USB. Một số trình diệt virus (Windows Defender) có thể báo nhầm file exploit `kfd` khi giải nén IPA để ký — nếu gặp lỗi `os error 225`, chỉ cần tạm tắt *Real-time protection* trong Windows Security trong lúc cài rồi bật lại ngay sau khi cài xong.

---

## Hướng dẫn cài đặt nhanh (3 bước)

1. **Cắm cáp USB & cài 1 lần đầu trên máy tính**
   - Mở khóa iPhone/iPad, cắm cáp vào máy tính, bấm **Tin cậy (Trust)** nếu máy hỏi.
   - Chạy `Cai-Dopamine-S.bat` (Windows) / `Cai-Dopamine-S.command` (macOS) / `./cai-dopamine-s.sh` (Linux) → chọn **`1`** và đăng nhập Apple ID (khuyên dùng Apple ID phụ miễn phí).
   - Bộ cài sẽ tự ghép nối, bật Wi-Fi Lockdown, ký `Dopamine-S.ipa`, cài lên máy và chép sẵn khóa ký + file ghép nối vào app.
2. **Tin cậy chứng chỉ & bật Chế độ nhà phát triển (iOS 16+)**
   - Trên iPhone/iPad vào **Cài đặt → Cài đặt chung → Quản lý VPN & Thiết bị** → bấm **Tin cậy** Apple ID vừa dùng.
   - Trên iOS 16+, bật **Chế độ nhà phát triển** trong **Cài đặt → Quyền riêng tư & Bảo mật → Chế độ nhà phát triển** và khởi động lại theo hướng dẫn của iOS.
3. **Mở `Dopamine-S` và Jailbreak**
   - Mở **`Dopamine-S`** → bấm **Jailbreak** → chọn trình quản lý gói **Sileo** (hoặc Zebra) → đợi máy respring là xong.

---

## Tự gia hạn 7 ngày không cần máy tính

1. Cài app miễn phí **[LocalDevVPN](https://apps.apple.com/app/id6755608044)** từ App Store.
2. Mở **`Dopamine-S`** (hoặc **`Dopamine-RH`**) → vào mục **Tự gia hạn (7 ngày)**:
   - Nếu cài ban đầu từ ESign / KSign / Enterprise / Sideloadly và chưa có file ghép nối, bấm **Nhập file ghép nối (`pairing.plist`)** để chọn thẳng file `.mobiledevicepairing` / `pairingFile.plist` sẵn có của SideStore trong app **Tệp (Files)** (hoặc cắm cáp chạy phím `2` `--pair-only` trong 5 giây).
   - Đăng nhập đúng Apple ID miễn phí muốn dùng để tự gia hạn (mật khẩu lưu trong Keychain độc lập).
3. Bật **`LocalDevVPN`** → quay lại **Tự gia hạn (7 ngày)** → bấm **Gia hạn ngay (+7 ngày)** (nếu bản cũ cài bằng chứng chỉ/Team khác, app sẽ tự cài bản Apple ID miễn phí mới và tự bàn giao `pairing.plist` + khóa ký sang bản mới).
4. *(Khuyên dùng)* Tạo 1 **Tự động hóa hàng ngày** trong ứng dụng **Phím tắt (Shortcuts)** của iOS (chọn khung giờ mỗi ngày, ví dụ 08:00 sáng) với 3 bước:
   - **Với bản Rootless (`Dopamine-S`)**:
     - Mở URL: `localdevvpn://enable?scheme=dopamine-s` → Đợi `3 giây` → Mở URL: `dopamine-s://refresh`
   - **Với bản RootHide (`Dopamine-RH`)**:
     - Mở URL: `localdevvpn://enable?scheme=dopamine-s-rh` → Đợi `3 giây` → Mở URL: `dopamine-s-rh://refresh`

App sẽ tự gia hạn 7 ngày mỗi ngày mà không cần chạm vào máy tính nữa.

---

## Ghi công & Giấy phép

- Lõi jailbreak: **[opa334/Dopamine](https://github.com/opa334/Dopamine)** (`3.0.13`, commit `5b1d2c1c3b`) và **[roothide/Dopamine-roothide](https://github.com/roothide/Dopamine-roothide)** (`3.0.13-30`, commit `9617d75f47`).
- Lõi ký & giao tiếp thiết bị: dựa trên hệ sinh thái mã nguồn mở Rust (`idevice`, `isideload`, `apple-codesign-quick`).
- Phát hành mã nguồn mở theo giấy phép của dự án gốc và MIT cho phần lõi tự gia hạn / bộ cài bổ sung.

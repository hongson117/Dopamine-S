<p align="center">
  <img src="docs/assets/dopamine-s-showcase.jpg" alt="Dopamine-S Showcase" width="100%">
</p>

<h1 align="center">Dopamine-S &amp; Dopamine-RH</h1>

<p align="center">
  <strong>Jailbreak Rootless &amp; RootHide mã nguồn mở dựng trên <code>opa334/Dopamine 3.0.13</code> — Tích hợp sẵn Bộ Phản Xạ WireGuard Cục Bộ <code>127.0.0.1:51820</code> (0 cần VPS), Tự Gia Hạn 7 Ngày, Tự Cập Nhật qua GitHub &amp; Bộ cài USB Windows / macOS / Linux</strong>
</p>

<p align="center">
  <a href="https://github.com/hongson117/Dopamine-S/releases/latest"><strong>⬇️ Tải bản mới nhất (v3.0.13-s22)</strong></a>
  &nbsp;•&nbsp;
  <a href="https://raw.githubusercontent.com/hongson117/Dopamine-S/main/profiles/Loopback.conf"><strong>📄 File WireGuard Loopback.conf</strong></a>
  &nbsp;•&nbsp;
  <a href="#phạm-vi-thiết-bị--ios-hỗ-trợ">Thiết bị hỗ trợ</a>
  &nbsp;•&nbsp;
  <a href="#hướng-dẫn-cài-đặt-nhanh-3-bước">Hướng dẫn cài nhanh</a>
  &nbsp;•&nbsp;
  <a href="#tự-gia-hạn-7-ngày-không-cần-máy-tính-wireguard-0-cần-vps">Tự gia hạn bằng WireGuard</a>
  &nbsp;•&nbsp;
  <a href="#xử-lý-sự-cố-thường-gặp-trên-windows-bad-device--os-error-225">Sửa lỗi Windows</a>
</p>

> 🔔 **Cập nhật quan trọng (`v3.0.13-s22` — Tháng 12/2026):** Bộ cài USB mặc định xuất file ghép nối **Classic Lockdown** (tự gia hạn **0-VPN · 0-Wi-Fi** qua Wi-Fi `en0` hoặc 5G + Điểm truy cập cá nhân `bridge100`), bổ sung **Heartbeat Marco/Polo (`com.apple.mobile.heartbeat`)** chống ngắt kết nối AFC trên iOS 15–26+, chuyển phím tắt `AutoHotspot` sang chế độ tùy chọn (mặc định mở thẳng màn hình Cài đặt Điểm truy cập cá nhân để không báo lỗi thiếu phím tắt), gọn giao diện chỉ còn cài cắm dây USB, và chấp nhận gõ `THUHOI` / `THU HOI` / `REVOKE` khi thu hồi chứng chỉ. Vẫn giữ trọn danh sách máy chủ Anisette v3 đã kiểm chứng (`mac-ani.jkcoxson.com` → `ani.iloader.app` → `ani.sidestore.io` → `ani.jkcoxson.com` → `ani.npeg.us`), bộ phản xạ **WireGuard cục bộ `127.0.0.1:51820`** dự phòng và trọn gói sửa lỗi hết 7 ngày:
> 1. **Sửa lỗi GSA `resync` + tối ưu máy chủ Anisette (`v3.0.13-s18`):** Bước 2 (`proof login request`) sử dụng đúng `cpd` mới sau khi `resync`, ưu tiên các máy chủ Anisette ổn định (`mac-ani.jkcoxson.com` → `ani.sidestore.io` → `ani.jkcoxson.com` → `anisette.lillq.me`), và tự làm sạch `ani_state` cũ khi gặp `-22406`.
> 2. **Gắn đủ App Group &amp; bảo chứng 2 lớp `embedded.mobileprovision ≤ 3 ngày`:** Tự gọi `ensure_app_group` → `ensure_group_feature` → `assign_app_group`, đối chiếu 100% `Entitlements` + `ProvisionedDevices` trước khi cài qua `misagent`, và tự ký lại đầy đủ + `installation_proxy` Upgrade khi `embedded.mobileprovision ≤ 3 ngày`.
> 3. **Rebind đồng bộ WireGuard `127.0.0.1:51820` + retry 4 lần khi tỉnh nền:** Khắc phục tình trạng iOS thu hồi socket UDP khi app ngủ nền gây lỗi `[TCP connect lỗi]` trên `10.7.0.1:62078`, sửa crash AutoLayout luồng nền và tự dọn rác `.ipa` cũ trong `/tmp`.

---

## Điểm nổi bật của Dopamine-S &amp; Dopamine-RH

- **Tích hợp sẵn bộ phản xạ WireGuard cục bộ `127.0.0.1:51820` (0 cần VPS):** Triển khai chuẩn WireGuard `Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s` ngay trong lõi Rust (`wg_loopback.rs`), tương thích trực tiếp `Loopback.conf` và `SideStore.conf` của `em_proxy`. Trong mục **Tự gia hạn** có sẵn nút **Xuất &amp; Thiết lập `Loopback.conf` cho WireGuard (0 cần VPS)** để chia sẻ thẳng sang app WireGuard chỉ với 1 chạm (không cần gõ tay hay thuê máy chủ).
- **Tự cập nhật 1 chạm trực tiếp từ GitHub:** Ai đang cài `Dopamine-S` / `Dopamine-RH` bản cũ chỉ cần vào **Tự gia hạn → Kiểm tra bản mới trên GitHub → Tải, ký &amp; nâng cấp** — tự đối chiếu mã băm **SHA-256**, tự ký bằng Apple ID đã lưu và cài đè giữ nguyên toàn bộ cấu hình &amp; dữ liệu (hoặc mở TrollStore nếu dùng `.tipa`).
- **Giữ nguyên Passcode, Touch ID / Face ID &amp; iCloud:** Khác với `palera1n` trên chip A11 (iPhone 8 / 8 Plus / X iOS 16 bắt buộc bỏ mật khẩu khóa màn hình và mất vân tay), `Dopamine-S` chạy ở chế độ semi-untethered nên **mật khẩu khóa màn hình, Touch ID / Face ID, Apple Pay và iCloud hoạt động nguyên vẹn 100%**.
- **Khởi động lại máy không cần PC kích lại:** Sau khi tắt nguồn mở lại, app `Dopamine-S` / `Dopamine-RH` và toàn bộ tweak vẫn còn nguyên — chỉ cần mở app bấm **Jailbreak** vài giây là Sileo lên lại ngay.
- **Tự gia hạn chứng chỉ 7 ngày (~2 giây) &amp; tự chuyển đổi nguồn ký:** Dù cài ban đầu qua USB, ESign, KSign, chứng chỉ Enterprise, `.p12` hay Sideloadly — chỉ cần nhập file ghép nối (`pairing.plist` / `.mobiledevicepairing`) rồi đăng nhập Apple ID miễn phí và bấm **Gia hạn ngay**. App tự gia hạn nhanh qua `misagent` trong ~2 giây mà không cần máy tính.
- **Bộ cài cắm dây USB gọn nhẹ cho cả 3 hệ điều hành (Windows · macOS · Linux):** Chạy 1 lần đầu qua cáp USB — tự ghép nối Trust USB, xuất mặc định file ghép nối **Classic Lockdown** (hỗ trợ tự gia hạn **0-VPN &amp; 0-Wi-Fi** qua Wi-Fi `en0` hoặc 5G + Điểm truy cập cá nhân `bridge100`, dự phòng WireGuard cục bộ `127.0.0.1:51820`), tự bật Wi-Fi Lockdown, tự ký và chép sẵn khóa ký vào app.
- **Có đủ 2 phiên bản Rootless &amp; RootHide:**
  - **`Dopamine-S` (Rootless)** — dựng từ `opa334/Dopamine 3.0.13` (`5b1d2c1c3b`), cài trực tiếp hầu hết tweak rootless trên Sileo.
  - **`Dopamine-RH` (RootHide)** — dựng từ `roothide/Dopamine-roothide 3.0.13-30` (`9617d75f47`), đi kèm **RootHide Manager** giúp ẩn jailbreak theo từng app (hỗ trợ qua mặt app ngân hàng / game chống jailbreak tốt hơn).
- **Giữ nguyên 100% lõi jailbreak gốc:** Bảo toàn `BaseBin`, `Packages` và đủ 9 exploit frameworks (`ClearSword`, `DarkSword`, `Titan`, `badRecovery`, `dmaFail`, `kfd`, `momentarius`, `multicast_bytecopy`, `weightBufs`). Nếu cài qua **TrollStore**, app tự nhận diện trạng thái vĩnh viễn.

---

## Phạm vi thiết bị &amp; iOS hỗ trợ

Theo đúng phạm vi hỗ trợ của `opa334/Dopamine 3.0.13`:

| Nhóm chip / Thiết bị | Phiên bản iOS / iPadOS hỗ trợ jailbreak | Giao thức tự gia hạn trên máy |
|---|---|---|
| **arm64** (A8–A11: iPhone 6s / 7 / 8 / 8 Plus / X, iPad arm64) | **iOS / iPadOS 15.0 – 18.7.1** *(iPhone 8/8 Plus/X dừng ở nhánh 16.7.x)* | Classic Lockdown (`10.7.0.1:62078` + `IP_BOUND_IF` + `heartbeat`) |
| **arm64e A12 / A13** (iPhone XS / XR / 11 / SE 2, iPad A12 / A13) | **iOS / iPadOS 15.0 – 18.7.1** và **26.0 – 26.0.1** | Classic Lockdown (15–16) / RemotePairing RSD (17–26) |
| **arm64e A14 trở lên** (iPhone 12 / 13 / 14 / 15, iPad M1 / M2...) | **iOS / iPadOS 15.0 – 17.3.1** | Classic Lockdown (15–16) / RemotePairing RSD (17+) |

> **Trạng thái kiểm chứng thực tế**: Đã xác minh thực tế trên máy thật **iPhone 8 Plus (`iPhone10,2`, chip A11, iOS `16.7.12`)** — cài USB tự Trust trên Windows, jailbreak Sileo ổn định (cả Rootless &amp; RootHide), giữ Passcode + Touch ID + iCloud, lõi phản xạ **`WireGuard cục bộ (127.0.0.1:51820)`** khởi chạy sẵn sàng ngay trên thiết bị, tự cập nhật GitHub và tự gia hạn 7 ngày.

---

## Tải về bản phát hành mới nhất (`v3.0.13-s22`)

Tải trực tiếp tại trang **[Releases Latest (`v3.0.13-s22`)](https://github.com/hongson117/Dopamine-S/releases/latest)** — chọn **1 trong 2 nhánh** bên dưới:

### Nhánh 1 — `Dopamine-S` (Rootless · `opa334/Dopamine 3.0.13`)
| Hệ điều hành / Gói | File cần tải | Cách chạy |
|---|---|---|
| **Windows (x64)** | `dopamine-s-windows.zip` | Giải nén → chạy `Cai-Dopamine-S.bat` |
| **macOS (Apple Silicon &amp; Intel)** | `dopamine-s-macos-universal.zip` | Giải nén → chạy `Cai-Dopamine-S.command` |
| **Linux (`x86_64` / `aarch64`)** | `dopamine-s-linux-x86_64.tar.gz` / `dopamine-s-linux-aarch64.tar.gz` | Giải nén → chạy `./cai-dopamine-s.sh` |
| **IPA / TrollStore** | `Dopamine-S.ipa` / `Dopamine-S.tipa` | Tự cập nhật trong app, cài TrollStore hoặc công cụ ký riêng |

### Nhánh 2 — `Dopamine-RH` (RootHide · `roothide/Dopamine-roothide 3.0.13-30`)
| Hệ điều hành / Gói | File cần tải | Cách chạy |
|---|---|---|
| **Windows (x64)** | `dopamine-s-roothide-windows.zip` | Giải nén → chạy `Cai-Dopamine-RH.bat` |
| **macOS (Apple Silicon &amp; Intel)** | `dopamine-s-roothide-macos-universal.zip` | Giải nén → chạy `Cai-Dopamine-RH.command` |
| **Linux (`x86_64` / `aarch64`)** | `dopamine-s-roothide-linux-x86_64.tar.gz` / `dopamine-s-roothide-linux-aarch64.tar.gz` | Giải nén → chạy `./cai-dopamine-rh.sh` |
| **IPA / TrollStore** | `Dopamine-S-Roothide.ipa` / `Dopamine-S-Roothide.tipa` | Tự cập nhật trong app, cài TrollStore hoặc công cụ ký riêng |

### Cấu hình WireGuard dùng chung (0 cần VPS)
- Tải trực tiếp: **[`profiles/Loopback.conf`](https://raw.githubusercontent.com/hongson117/Dopamine-S/main/profiles/Loopback.conf)** *(hoặc xuất 1 chạm ngay trong màn hình **Tự gia hạn** của ứng dụng)*.

> **Lưu ý khi đổi từ Rootless sang RootHide**: Hãy **khởi động lại máy**, mở bản cũ → **Cài đặt** → bật công tắc **Gỡ Jailbreak** → quay ra bấm **Jailbreak** để xóa sạch `/var/jb` trước, sau đó mới xóa app cũ và cài bản RootHide để không còn dấu vết `/var/jb` và không xung đột Sileo.
>
> **Lưu ý trên Windows**: Bộ cài cần có **Apple Devices** hoặc **iTunes** (bản cài truyền thống) để nhận thiết bị qua USB. Một số trình diệt virus (Windows Defender) có thể báo nhầm file exploit `kfd` khi giải nén IPA để ký — nếu gặp lỗi `os error 225`, chỉ cần tạm tắt *Real-time protection* trong Windows Security trong lúc cài rồi bật lại ngay sau khi cài xong.

---

## Hướng dẫn cài đặt nhanh (3 bước)

1. **Cắm cáp USB &amp; cài 1 lần đầu trên máy tính** *(hoặc nếu máy đã có bản cũ thì mở app bấm **Kiểm tra bản mới trên GitHub** để tự nâng cấp 1 chạm)*
   - Mở khóa iPhone/iPad, cắm cáp vào máy tính, bấm **Tin cậy (Trust)** nếu máy hỏi.
   - Chạy `Cai-Dopamine-S.bat` / `Cai-Dopamine-RH.bat` (Windows), `.command` (macOS) hoặc `./cai-dopamine-s.sh` (Linux) → chọn **`1`** và đăng nhập Apple ID (khuyên dùng Apple ID phụ miễn phí).
   - Bộ cài sẽ tự ghép nối, bật Wi-Fi Lockdown, ký IPA, cài lên máy và chép sẵn khóa ký + file ghép nối vào app.
2. **Tin cậy chứng chỉ &amp; bật Chế độ nhà phát triển (iOS 16+)**
   - Trên iPhone/iPad vào **Cài đặt → Cài đặt chung → Quản lý VPN &amp; Thiết bị** → bấm **Tin cậy** Apple ID vừa dùng.
   - Trên iOS 16+, bật **Chế độ nhà phát triển** trong **Cài đặt → Quyền riêng tư &amp; Bảo mật → Chế độ nhà phát triển** và khởi động lại theo hướng dẫn của iOS.
3. **Mở `Dopamine-S` / `Dopamine-RH` và Jailbreak**
   - Mở app → bấm **Jailbreak** → chọn trình quản lý gói **Sileo** (hoặc Zebra) → đợi máy respring là xong.

---

## Tự gia hạn 7 ngày không cần máy tính (WireGuard · 0 cần VPS)

1. Tải miễn phí app **[WireGuard chính chủ trên App Store (`id1441195209`)](https://apps.apple.com/app/id1441195209)** (hỗ trợ từ iOS 15.0+, 0 cần VPS — không dùng LocalDevVPN cũ nữa).
2. Mở **`Dopamine-S`** (hoặc **`Dopamine-RH`**) → vào mục **Tự gia hạn**:
   - Kiểm tra dòng xanh **`WireGuard cục bộ (127.0.0.1:51820): Đang sẵn sàng · 0 cần VPS`**.
   - Nếu cài ban đầu từ nguồn ngoài chưa có file ghép nối, bấm **Nhập file ghép nối (`pairing.plist`)** để chọn file `.mobiledevicepairing` / `pairingFile.plist` trong app Tệp (hoặc chạy phím `2` `--pair-only` qua cáp USB 5 giây).
   - Đăng nhập đúng Apple ID miễn phí muốn dùng để tự gia hạn (lưu trong Keychain độc lập).
3. Bấm **Xuất &amp; Thiết lập `Loopback.conf` cho WireGuard (0 cần VPS)** → chọn **Xuất / Chia sẻ `Loopback.conf` sang WireGuard** → chọn biểu tượng **WireGuard → Lưu** *(chỉ cần làm 1 lần duy nhất; tương thích luôn với `SideStore.conf` nếu đã có)*.
4. Mở **WireGuard** bật công tắc **`Loopback`** → quay lại **Dopamine** bấm **Kiểm tra kết nối 10.7.0.1** và **Gia hạn ngay (+7 ngày)** (~2 giây).
   - **Mẹo nhỏ:** Nếu máy có cài **SideStore** đang chạy nền, hãy vuốt đóng SideStore trước để nhả cổng UDP `51820` cho bộ phản xạ nội bộ.
5. *(Khuyên dùng)* Tạo **Tự động hóa hàng ngày** trong ứng dụng **Phím tắt (Shortcuts)** của iOS (chọn khung giờ cố định, bật *Chạy ngay lập tức*):
   - Tác vụ 1: **Đặt VPN** → Kết nối **WireGuard (`Loopback`)**
   - Tác vụ 2: **Đợi** `2 giây` → **Mở URL**: `dopamine-s://refresh` *(bản Rootless)* hoặc `dopamine-s-rh://refresh` *(bản RootHide)*
   - Tác vụ 3 *(tùy chọn)*: **Đợi** `8 giây` → **Đặt VPN** → Ngắt kết nối.

### Quy trình gia hạn 2 lớp tự động từ `v3.0.13-s17`
- **Ngày 1 – 3 (`embedded.mobileprovision > 3 ngày`):** Tự gắn App Group (`group.<bundle_id>`), tải profile mới, kiểm định khớp 100% `Entitlements` + `UDID` rồi cập nhật nhanh qua `misagent` (~2 giây, không đóng app).
- **Ngày 4 trở đi (`embedded.mobileprovision ≤ 3 ngày`):** Tự động nâng cấp lên **ký lại đầy đủ &amp; cài đè (`installation_proxy` Upgrade ~23 giây)** để làm mới trực tiếp `embedded.mobileprovision` bên trong `.app` về tròn **7 ngày** — loại bỏ hoàn toàn nguy cơ văng app sau 7 ngày kể cả khi khởi động lại máy để jailbreak lại.

---

## Xử lý sự cố thường gặp trên Windows (`bad device` / trùng file Lockdown / `os error 225`)

### 1. Lỗi `Không mở được dịch vụ truyền file AFC (Lockdown) — bad device` (trùng file `.plist` và `.plist.tmp`)
- **Dấu hiệu:** Bộ cài nhận được iPhone, đăng nhập Apple ID và ký xong IPA bình thường, nhưng tới bước `Đang truyền & cài đặt Dopamine-S lên thiết bị...` thì báo `Không mở được dịch vụ truyền file AFC (Lockdown) — bad device`.
- **Nguyên nhân:** Trong thư mục hệ thống Windows `C:\ProgramData\Apple\Lockdown\` tồn tại **2 file trùng mã UDID của iPhone/iPad**:
  - `<UDID>.plist` *(file cũ từ lâu, chủ sở hữu `Administrators` và bị thiếu quyền `NT AUTHORITY\LOCAL SERVICE:(F)` nên không ghi đè được)*.
  - `<UDID>.plist.tmp` *(file ghép đôi mới hợp lệ vừa tạo nhưng Apple Mobile Device Service bị lỗi `Error 183` không đổi tên đè lên file cũ được)*.
  - Do đó `usbmuxd` vẫn đọc nhầm file `.plist` cũ hết hiệu lực và iPhone từ chối kết nối AFC.
- **Cách xóa file cũ bị trùng (chọn 1 trong 3 cách):**
  - **Cách 1 — Thủ công bằng File Explorer (dễ nhất, 10 giây):**
    1. Nhấn **`Win + R`** → dán `C:\ProgramData\Apple\Lockdown` → nhấn **Enter**.
    2. Tìm 2 file có cùng mã UDID của máy: `<UDID>.plist` *(ngày cũ)* và `<UDID>.plist.tmp` *(ngày hôm nay)*.
    3. **Xóa file `<UDID>.plist` cũ** (bấm **Continue / Tiếp tục** khi Windows hỏi quyền Administrator).
    4. **Đổi tên `<UDID>.plist.tmp`** bỏ đuôi `.tmp` thành **`<UDID>.plist`** *(hoặc xóa luôn cả 2 file nếu muốn rút cáp cắm lại, mở khóa iPhone và bấm **Tin cậy / Trust** từ đầu)*.
    5. Chạy lại `Cai-Dopamine-S.bat` hoặc `Cai-Dopamine-RH.bat`.
  - **Cách 2 — 1-click bằng script tự động (tự bật UAC, không bị lỗi đường dẫn tiếng Việt):**
    - Tải **[`Fix-Lockdown-Windows.bat`](https://raw.githubusercontent.com/hongson117/Dopamine-S/main/installer/windows/Fix-Lockdown-Windows.bat)** → **nháy đúp** → bấm **Yes** trên hộp thoại UAC để tự xóa mọi `.plist` cũ bị kẹt, đổi tên `.plist.tmp` sang `.plist` và cấp lại quyền `LOCAL SERVICE:(F)`.
  - **Cách 3 — Dán 1 dòng vào PowerShell (Run as administrator):**
    ```powershell
    Get-ChildItem "C:\ProgramData\Apple\Lockdown\*.plist.tmp" | ForEach-Object {
        $target = $_.FullName -replace '\.tmp$', ''
        if (Test-Path $target) { Remove-Item -LiteralPath $target -Force }
        Move-Item -LiteralPath $_.FullName -Destination $target -Force
        icacls $target /grant "NT AUTHORITY\LOCAL SERVICE:(F)"
    }
    ```
  - Sau khi xử lý xong, chạy lại `Cai-Dopamine-S.bat` hoặc `Cai-Dopamine-RH.bat` là cài ăn ngay.

### 2. Lỗi `os error 225` (Windows Defender chặn file exploit `kfd`)
- Tạm tắt **Real-time protection** trong *Windows Security → Virus &amp; threat protection* trong 1 phút khi chạy bộ cài USB, rồi bật lại ngay sau khi cài xong.

---

## Lịch sử cập nhật gần nhất

- **`v3.0.13-s19`:** Bổ sung **kết nối trực tiếp không cần VPN** qua `lo0` (`en0` Wi-Fi hoặc `bridge100` Điểm truy cập cá nhân — chạy được ngay cả trên 4G/5G không cần Wi-Fi khi bật Hotspot), tự động rơi về WireGuard `127.0.0.1:51820` nếu cả Wi-Fi lẫn Hotspot đều tắt.
- **`v3.0.13-s18`:** Sửa lỗi gửi nhầm `cpd` cũ sau `resync` (`hsc 434`) trong `isideload`, ưu tiên máy chủ Anisette ổn định (`mac-ani.jkcoxson.com` → `ani.sidestore.io` → `ani.jkcoxson.com` → `anisette.lillq.me`) trên cả app iOS lẫn bộ cài USB, và tự làm mới `ani_state` cũ khi gặp `-22406`.
- **`v3.0.13-s17`:** Sửa triệt để lỗi hết 7 ngày vẫn out (`ensure_app_group` + kiểm định `Entitlements` + tự ký lại đầy đủ khi `embedded.mobileprovision ≤ 3 ngày`), rebind đồng bộ WireGuard `127.0.0.1:51820` + retry 4 lần trên `utun*`, khóa UIKit main-thread (sửa crash AutoLayout nền), tự dọn rác `/tmp` và bổ sung script `Fix-Lockdown-Windows.bat`.
- **`v3.0.13-s16`:** Luôn hiển thị nút **Xuất &amp; Thiết lập `Loopback.conf` cho WireGuard (0 cần VPS)** (mở menu chia sẻ `.conf`, sao chép cấu hình và link App Store — khắc phục việc WireGuard chính chủ không đăng ký URL scheme `wireguard://`).
- **`v3.0.13-s15`:** Gỡ sạch `sing-box` và `Karing`, giữ duy nhất **`LocalDevVPN › WireGuard`** kèm bộ phản xạ WireGuard cục bộ `127.0.0.1:51820` (`wg_loopback.rs`) và hướng dẫn cài qua `a-Shell mini` cho iOS 27+.
- **`v3.0.13-s11` – `s13`:** Bổ sung tự cập nhật 1 chạm trực tiếp từ GitHub (kiểm tra SHA-256 + tự ký cài đè), tinh chỉnh UI và nâng cấp hệ thống kiểm tra phiên bản tự động.

---

## Ghi công &amp; Giấy phép

- Lõi jailbreak: **[opa334/Dopamine](https://github.com/opa334/Dopamine)** (`3.0.13`, commit `5b1d2c1c3b`) và **[roothide/Dopamine-roothide](https://github.com/roothide/Dopamine-roothide)** (`3.0.13-30`, commit `9617d75f47`).
- Lõi ký &amp; giao tiếp thiết bị: dựa trên hệ sinh thái mã nguồn mở Rust (`idevice`, `isideload`, `apple-codesign-quick`).
- Bộ phản xạ WireGuard cục bộ `127.0.0.1:51820`: triển khai thuần Rust chuẩn RFC 7693 / RFC 7748 tương thích cấu hình công khai `em_proxy` (`SideStore.conf` / `Loopback.conf`).
- Phát hành mã nguồn mở theo giấy phép của dự án gốc và MIT cho phần lõi tự gia hạn / bộ cài bổ sung.

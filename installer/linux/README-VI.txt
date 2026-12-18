=== HƯỚNG DẪN CÀI ĐẶT DOPAMINE-S / DOPAMINE-RH TRÊN LINUX ===

1. Cài và chạy usbmuxd:
   - Ubuntu / Debian: sudo apt update && sudo apt install -y usbmuxd libimobiledevice-utils && sudo systemctl start usbmuxd
   - Arch Linux:      sudo pacman -S usbmuxd && sudo systemctl start usbmuxd
   - Fedora:          sudo dnf install usbmuxd && sudo systemctl start usbmuxd
2. Cắm cáp USB kết nối iPhone / iPad, mở khóa màn hình và bấm "Tin cậy" (Trust).
3. Giải nén gói tar.gz và chạy:
   chmod +x cai-dopamine-s.sh dopamine-s-linux
   ./cai-dopamine-s.sh
   - Hoặc ký bằng .p12:
     ./dopamine-s-linux --p12 cert.p12 --profile app.mobileprovision ./Dopamine-S.ipa
4. Sau khi cài xong (tự gia hạn 7 ngày bằng WireGuard — 0 cần VPS):
   - Vào Cài đặt > Cài đặt chung > Quản lý VPN & Thiết bị > Tin cậy chứng chỉ.
   - Tải WireGuard chính chủ miễn phí từ App Store (iOS 15.0+):
     https://apps.apple.com/app/id1441195209
   - Mở Dopamine-S / Dopamine-RH > mục "Tự gia hạn (7 ngày)" > bấm "Xuất & Thiết lập Loopback.conf cho WireGuard (0 cần VPS)" (hoặc nhập file Loopback.conf đi kèm trong gói này vào WireGuard) > bật công tắc Loopback trong WireGuard.
   - Đăng nhập đúng Apple ID vừa cài để tự gia hạn hàng ngày (tự ký lại đầy đủ khi hạn gốc ≤ 3 ngày) & tự cập nhật từ GitHub.

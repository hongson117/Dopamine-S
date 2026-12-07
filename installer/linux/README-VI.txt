=== HƯỚNG DẪN CÀI ĐẶT DOPAMINE-S TRÊN LINUX ===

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
4. Sau khi cài xong:
   - Vào Cài đặt > Cài đặt chung > Quản lý VPN & Thiết bị > Tin cậy chứng chỉ.
   - Tải LocalDevVPN từ App Store (iOS 14.0+).
   - Mở Dopamine-S > mục "Tự gia hạn (7 ngày)" > đăng nhập đúng Apple ID vừa cài.

=== HƯỚNG DẪN CÀI ĐẶT DOPAMINE-S TRÊN MACOS ===

1. Cắm cáp USB kết nối iPhone / iPad, mở khóa màn hình và bấm "Tin cậy" (Trust).
2. Giải nén gói ZIP, mở Terminal chạy `chmod +x Cai-Dopamine-S.command dopamine-s-mac` (hoặc chuột phải > Mở).
3. Nhấn đúp `Cai-Dopamine-S.command` (chọn 1) và nhập Apple ID (+ mã 2FA 6 số nếu có).
   - Hoặc ký bằng .p12:
     ./dopamine-s-mac --p12 cert.p12 --profile app.mobileprovision ./Dopamine-S.ipa
4. Sau khi cài xong:
   - Vào Cài đặt > Cài đặt chung > Quản lý VPN & Thiết bị > Tin cậy chứng chỉ.
   - Tải Karing miễn phí từ App Store (iOS 15.0+, thay thế LocalDevVPN):
     https://apps.apple.com/app/id6472431552
   - Mở Dopamine-S / Dopamine-RH > mục "Tự gia hạn (7 ngày)" > bấm "Nạp file cấu hình 1 chạm vào Karing" (tắt Chế độ người mới > TUN > Địa chỉ Loopback: 10.7.0.1) rồi đăng nhập đúng Apple ID vừa cài để tự gia hạn hàng ngày & tự cập nhật từ GitHub.

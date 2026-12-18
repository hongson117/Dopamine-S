=== HƯỚNG DẪN CÀI ĐẶT DOPAMINE-S / DOPAMINE-RH TRÊN MACOS ===

1. Cắm cáp USB kết nối iPhone / iPad, mở khóa màn hình và bấm "Tin cậy" (Trust).
2. Giải nén gói ZIP, mở Terminal chạy `chmod +x Cai-Dopamine-S.command dopamine-s-mac` (hoặc chuột phải > Mở).
3. Nhấn đúp `Cai-Dopamine-S.command` (hoặc `Cai-Dopamine-RH.command`, chọn 1) và nhập Apple ID (+ mã 2FA 6 số nếu có).
   - Hoặc ký bằng .p12:
     ./dopamine-s-mac --p12 cert.p12 --profile app.mobileprovision ./Dopamine-S.ipa
4. Sau khi cài xong (tự gia hạn 7 ngày bằng WireGuard — 0 cần VPS):
   - Vào Cài đặt > Cài đặt chung > Quản lý VPN & Thiết bị > Tin cậy chứng chỉ.
   - Tải WireGuard chính chủ miễn phí từ App Store (iOS 15.0+):
     https://apps.apple.com/app/id1441195209
   - Mở Dopamine-S / Dopamine-RH > mục "Tự gia hạn (7 ngày)" > bấm "Xuất & Thiết lập Loopback.conf cho WireGuard (0 cần VPS)" (hoặc nhập file Loopback.conf đi kèm trong gói này vào WireGuard) > bật công tắc Loopback trong WireGuard.
   - Đăng nhập đúng Apple ID vừa cài để tự gia hạn hàng ngày (tự ký lại đầy đủ khi hạn gốc ≤ 3 ngày) & tự cập nhật từ GitHub.

=== HUONG DAN CAI DAT DOPAMINE-S / DOPAMINE-RH TREN WINDOWS ===

1. Cai Apple Devices (hoac iTunes ban desktop tu Apple, khong can dang nhap).
2. Cam cap USB ket noi iPhone / iPad, mo khoa man hinh va bam "Tin cay" (Trust).
3. Giai nen toan bo file ZIP, bam dup vao file Cai-Dopamine-S.bat (hoac Cai-Dopamine-RH.bat).
   * Neu gap loi "bad device" / ket file Lockdown (.plist + .plist.tmp):
     Bam dup vao Fix-Lockdown-Windows.bat (chon Yes tren UAC), sau do chay lai file cai dat.
4. Nhap Apple ID + mat khau (+ ma 2FA 6 so neu co).
   - Hoac dung chung chi .p12:
     dopamine-s-win.exe --p12 cert.p12 --profile app.mobileprovision Dopamine-S.ipa
5. Sau khi cai xong (tu gia han 7 ngay bang WireGuard - 0 can VPS):
   - Tren iPhone/iPad: Cai dat > Cai dat chung > Quan ly VPN & Thiet bi > Tin cay chung chi.
   - Tai WireGuard chinh chu mien phi tren App Store (iOS 15.0+):
     https://apps.apple.com/app/id1441195209
   - Mo Dopamine-S / Dopamine-RH > muc "Tu gia han (7 ngay)" > bam "Xuat & Thiet lap Loopback.conf cho WireGuard (0 can VPS)" (hoac nap file Loopback.conf di kem trong thu muc nay vao app WireGuard) > bat cong tac Loopback trong WireGuard.
   - Dang nhap dung Apple ID vua cai de app tu gia han hang ngay (tu ky lai day du khi han goc <= 3 ngay) & tu cap nhat tu GitHub!

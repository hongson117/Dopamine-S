#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
chmod +x ./dopamine-s-linux 2>/dev/null || true

echo "=============================================================="
echo "  Bộ Cài Dopamine-S RootHide cho Linux (iPhone & iPad)"
echo "=============================================================="

if [ ! -S /var/run/usbmuxd ]; then
  echo ""
  echo "[!] Không thấy socket /var/run/usbmuxd."
  echo "    Hãy cài và khởi động dịch vụ usbmuxd trước:"
  echo "      Ubuntu/Debian: sudo apt update && sudo apt install -y usbmuxd libimobiledevice-utils && sudo systemctl start usbmuxd"
  echo "      Arch Linux:    sudo pacman -S usbmuxd && sudo systemctl start usbmuxd"
  echo "      Fedora:        sudo dnf install usbmuxd && sudo systemctl start usbmuxd"
  echo ""
fi

echo "  1. Cài Dopamine-RH (RootHide) bằng Apple ID + Tự gia hạn 7 ngày"
echo "  2. Sửa / Cập nhật file ghép nối (--pair-only)"
echo "  3. Xem danh sách iPhone/iPad đang cắm USB"
echo ""
read -r -p "Chọn chế độ (1/2/3, Enter = 1): " CHOICE
CHOICE="${CHOICE:-1}"

case "$CHOICE" in
  1) ./dopamine-s-linux ./Dopamine-S-Roothide.ipa ;;
  2) ./dopamine-s-linux --pair-only ;;
  3) ./dopamine-s-linux --list-devices ;;
  *) echo "Lựa chọn không hợp lệ." ;;
esac

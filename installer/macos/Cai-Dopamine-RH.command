#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
chmod +x ./dopamine-s-mac 2>/dev/null || true

echo "=============================================================="
echo "  Bộ Cài Dopamine-S RootHide cho macOS (Universal arm64+x64)"
echo "=============================================================="
echo ""
echo "  1. Cài Dopamine-RH (RootHide) bằng Apple ID + Tự gia hạn 7 ngày"
echo "  2. Sửa / Cập nhật file ghép nối (--pair-only)"
echo "  3. Xem danh sách iPhone/iPad đang cắm USB"
echo ""
read -r -p "Chọn chế độ (1/2/3, Enter = 1): " CHOICE
CHOICE="${CHOICE:-1}"

case "$CHOICE" in
  1) ./dopamine-s-mac ./Dopamine-S-Roothide.ipa ;;
  2) ./dopamine-s-mac --pair-only ;;
  3) ./dopamine-s-mac --list-devices ;;
  *) echo "Lựa chọn không hợp lệ." ;;
esac

echo ""
read -r -p "Nhấn Enter để đóng cửa sổ..."

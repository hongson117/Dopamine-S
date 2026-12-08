@echo off
chcp 65001 >nul
cd /d "%~dp0"
echo ==============================================================
echo   Bo Cai Dopamine-S RootHide cho Windows (iPhone ^& iPad)
echo ==============================================================
echo.
echo   1. Cai Dopamine-RH (RootHide) bang Apple ID + Tu gia han 7 ngay
echo   2. Sua / Cap nhat file ghep noi (--pair-only, khong can cai lai)
echo   3. Xem danh sach iPhone/iPad dang cam USB
echo.
set /p CHOICE="Chon che do (1/2/3, Enter = 1): "
if "%CHOICE%"=="" set CHOICE=1

if "%CHOICE%"=="1" (
  "%~dp0dopamine-s-win.exe" "%~dp0Dopamine-S-Roothide.ipa"
) else if "%CHOICE%"=="2" (
  "%~dp0dopamine-s-win.exe" --pair-only
) else if "%CHOICE%"=="3" (
  "%~dp0dopamine-s-win.exe" --list-devices
) else (
  echo Lua chon khong hop le.
)
echo.
pause

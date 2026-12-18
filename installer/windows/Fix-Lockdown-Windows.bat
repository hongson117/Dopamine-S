@echo off
chcp 65001 >nul
echo ========================================================================
echo  Sua loi "bad device" / ket file Lockdown (.plist.tmp) tren Windows
echo ========================================================================
net session >nul 2>&1
if %errorlevel% neq 0 (
    echo [LOI] Hay chuot phai vao file nay va chon "Run as administrator"!
    pause
    exit /b 1
)

set "LOCKDIR=C:\ProgramData\Apple\Lockdown"
if not exist "%LOCKDIR%" (
    echo [LOI] Khong tim thay thu muc %LOCKDIR%. Hay cai Apple Devices hoac iTunes truoc.
    pause
    exit /b 1
)

set "FIXED=0"
for %%F in ("%LOCKDIR%\*.plist.tmp") do (
    set "TMPFILE=%%~fF"
    set "BASE=%%~nF"
    setlocal enabledelayedexpansion
    set "TARGET=%LOCKDIR%\!BASE!"
    echo [PHAT HIEN] !TMPFILE!
    if exist "!TARGET!" (
        del /f /q "!TARGET!"
        if errorlevel 1 (
            echo   [LOI] Khong xoa duoc file cu bi ket: !TARGET!
        ) else (
            echo   [OK] Da xoa file Lockdown cu bi ket: !TARGET!
        )
    )
    move /y "!TMPFILE!" "!TARGET!" >nul
    if errorlevel 1 (
        echo   [LOI] Khong doi ten duoc .plist.tmp sang !TARGET!
    ) else (
        icacls "!TARGET!" /grant "NT AUTHORITY\LOCAL SERVICE:(F)" >nul
        echo   [OK] Da nap file ghep doi moi va cap lai quyen LOCAL SERVICE.
    )
    endlocal
    set "FIXED=1"
)

if "%FIXED%"=="0" (
    echo [INFO] Khong thay file .plist.tmp bi ket trong %LOCKDIR%.
    echo Neu van gap loi "bad device", hay rut cap cam lai, mo khoa iPhone va bam Tin cay (Trust).
) else (
    echo.
    echo [HOAN TAT] Da sua xong file Lockdown bi ket. Hay chay lai Cai-Dopamine-S.bat / Cai-Dopamine-RH.bat!
)
echo.
pause

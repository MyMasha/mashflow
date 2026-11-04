"""Sonde : était du bureau / fenêtres Figma (UTF-8 safe)."""

from __future__ import annotations

import subprocess
import sys

sys.stdout.reconfigure(encoding="utf-8")


def ps(command: str) -> str:
    result = subprocess.run(
        ["powershell", "-NoProfile", "-Command", command],
        capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120)
    return (result.stdout or "") + (result.stderr or "")


if __name__ == "__main__":
    print(ps(
        "Get-Process Figma,figma_agent -ErrorAction SilentlyContinue | "
        "Select-Object Id,ProcessName,MainWindowHandle,MainWindowTitle,"
        "Responding | Format-Table -AutoSize | Out-String -Width 200"))
    print(ps(
        "Add-Type -AssemblyName System.Windows.Forms;"
        "[System.Windows.Forms.Screen]::AllScreens | ForEach-Object { "
        "$_.DeviceName + ' ' + $_.Bounds.ToString() }"))
    print(ps(
        "Get-ChildItem \"$env:USERPROFILE\\Documents\\OpenHands-main\\MashNais\\design\\out\" "
        "-Filter *.png | Select-Object Name,Length,LastWriteTime | "
        "Format-Table -AutoSize | Out-String -Width 200"))

"""Controlled side-by-side dictation benchmark stopwatch and scorer for Draftr vs Wispr Flow."""

from __future__ import annotations

import argparse
import ctypes
from ctypes import wintypes
import html
import json
import math
import os
from pathlib import Path
import re
import shutil
import statistics
import struct
import subprocess
import sys
import tempfile
import threading
import time
import tkinter as tk
from tkinter import ttk
import unittest
import wave

BENCH_DIR = Path(__file__).resolve().parent
DEFAULT_PROMPTS_PATH = BENCH_DIR / "prompts.json"
DEFAULT_RESULTS_PATH = BENCH_DIR / "results.json"
DEFAULT_REPORT_PATH = BENCH_DIR / "REPORT.md"
DEFAULT_HTML_REPORT_PATH = BENCH_DIR / "REPORT.html"
DEFAULT_AUDIO_DIR = BENCH_DIR / "audio"

POLL_BOX_MS = 5
SETTLE_WINDOW_MS = 800
CANARY_CHECK_DELAY_MS = 1200
MIN_HOLD_SECONDS = 0.35
HOLD_SKEW_THRESHOLD_S = 0.75
DEFAULT_TIMEOUT_S = 15.0
PROMPT5_TIMEOUT_S = 25.0
AUTO_PRE_PLAY_WAIT_S = 0.50
AUTO_POST_PLAY_WAIT_S = 0.35

CF_UNICODETEXT = 13
GMEM_MOVEABLE = 0x0002
TH32CS_SNAPPROCESS = 0x00000002
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
MAX_PATH = 260
INPUT_KEYBOARD = 1
KEYEVENTF_EXTENDEDKEY = 0x0001
KEYEVENTF_KEYUP = 0x0002
EXTENDED_VKS = {0xA3, 0xA5, 0x5B, 0x5C, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2D, 0x2E}
GA_ROOT = 2
WAVE_MAPPER = 0xFFFFFFFF
WAVE_FORMAT_PCM = 1
WHDR_DONE = 0x00000001

HOTKEY_PRESETS: dict[str, dict[str, object]] = {
    "right_ctrl": {"label": "Right Ctrl", "vks": [0xA3]},
    "left_ctrl_win": {"label": "Left Ctrl + Left Win", "vks": [0xA2, 0x5B]},
    "ctrl_space": {"label": "Left Ctrl + Space", "vks": [0xA2, 0x20]},
    "ctrl_down": {"label": "Left Ctrl + Down", "vks": [0xA2, 0x28]},
    "alt_space": {"label": "Left Alt + Space", "vks": [0xA4, 0x20]},
    "right_alt": {"label": "Right Alt", "vks": [0xA5]},
    "f13": {"label": "F13", "vks": [0x7C]},
}

APP_DEFAULT_PRESET: dict[str, str] = {
    "draftr_raw_local": "right_ctrl",
    "wispr_flow": "left_ctrl_win",
    "superwhisper": "ctrl_space",
    "superwhisper_turbo_sl1": "ctrl_space",
    "superwhisper_turbo_raw": "ctrl_down",
    "superwhisper_sv1_raw": "ctrl_down",
    "superwhisper_cohere_s1mini": "ctrl_space",
    "superwhisper_cloud_pro": "ctrl_space",
}

APP_DEFAULT_HOTKEY_MODE: dict[str, str] = {
    "draftr_raw_local": "hold",
    "wispr_flow": "hold",
    "superwhisper": "toggle",
    "superwhisper_turbo_sl1": "toggle",
    "superwhisper_turbo_raw": "toggle",
    "superwhisper_sv1_raw": "toggle",
    "superwhisper_cohere_s1mini": "toggle",
    "superwhisper_cloud_pro": "toggle",
}

APP_LABELS: dict[str, str] = {
    "draftr_raw_local": "Draftr (Raw Local)",
    "wispr_flow": "Wispr Flow (Free Cloud)",
    "superwhisper": "Superwhisper",
    "superwhisper_turbo_sl1": "Superwhisper (Turbo + S1 Cloud)",
    "superwhisper_turbo_raw": "Superwhisper (Turbo Raw Local)",
    "superwhisper_sv1_raw": "Superwhisper (S1-Voice Raw Cloud)",
    "superwhisper_cohere_s1mini": "Superwhisper (Cohere + S1-Mini)",
    "superwhisper_cloud_pro": "Superwhisper (S1 Cloud Pro)",
}

APP_OFFLINE_COST: dict[str, dict[str, str]] = {
    "draftr_raw_local": {
        "offline": "Yes (100% local)",
        "cost": "$0 / unlimited",
    },
    "wispr_flow": {
        "offline": "No (cloud LLM)",
        "cost": "Free tier (2,000 words/week cap)",
    },
    "superwhisper": {
        "offline": "Yes (local Whisper)",
        "cost": "Free tier (unlimited local; Pro $8.49/mo)",
    },
    "superwhisper_turbo_sl1": {
        "offline": "Hybrid (local Whisper + sl-1 cloud LLM)",
        "cost": "Pro trial / $8.49/mo",
    },
    "superwhisper_turbo_raw": {
        "offline": "Yes (100% local Whisper)",
        "cost": "Free tier ($0 / unlimited)",
    },
    "superwhisper_sv1_raw": {
        "offline": "No (cloud sv-1, no LLM)",
        "cost": "Pro tier ($8.49/mo)",
    },
    "superwhisper_cohere_s1mini": {
        "offline": "Yes (100% local Cohere + s1-mini)",
        "cost": "Pro tier ($8.49/mo)",
    },
    "superwhisper_cloud_pro": {
        "offline": "No (cloud sv-1 + sl-1)",
        "cost": "Pro tier ($8.49/mo)",
    },
}

WISPR_PROCESS_NAMES = {"wispr flow.exe", "wisprflow.exe", "flow.exe"}
DRAFTR_PROCESS_NAMES = {"draftr.exe"}
SUPERWHISPER_PROCESS_NAMES = {"superwhisper.exe", "superwhisper desktop.exe"}

CONTRACTIONS: list[tuple[re.Pattern[str], str]] = [
    (re.compile(r"\bcan't\b"), "cannot"),
    (re.compile(r"\bwon't\b"), "will not"),
    (re.compile(r"\bshan't\b"), "shall not"),
    (re.compile(r"\blet's\b"), "let us"),
    (re.compile(r"\bi'm\b"), "i am"),
    (re.compile(r"\bit's\b"), "it is"),
    (re.compile(r"\bthat's\b"), "that is"),
    (re.compile(r"\bthere's\b"), "there is"),
    (re.compile(r"\bhere's\b"), "here is"),
    (re.compile(r"\bwhat's\b"), "what is"),
    (re.compile(r"\bwho's\b"), "who is"),
    (re.compile(r"\bwhere's\b"), "where is"),
    (re.compile(r"\bwhen's\b"), "when is"),
    (re.compile(r"\bhow's\b"), "how is"),
    (re.compile(r"\bhe's\b"), "he is"),
    (re.compile(r"\bshe's\b"), "she is"),
    (re.compile(r"\b([a-z]+)n't\b"), r"\1 not"),
    (re.compile(r"\b([a-z]+)'ll\b"), r"\1 will"),
    (re.compile(r"\b([a-z]+)'re\b"), r"\1 are"),
    (re.compile(r"\b([a-z]+)'ve\b"), r"\1 have"),
    (re.compile(r"\b([a-z]+)'d\b"), r"\1 would"),
]


class PROCESSENTRY32W(ctypes.Structure):
    _fields_ = [
        ("dwSize", wintypes.DWORD),
        ("cntUsage", wintypes.DWORD),
        ("th32ProcessID", wintypes.DWORD),
        ("th32DefaultHeapID", ctypes.c_void_p),
        ("th32ModuleID", wintypes.DWORD),
        ("cntThreads", wintypes.DWORD),
        ("th32ParentProcessID", wintypes.DWORD),
        ("pcPriClassBase", wintypes.LONG),
        ("dwFlags", wintypes.DWORD),
        ("szExeFile", wintypes.WCHAR * MAX_PATH),
    ]


class PROCESS_MEMORY_COUNTERS_EX(ctypes.Structure):
    _fields_ = [
        ("cb", wintypes.DWORD),
        ("PageFaultCount", wintypes.DWORD),
        ("PeakWorkingSetSize", ctypes.c_size_t),
        ("WorkingSetSize", ctypes.c_size_t),
        ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
        ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
        ("PagefileUsage", ctypes.c_size_t),
        ("PeakPagefileUsage", ctypes.c_size_t),
        ("PrivateUsage", ctypes.c_size_t),
    ]


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [
        ("dx", wintypes.LONG),
        ("dy", wintypes.LONG),
        ("mouseData", wintypes.DWORD),
        ("dwFlags", wintypes.DWORD),
        ("time", wintypes.DWORD),
        ("dwExtraInfo", ctypes.c_size_t),
    ]


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [
        ("wVk", wintypes.WORD),
        ("wScan", wintypes.WORD),
        ("dwFlags", wintypes.DWORD),
        ("time", wintypes.DWORD),
        ("dwExtraInfo", ctypes.c_size_t),
    ]


class HARDWAREINPUT(ctypes.Structure):
    _fields_ = [
        ("uMsg", wintypes.DWORD),
        ("wParamL", wintypes.WORD),
        ("wParamH", wintypes.WORD),
    ]


class _INPUT_UNION(ctypes.Union):
    _fields_ = [
        ("mi", MOUSEINPUT),
        ("ki", KEYBDINPUT),
        ("hi", HARDWAREINPUT),
    ]


class INPUT(ctypes.Structure):
    _fields_ = [
        ("type", wintypes.DWORD),
        ("DUMMYUNIONNAME", _INPUT_UNION),
    ]


class WAVEOUTCAPSW(ctypes.Structure):
    _fields_ = [
        ("wMid", wintypes.WORD),
        ("wPid", wintypes.WORD),
        ("vDriverVersion", wintypes.UINT),
        ("szPname", wintypes.WCHAR * 32),
        ("dwFormats", wintypes.DWORD),
        ("wChannels", wintypes.WORD),
        ("wReserved1", wintypes.WORD),
        ("dwSupport", wintypes.DWORD),
    ]


class WAVEINCAPSW(ctypes.Structure):
    _fields_ = [
        ("wMid", wintypes.WORD),
        ("wPid", wintypes.WORD),
        ("vDriverVersion", wintypes.UINT),
        ("szPname", wintypes.WCHAR * 32),
        ("dwFormats", wintypes.DWORD),
        ("wChannels", wintypes.WORD),
        ("wReserved1", wintypes.WORD),
    ]


class WAVEFORMATEX(ctypes.Structure):
    _fields_ = [
        ("wFormatTag", wintypes.WORD),
        ("nChannels", wintypes.WORD),
        ("nSamplesPerSec", wintypes.DWORD),
        ("nAvgBytesPerSec", wintypes.DWORD),
        ("nBlockAlign", wintypes.WORD),
        ("wBitsPerSample", wintypes.WORD),
        ("cbSize", wintypes.WORD),
    ]


class WAVEHDR(ctypes.Structure):
    _fields_ = [
        ("lpData", ctypes.c_void_p),
        ("dwBufferLength", wintypes.DWORD),
        ("dwBytesRecorded", wintypes.DWORD),
        ("dwUser", ctypes.c_size_t),
        ("dwFlags", wintypes.DWORD),
        ("dwLoops", wintypes.DWORD),
        ("lpNext", ctypes.c_void_p),
        ("reserved", ctypes.c_size_t),
    ]


class _Win32Api:
    """Lazy-initialized Win32 DLL bindings with explicit 64-bit argtypes/restype."""

    def __init__(self) -> None:
        self._ready = False
        self.user32 = None
        self.kernel32 = None
        self.psapi = None
        self.winmm = None

    def ensure(self) -> None:
        if self._ready:
            return
        if sys.platform != "win32":
            raise RuntimeError("Win32 API is only available on Windows")

        user32 = ctypes.WinDLL("user32", use_last_error=True)
        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        psapi = ctypes.WinDLL("psapi", use_last_error=True)
        winmm = ctypes.WinDLL("winmm", use_last_error=True)

        user32.OpenClipboard.argtypes = [wintypes.HWND]
        user32.OpenClipboard.restype = wintypes.BOOL
        user32.EmptyClipboard.argtypes = []
        user32.EmptyClipboard.restype = wintypes.BOOL
        user32.SetClipboardData.argtypes = [wintypes.UINT, wintypes.HANDLE]
        user32.SetClipboardData.restype = wintypes.HANDLE
        user32.GetClipboardData.argtypes = [wintypes.UINT]
        user32.GetClipboardData.restype = wintypes.HANDLE
        user32.IsClipboardFormatAvailable.argtypes = [wintypes.UINT]
        user32.IsClipboardFormatAvailable.restype = wintypes.BOOL
        user32.CloseClipboard.argtypes = []
        user32.CloseClipboard.restype = wintypes.BOOL
        user32.GetAsyncKeyState.argtypes = [ctypes.c_int]
        user32.GetAsyncKeyState.restype = ctypes.c_short
        user32.SendInput.argtypes = [wintypes.UINT, ctypes.POINTER(INPUT), ctypes.c_int]
        user32.SendInput.restype = wintypes.UINT
        user32.MapVirtualKeyW.argtypes = [wintypes.UINT, wintypes.UINT]
        user32.MapVirtualKeyW.restype = wintypes.UINT
        user32.SetForegroundWindow.argtypes = [wintypes.HWND]
        user32.SetForegroundWindow.restype = wintypes.BOOL
        user32.GetForegroundWindow.argtypes = []
        user32.GetForegroundWindow.restype = wintypes.HWND
        user32.GetAncestor.argtypes = [wintypes.HWND, wintypes.UINT]
        user32.GetAncestor.restype = wintypes.HWND

        kernel32.GlobalAlloc.argtypes = [wintypes.UINT, ctypes.c_size_t]
        kernel32.GlobalAlloc.restype = wintypes.HANDLE
        kernel32.GlobalFree.argtypes = [wintypes.HANDLE]
        kernel32.GlobalFree.restype = wintypes.HANDLE
        kernel32.GlobalLock.argtypes = [wintypes.HANDLE]
        kernel32.GlobalLock.restype = ctypes.c_void_p
        kernel32.GlobalUnlock.argtypes = [wintypes.HANDLE]
        kernel32.GlobalUnlock.restype = wintypes.BOOL
        kernel32.GlobalSize.argtypes = [wintypes.HANDLE]
        kernel32.GlobalSize.restype = ctypes.c_size_t

        kernel32.CreateToolhelp32Snapshot.argtypes = [wintypes.DWORD, wintypes.DWORD]
        kernel32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
        kernel32.Process32FirstW.argtypes = [wintypes.HANDLE, ctypes.POINTER(PROCESSENTRY32W)]
        kernel32.Process32FirstW.restype = wintypes.BOOL
        kernel32.Process32NextW.argtypes = [wintypes.HANDLE, ctypes.POINTER(PROCESSENTRY32W)]
        kernel32.Process32NextW.restype = wintypes.BOOL
        kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        kernel32.OpenProcess.restype = wintypes.HANDLE
        kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
        kernel32.CloseHandle.restype = wintypes.BOOL

        psapi.GetProcessMemoryInfo.argtypes = [
            wintypes.HANDLE,
            ctypes.POINTER(PROCESS_MEMORY_COUNTERS_EX),
            wintypes.DWORD,
        ]
        psapi.GetProcessMemoryInfo.restype = wintypes.BOOL

        winmm.waveOutGetNumDevs.argtypes = []
        winmm.waveOutGetNumDevs.restype = wintypes.UINT
        winmm.waveOutGetDevCapsW.argtypes = [ctypes.c_size_t, ctypes.POINTER(WAVEOUTCAPSW), wintypes.UINT]
        winmm.waveOutGetDevCapsW.restype = wintypes.UINT
        winmm.waveOutOpen.argtypes = [
            ctypes.POINTER(ctypes.c_void_p),
            wintypes.UINT,
            ctypes.POINTER(WAVEFORMATEX),
            ctypes.c_size_t,
            ctypes.c_size_t,
            wintypes.DWORD,
        ]
        winmm.waveOutOpen.restype = wintypes.UINT
        winmm.waveOutPrepareHeader.argtypes = [ctypes.c_void_p, ctypes.POINTER(WAVEHDR), wintypes.UINT]
        winmm.waveOutPrepareHeader.restype = wintypes.UINT
        winmm.waveOutWrite.argtypes = [ctypes.c_void_p, ctypes.POINTER(WAVEHDR), wintypes.UINT]
        winmm.waveOutWrite.restype = wintypes.UINT
        winmm.waveOutUnprepareHeader.argtypes = [ctypes.c_void_p, ctypes.POINTER(WAVEHDR), wintypes.UINT]
        winmm.waveOutUnprepareHeader.restype = wintypes.UINT
        winmm.waveOutReset.argtypes = [ctypes.c_void_p]
        winmm.waveOutReset.restype = wintypes.UINT
        winmm.waveOutClose.argtypes = [ctypes.c_void_p]
        winmm.waveOutClose.restype = wintypes.UINT

        winmm.waveInGetNumDevs.argtypes = []
        winmm.waveInGetNumDevs.restype = wintypes.UINT
        winmm.waveInGetDevCapsW.argtypes = [ctypes.c_size_t, ctypes.POINTER(WAVEINCAPSW), wintypes.UINT]
        winmm.waveInGetDevCapsW.restype = wintypes.UINT
        winmm.waveInOpen.argtypes = [
            ctypes.POINTER(ctypes.c_void_p),
            wintypes.UINT,
            ctypes.POINTER(WAVEFORMATEX),
            ctypes.c_size_t,
            ctypes.c_size_t,
            wintypes.DWORD,
        ]
        winmm.waveInOpen.restype = wintypes.UINT
        winmm.waveInPrepareHeader.argtypes = [ctypes.c_void_p, ctypes.POINTER(WAVEHDR), wintypes.UINT]
        winmm.waveInPrepareHeader.restype = wintypes.UINT
        winmm.waveInAddBuffer.argtypes = [ctypes.c_void_p, ctypes.POINTER(WAVEHDR), wintypes.UINT]
        winmm.waveInAddBuffer.restype = wintypes.UINT
        winmm.waveInStart.argtypes = [ctypes.c_void_p]
        winmm.waveInStart.restype = wintypes.UINT
        winmm.waveInStop.argtypes = [ctypes.c_void_p]
        winmm.waveInStop.restype = wintypes.UINT
        winmm.waveInReset.argtypes = [ctypes.c_void_p]
        winmm.waveInReset.restype = wintypes.UINT
        winmm.waveInUnprepareHeader.argtypes = [ctypes.c_void_p, ctypes.POINTER(WAVEHDR), wintypes.UINT]
        winmm.waveInUnprepareHeader.restype = wintypes.UINT
        winmm.waveInClose.argtypes = [ctypes.c_void_p]
        winmm.waveInClose.restype = wintypes.UINT

        self.user32 = user32
        self.kernel32 = kernel32
        self.psapi = psapi
        self.winmm = winmm
        self._ready = True


_WIN32 = _Win32Api()


def _open_clipboard_with_retry(attempts: int = 5, delay_s: float = 0.020) -> None:
    _WIN32.ensure()
    last_err = 0
    for idx in range(attempts):
        if _WIN32.user32.OpenClipboard(None):
            return
        last_err = ctypes.get_last_error()
        if idx + 1 < attempts:
            time.sleep(delay_s)
    raise ctypes.WinError(last_err)


def set_win32_clipboard_text(text: str) -> None:
    """Write UTF-16LE Unicode text to the Windows clipboard via Win32 ctypes."""
    _WIN32.ensure()
    raw = (text + "\0").encode("utf-16-le")
    hglobal = _WIN32.kernel32.GlobalAlloc(GMEM_MOVEABLE, len(raw))
    if not hglobal:
        raise ctypes.WinError(ctypes.get_last_error())

    ptr = _WIN32.kernel32.GlobalLock(hglobal)
    if not ptr:
        err = ctypes.get_last_error()
        _WIN32.kernel32.GlobalFree(hglobal)
        raise ctypes.WinError(err)

    try:
        ctypes.memmove(ptr, raw, len(raw))
    finally:
        _WIN32.kernel32.GlobalUnlock(hglobal)

    _open_clipboard_with_retry()
    try:
        if not _WIN32.user32.EmptyClipboard():
            err = ctypes.get_last_error()
            _WIN32.kernel32.GlobalFree(hglobal)
            raise ctypes.WinError(err)
        if not _WIN32.user32.SetClipboardData(CF_UNICODETEXT, hglobal):
            err = ctypes.get_last_error()
            _WIN32.kernel32.GlobalFree(hglobal)
            raise ctypes.WinError(err)
        # Ownership of hglobal transferred to the clipboard on success.
    finally:
        _WIN32.user32.CloseClipboard()


def get_win32_clipboard_text() -> str | None:
    """Read UTF-16LE Unicode text from the Windows clipboard via Win32 ctypes."""
    _WIN32.ensure()
    _open_clipboard_with_retry()
    try:
        if not _WIN32.user32.IsClipboardFormatAvailable(CF_UNICODETEXT):
            return None
        handle = _WIN32.user32.GetClipboardData(CF_UNICODETEXT)
        if not handle:
            return None
        ptr = _WIN32.kernel32.GlobalLock(handle)
        if not ptr:
            return None
        try:
            byte_len = _WIN32.kernel32.GlobalSize(handle)
            if byte_len <= 0:
                return ""
            raw = ctypes.string_at(ptr, byte_len)
            return raw.decode("utf-16-le", errors="replace").split("\0", 1)[0]
        finally:
            _WIN32.kernel32.GlobalUnlock(handle)
    finally:
        _WIN32.user32.CloseClipboard()


def is_vk_down(vk: int) -> bool:
    """Return True if the virtual key is currently pressed (MSB 0x8000)."""
    _WIN32.ensure()
    return (_WIN32.user32.GetAsyncKeyState(int(vk)) & 0x8000) != 0


def send_vk_event(vk: int, key_up: bool = False) -> bool:
    """Synthesize a single keyboard event via Win32 SendInput."""
    _WIN32.ensure()
    scan = int(_WIN32.user32.MapVirtualKeyW(int(vk), 0)) & 0xFFFF
    flags = KEYEVENTF_EXTENDEDKEY if int(vk) in EXTENDED_VKS else 0
    if key_up:
        flags |= KEYEVENTF_KEYUP
    inp = INPUT()
    inp.type = INPUT_KEYBOARD
    inp.DUMMYUNIONNAME.ki = KEYBDINPUT(
        wVk=int(vk) & 0xFFFF,
        wScan=scan,
        dwFlags=flags,
        time=0,
        dwExtraInfo=0,
    )
    sent = _WIN32.user32.SendInput(1, ctypes.byref(inp), ctypes.sizeof(INPUT))
    return sent == 1


def press_hotkey(vks: list[int], gap_s: float = 0.020) -> bool:
    """Press all virtual keys in order."""
    ok = True
    for idx, vk in enumerate(vks):
        if idx > 0:
            time.sleep(gap_s)
        ok = send_vk_event(vk, key_up=False) and ok
    return ok


def release_hotkey(vks: list[int], gap_s: float = 0.020) -> bool:
    """Release all virtual keys in reverse order."""
    ok = True
    for idx, vk in enumerate(reversed(vks)):
        if idx > 0:
            time.sleep(gap_s)
        ok = send_vk_event(vk, key_up=True) and ok
    return ok


def bring_window_to_front(tk_hwnd: int) -> bool:
    """Bring the top-level Tkinter window to the Windows foreground."""
    _WIN32.ensure()
    root_hwnd = _WIN32.user32.GetAncestor(wintypes.HWND(tk_hwnd), GA_ROOT)
    target = root_hwnd or wintypes.HWND(tk_hwnd)
    return bool(_WIN32.user32.SetForegroundWindow(target))


def list_audio_devices() -> dict[str, list[tuple[int, str]]]:
    """Enumerate Windows winmm waveOut and waveIn devices."""
    _WIN32.ensure()
    out_devs: list[tuple[int, str]] = []
    for idx in range(int(_WIN32.winmm.waveOutGetNumDevs())):
        caps = WAVEOUTCAPSW()
        if _WIN32.winmm.waveOutGetDevCapsW(idx, ctypes.byref(caps), ctypes.sizeof(caps)) == 0:
            out_devs.append((idx, str(caps.szPname).strip()))

    in_devs: list[tuple[int, str]] = []
    for idx in range(int(_WIN32.winmm.waveInGetNumDevs())):
        caps = WAVEINCAPSW()
        if _WIN32.winmm.waveInGetDevCapsW(idx, ctypes.byref(caps), ctypes.sizeof(caps)) == 0:
            in_devs.append((idx, str(caps.szPname).strip()))
    return {"out": out_devs, "in": in_devs}


def resolve_audio_device(devices: list[tuple[int, str]], spec: str | int | None) -> tuple[int, str]:
    """Resolve an integer device index or case-insensitive name substring (None -> WAVE_MAPPER)."""
    if spec is None or str(spec).strip() == "":
        return WAVE_MAPPER, "Default (WAVE_MAPPER)"
    s = str(spec).strip()
    if s.isdigit():
        wanted = int(s)
        for dev_id, name in devices:
            if dev_id == wanted:
                return dev_id, name
        raise ValueError(f"Audio device index {wanted} not found")
    s_lower = s.lower()
    for dev_id, name in devices:
        if name.lower() == s_lower:
            return dev_id, name
    for dev_id, name in devices:
        if s_lower in name.lower():
            return dev_id, name
    raise ValueError(f"Audio device matching {spec!r} not found")


def _play_pcm_to_device(
    pcm_bytes: bytes,
    channels: int,
    sample_rate: int,
    sample_width: int,
    out_device_id: int,
) -> float:
    _WIN32.ensure()
    if not pcm_bytes:
        return 0.0
    bits = sample_width * 8
    block_align = channels * sample_width
    wfx = WAVEFORMATEX(
        wFormatTag=WAVE_FORMAT_PCM,
        nChannels=channels,
        nSamplesPerSec=sample_rate,
        nAvgBytesPerSec=sample_rate * block_align,
        nBlockAlign=block_align,
        wBitsPerSample=bits,
        cbSize=0,
    )
    duration_s = len(pcm_bytes) / max(1, sample_rate * block_align)
    h_out = ctypes.c_void_p()
    rc = _WIN32.winmm.waveOutOpen(
        ctypes.byref(h_out),
        out_device_id,
        ctypes.byref(wfx),
        0,
        0,
        0,
    )
    if rc != 0:
        raise RuntimeError(f"waveOutOpen failed with MMSYSERR {rc}")

    buf = ctypes.create_string_buffer(pcm_bytes)
    hdr = WAVEHDR()
    hdr.lpData = ctypes.cast(buf, ctypes.c_void_p).value
    hdr.dwBufferLength = len(pcm_bytes)
    hdr.dwFlags = 0
    hdr.dwLoops = 0
    prepared = False
    try:
        rc = _WIN32.winmm.waveOutPrepareHeader(h_out, ctypes.byref(hdr), ctypes.sizeof(hdr))
        if rc != 0:
            raise RuntimeError(f"waveOutPrepareHeader failed with MMSYSERR {rc}")
        prepared = True
        rc = _WIN32.winmm.waveOutWrite(h_out, ctypes.byref(hdr), ctypes.sizeof(hdr))
        if rc != 0:
            raise RuntimeError(f"waveOutWrite failed with MMSYSERR {rc}")

        deadline = time.perf_counter() + duration_s + 5.0
        while not (hdr.dwFlags & WHDR_DONE):
            if time.perf_counter() > deadline:
                _WIN32.winmm.waveOutReset(h_out)
                raise TimeoutError("Timed out waiting for waveOut playback completion")
            time.sleep(0.005)
    finally:
        if prepared:
            _WIN32.winmm.waveOutUnprepareHeader(h_out, ctypes.byref(hdr), ctypes.sizeof(hdr))
        _WIN32.winmm.waveOutClose(h_out)
    return duration_s


def play_wav_to_device(wav_path: Path, out_device: str | int | None = None) -> float:
    """Play a PCM .wav file directly to a winmm output device without SMTC registration."""
    devs = list_audio_devices()
    dev_id, _ = resolve_audio_device(devs["out"], out_device)
    with wave.open(str(wav_path), "rb") as wf:
        if wf.getcomptype() != "NONE":
            raise ValueError(f"Unsupported compressed WAV format: {wf.getcomptype()}")
        channels = wf.getnchannels()
        sample_rate = wf.getframerate()
        sample_width = wf.getsampwidth()
        pcm_bytes = wf.readframes(wf.getnframes())
    return _play_pcm_to_device(pcm_bytes, channels, sample_rate, sample_width, dev_id)


def probe_audio_loopback(
    out_device: str | int | None,
    in_device: str | int | None,
    duration_s: float = 1.0,
) -> dict[str, object]:
    """Play a 440 Hz tone to out_device while recording from in_device to test loopback."""
    _WIN32.ensure()
    devs = list_audio_devices()
    out_id, out_name = resolve_audio_device(devs["out"], out_device)
    in_id, in_name = resolve_audio_device(devs["in"], in_device)

    sample_rate = 16000
    n_play = int(sample_rate * duration_s)
    play_samples = [
        int(round(0.35 * 32767.0 * math.sin(2.0 * math.pi * 440.0 * i / sample_rate)))
        for i in range(n_play)
    ]
    play_pcm = struct.pack(f"<{n_play}h", *play_samples)

    rec_duration = duration_s + 0.4
    n_rec = int(sample_rate * rec_duration)
    rec_bytes = n_rec * 2
    rec_buf = ctypes.create_string_buffer(rec_bytes)
    wfx = WAVEFORMATEX(
        wFormatTag=WAVE_FORMAT_PCM,
        nChannels=1,
        nSamplesPerSec=sample_rate,
        nAvgBytesPerSec=sample_rate * 2,
        nBlockAlign=2,
        wBitsPerSample=16,
        cbSize=0,
    )
    h_in = ctypes.c_void_p()
    rc = _WIN32.winmm.waveInOpen(ctypes.byref(h_in), in_id, ctypes.byref(wfx), 0, 0, 0)
    if rc != 0:
        raise RuntimeError(f"waveInOpen failed with MMSYSERR {rc}")

    hdr = WAVEHDR()
    hdr.lpData = ctypes.cast(rec_buf, ctypes.c_void_p).value
    hdr.dwBufferLength = rec_bytes
    hdr.dwFlags = 0
    prepared = False
    play_error: list[str] = []

    def _player() -> None:
        try:
            time.sleep(0.15)
            _play_pcm_to_device(play_pcm, 1, sample_rate, 2, out_id)
        except Exception as exc:
            play_error.append(str(exc))

    try:
        rc = _WIN32.winmm.waveInPrepareHeader(h_in, ctypes.byref(hdr), ctypes.sizeof(hdr))
        if rc != 0:
            raise RuntimeError(f"waveInPrepareHeader failed with MMSYSERR {rc}")
        prepared = True
        rc = _WIN32.winmm.waveInAddBuffer(h_in, ctypes.byref(hdr), ctypes.sizeof(hdr))
        if rc != 0:
            raise RuntimeError(f"waveInAddBuffer failed with MMSYSERR {rc}")
        rc = _WIN32.winmm.waveInStart(h_in)
        if rc != 0:
            raise RuntimeError(f"waveInStart failed with MMSYSERR {rc}")

        thread = threading.Thread(target=_player, daemon=True)
        thread.start()

        deadline = time.perf_counter() + rec_duration + 2.0
        while not (hdr.dwFlags & WHDR_DONE):
            if time.perf_counter() > deadline:
                _WIN32.winmm.waveInReset(h_in)
                raise TimeoutError("Timed out waiting for waveIn probe completion")
            time.sleep(0.01)
        thread.join(timeout=2.0)
        _WIN32.winmm.waveInStop(h_in)
    finally:
        if prepared:
            _WIN32.winmm.waveInUnprepareHeader(h_in, ctypes.byref(hdr), ctypes.sizeof(hdr))
        _WIN32.winmm.waveInClose(h_in)

    if play_error:
        raise RuntimeError(f"Playback failed during probe: {play_error[0]}")

    recorded_len = int(hdr.dwBytesRecorded) or rec_bytes
    n_got = recorded_len // 2
    samples = struct.unpack_from(f"<{n_got}h", rec_buf.raw, 0) if n_got > 0 else ()
    if not samples:
        peak = 0.0
        rms = 0.0
    else:
        peak = max(abs(s) for s in samples) / 32768.0
        rms = math.sqrt(sum((s / 32768.0) ** 2 for s in samples) / len(samples))

    return {
        "out_device_id": out_id,
        "out_device_name": out_name,
        "in_device_id": in_id,
        "in_device_name": in_name,
        "peak": round(peak, 4),
        "rms": round(rms, 4),
        "ok": rms >= 0.01,
    }


TTS_PHONETIC_ALIASES: list[tuple[str, str]] = [
    ("Cargo.toml", "cargo dot tommel"),
    ("Draftr", "drafter"),
    ("RTX 4060", "R T X forty sixty"),
    ("SteelSeries GG", "Steel Series G G"),
    ("kubectl", "cube control"),
    ("localhost:8080", "localhost eighty eighty"),
]


def build_tts_ssml(text: str) -> str:
    """Wrap spoken text in SAPI SSML with safe XML escaping and phonetic aliases."""
    escaped = html.escape(text or "", quote=False)
    for term, alias in TTS_PHONETIC_ALIASES:
        escaped_term = html.escape(term, quote=False)
        escaped_alias = html.escape(alias, quote=True)
        escaped = escaped.replace(escaped_term, f'<sub alias="{escaped_alias}">{escaped_term}</sub>')
    return f'<speak version="1.0" xml:lang="en-US">{escaped}</speak>'


def synthesize_audio_clips(
    prompts_doc: dict,
    out_dir: Path = DEFAULT_AUDIO_DIR,
) -> list[dict[str, object]]:
    """Synthesize warmup and prompt .wav clips using built-in Windows System.Speech (+ ffmpeg if found)."""
    if sys.platform != "win32":
        raise RuntimeError("Windows SAPI TTS synthesis requires Windows")

    items: list[dict] = []
    warmup = prompts_doc.get("warmup")
    if isinstance(warmup, dict) and warmup.get("id"):
        items.append(warmup)
    for p in prompts_doc.get("prompts", []):
        if isinstance(p, dict) and p.get("id"):
            items.append(p)
    if not items:
        raise ValueError("No prompts found to synthesize")

    out_dir.mkdir(parents=True, exist_ok=True)
    ffmpeg_bin = shutil.which("ffmpeg")
    summaries: list[dict[str, object]] = []

    with tempfile.TemporaryDirectory(prefix="draftr-tts-") as tmp_dir:
        tmp_path = Path(tmp_dir)
        manifest: list[dict[str, str]] = []
        for item in items:
            pid = str(item["id"])
            ssml_file = tmp_path / f"{pid}.xml"
            raw_wav = tmp_path / f"{pid}_raw.wav"
            ssml_file.write_text(build_tts_ssml(str(item.get("spoken_script", ""))), encoding="utf-8")
            manifest.append({"ssml": str(ssml_file), "wav": str(raw_wav)})

        manifest_path = tmp_path / "manifest.json"
        manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
        ps_script = tmp_path / "synth.ps1"
        ps_script.write_text(
            "param([string]$ManifestPath)\n"
            "$ErrorActionPreference = 'Stop'\n"
            "$voice = New-Object -ComObject SAPI.SpVoice\n"
            "$voice.Rate = 0\n"
            "$items = Get-Content -LiteralPath $ManifestPath -Raw | ConvertFrom-Json\n"
            "foreach ($item in $items) {\n"
            "  $ssml = Get-Content -LiteralPath $item.ssml -Raw -Encoding UTF8\n"
            "  $stream = New-Object -ComObject SAPI.SpFileStream\n"
            # Without ffmpeg to convert it, ask Windows for 16 kHz mono PCM16.
            + ("" if ffmpeg_bin else "  $stream.Format.Type = 18\n")
            +
            "  $stream.Open($item.wav, 3)\n"
            "  $voice.AudioOutputStream = $stream\n"
            "  $voice.Speak($ssml, 8) | Out-Null\n"
            "  $stream.Close()\n"
            "}\n",
            encoding="utf-8",
        )
        proc = subprocess.run(
            ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(ps_script), str(manifest_path)],
            capture_output=True,
            text=True,
            timeout=120,
        )
        if proc.returncode != 0:
            raise RuntimeError(f"SAPI synthesis failed: {(proc.stderr or proc.stdout).strip()}")

        for item, entry in zip(items, manifest):
            pid = str(item["id"])
            raw_wav = Path(entry["wav"])
            final_wav = out_dir / f"{pid}.wav"
            if ffmpeg_bin:
                cmd_norm = [
                    ffmpeg_bin, "-y", "-hide_banner", "-loglevel", "error",
                    "-i", str(raw_wav),
                    "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le",
                    "-af", "loudnorm=I=-16:TP=-1.5:LRA=11",
                    str(final_wav),
                ]
                proc = subprocess.run(cmd_norm, capture_output=True, text=True, timeout=30)
                if proc.returncode != 0:
                    subprocess.run(
                        [
                            ffmpeg_bin, "-y", "-hide_banner", "-loglevel", "error",
                            "-i", str(raw_wav),
                            "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le",
                            str(final_wav),
                        ],
                        check=True,
                        capture_output=True,
                        text=True,
                        timeout=30,
                    )
            else:
                shutil.copy2(raw_wav, final_wav)

            with wave.open(str(final_wav), "rb") as wf:
                frames = wf.getnframes()
                rate = wf.getframerate()
                duration_s = frames / max(1, rate)
                if duration_s <= 0.5:
                    raise ValueError(f"Synthesized clip {final_wav} is too short ({duration_s:.2f}s)")
            summaries.append(
                {
                    "id": pid,
                    "path": str(final_wav),
                    "duration_s": round(duration_s, 2),
                    "size_kb": round(final_wav.stat().st_size / 1024.0, 1),
                    "sample_rate": rate,
                }
            )
    return summaries


def _enumerate_processes() -> list[tuple[int, int, str]]:
    _WIN32.ensure()
    invalid_handle = ctypes.c_void_p(-1).value
    snap = _WIN32.kernel32.CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
    if not snap or snap == invalid_handle:
        raise ctypes.WinError(ctypes.get_last_error())

    entries: list[tuple[int, int, str]] = []
    try:
        entry = PROCESSENTRY32W()
        entry.dwSize = ctypes.sizeof(PROCESSENTRY32W)
        ok = _WIN32.kernel32.Process32FirstW(snap, ctypes.byref(entry))
        while ok:
            entries.append((int(entry.th32ProcessID), int(entry.th32ParentProcessID), str(entry.szExeFile)))
            ok = _WIN32.kernel32.Process32NextW(snap, ctypes.byref(entry))
    finally:
        _WIN32.kernel32.CloseHandle(snap)
    return entries


def find_app_pids(app_id: str) -> list[int]:
    """Find PIDs for the given benchmark app, including descendant PIDs for process trees."""
    entries = _enumerate_processes()
    if app_id == "draftr_raw_local":
        targets = DRAFTR_PROCESS_NAMES
    elif app_id == "wispr_flow":
        targets = WISPR_PROCESS_NAMES
    elif app_id == "superwhisper" or app_id.startswith("superwhisper_"):
        targets = SUPERWHISPER_PROCESS_NAMES
    else:
        return []

    children_by_ppid: dict[int, list[int]] = {}
    roots: list[int] = []
    for pid, ppid, exe_name in entries:
        if pid == 0:
            continue
        children_by_ppid.setdefault(ppid, []).append(pid)
        if exe_name.lower() in targets:
            roots.append(pid)

    seen: set[int] = set()
    ordered: list[int] = []
    queue = list(roots)
    while queue:
        pid = queue.pop(0)
        if pid in seen:
            continue
        seen.add(pid)
        ordered.append(pid)
        for child_pid in children_by_ppid.get(pid, []):
            if child_pid not in seen:
                queue.append(child_pid)
    return ordered


def sample_pids_private_ram_mb(pids: list[int]) -> float:
    """Sum PROCESS_MEMORY_COUNTERS_EX.PrivateUsage across unique PIDs in MiB."""
    _WIN32.ensure()
    total_bytes = 0
    for pid in dict.fromkeys(int(p) for p in pids if int(p) > 0):
        handle = _WIN32.kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
        if not handle:
            continue
        try:
            pmc = PROCESS_MEMORY_COUNTERS_EX()
            pmc.cb = ctypes.sizeof(PROCESS_MEMORY_COUNTERS_EX)
            if _WIN32.psapi.GetProcessMemoryInfo(handle, ctypes.byref(pmc), pmc.cb):
                total_bytes += int(pmc.PrivateUsage)
        finally:
            _WIN32.kernel32.CloseHandle(handle)
    return round(total_bytes / (1024.0 * 1024.0), 2)


def sample_app_private_ram_mb(app_id: str) -> float | None:
    """Sample total private commit RAM (MiB) for the target app process tree."""
    pids = find_app_pids(app_id)
    if not pids:
        return None
    return sample_pids_private_ram_mb(pids)


def default_draftr_settings_path() -> Path:
    appdata = os.environ.get("APPDATA")
    if appdata:
        return Path(appdata) / "Draftr" / "settings.json"
    return Path.home() / "AppData" / "Roaming" / "Draftr" / "settings.json"


def read_draftr_settings_snapshot(settings_path: Path | None = None) -> dict[str, object]:
    """Read %APPDATA%\\Draftr\\settings.json read-only without mutating anything."""
    path = settings_path or default_draftr_settings_path()
    try:
        if not path.is_file():
            return {"present": False, "path": str(path), "error": "settings.json not found"}
        raw = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        return {"present": False, "path": str(path), "error": str(exc)}

    vocab_raw = str(raw.get("vocab", "") or "")
    vocab_count = len([w.strip() for w in re.split(r"[,;\n]", vocab_raw) if w.strip()])
    snippets = raw.get("snippets")
    snippets_count = len(snippets) if isinstance(snippets, list) else 0

    return {
        "present": True,
        "path": str(path),
        "cleanup": raw.get("cleanup"),
        "live_preview": raw.get("live_preview"),
        "restore_clipboard": raw.get("restore_clipboard"),
        "quiet_mode": raw.get("quiet_mode"),
        "sounds": raw.get("sounds"),
        "destination": raw.get("destination"),
        "microphone": raw.get("microphone"),
        "auto_pause_media": raw.get("auto_pause_media"),
        "vocab_count": vocab_count,
        "snippets_count": snippets_count,
    }


def normalize_text(text: str) -> str:
    """Normalize text for WER and normalized jargon/phrase comparison."""
    s = (text or "").strip().lower()
    s = s.replace("\u2019", "'").replace("\u2018", "'").replace("\u201c", '"').replace("\u201d", '"')
    for pattern, replacement in CONTRACTIONS:
        s = pattern.sub(replacement, s)
    s = re.sub(r"[-–—_/\\.,:;!?\"'()\[\]{}]+", " ", s)
    s = re.sub(r"[^\w\s]", " ", s)
    return re.sub(r"\s+", " ", s).strip()


def _levenshtein_words(ref_words: list[str], hyp_words: list[str]) -> int:
    if not ref_words:
        return len(hyp_words)
    if not hyp_words:
        return len(ref_words)
    prev = list(range(len(hyp_words) + 1))
    for i, rw in enumerate(ref_words, start=1):
        curr = [i]
        for j, hw in enumerate(hyp_words, start=1):
            cost = 0 if rw == hw else 1
            curr.append(min(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + cost))
        prev = curr
    return prev[-1]


def word_edit_counts(ref: str, hyp: str) -> tuple[int, int]:
    """Return (word_edit_distance, ref_word_count) after normalization."""
    ref_words = normalize_text(ref).split()
    hyp_words = normalize_text(hyp).split()
    return _levenshtein_words(ref_words, hyp_words), len(ref_words)


def word_error_rate(ref: str, hyp: str) -> float:
    """Standard Levenshtein word error rate: edits / len(ref_words)."""
    edits, ref_len = word_edit_counts(ref, hyp)
    if ref_len == 0:
        return 0.0 if edits == 0 else 1.0
    return edits / ref_len


def score_jargon(text: str, terms: list[str]) -> dict[str, object]:
    """Score exact (case-sensitive) and normalized (case-insensitive) jargon term hits."""
    raw = text or ""
    norm_text = normalize_text(raw)
    exact_matched: list[str] = []
    exact_missed: list[str] = []
    normalized_matched: list[str] = []
    normalized_missed: list[str] = []

    for term in terms:
        exact_pat = re.compile(r"(?<![A-Za-z0-9_])" + re.escape(term) + r"(?![A-Za-z0-9_])")
        if exact_pat.search(raw):
            exact_matched.append(term)
        else:
            exact_missed.append(term)

        norm_term = normalize_text(term)
        if norm_term and re.search(r"(?<!\w)" + re.escape(norm_term) + r"(?!\w)", norm_text):
            normalized_matched.append(term)
        else:
            normalized_missed.append(term)

    return {
        "total": len(terms),
        "exact_hits": len(exact_matched),
        "normalized_hits": len(normalized_matched),
        "exact_matched": exact_matched,
        "exact_missed": exact_missed,
        "normalized_matched": normalized_matched,
        "normalized_missed": normalized_missed,
    }


def score_messy_speech(
    text: str,
    fillers: list[str],
    self_correction: dict[str, str] | None,
) -> dict[str, object]:
    """Count remaining filler words and check whether self-correction replaced old with new."""
    raw_lower = (text or "").lower().replace("\u2019", "'")
    remaining_fillers: list[str] = []
    for filler in fillers:
        f_clean = filler.strip().lower()
        if not f_clean:
            continue
        matches = re.findall(r"\b" + re.escape(f_clean) + r"\b", raw_lower)
        remaining_fillers.extend(matches)

    norm_text = normalize_text(text or "")
    old_present = False
    new_present = False
    applied: bool | None = None
    if isinstance(self_correction, dict):
        old_norm = normalize_text(str(self_correction.get("old_phrase", "")))
        new_norm = normalize_text(str(self_correction.get("new_phrase", "")))
        old_present = bool(old_norm and re.search(r"(?<!\w)" + re.escape(old_norm) + r"(?!\w)", norm_text))
        new_present = bool(new_norm and re.search(r"(?<!\w)" + re.escape(new_norm) + r"(?!\w)", norm_text))
        applied = (not old_present) and new_present

    return {
        "remaining_fillers_count": len(remaining_fillers),
        "remaining_fillers": remaining_fillers,
        "old_phrase_present": old_present,
        "new_phrase_present": new_present,
        "self_correction_applied": applied,
    }


def load_prompts_doc(path: Path = DEFAULT_PROMPTS_PATH) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def _prompt_catalog(prompts_doc: dict) -> dict[str, dict]:
    catalog: dict[str, dict] = {}
    warmup = prompts_doc.get("warmup")
    if isinstance(warmup, dict) and warmup.get("id"):
        catalog[warmup["id"]] = warmup
    for p in prompts_doc.get("prompts", []):
        if isinstance(p, dict) and p.get("id"):
            catalog[p["id"]] = p
    return catalog


def build_trial_schedule(prompts_doc: dict) -> list[dict[str, object]]:
    """Build counterbalanced trial queue across all rounds (with Round 1 warmup per app)."""
    metadata = prompts_doc.get("metadata", {})
    round_order = metadata.get("round_order")
    if not round_order:
        apps = metadata.get("apps", ["draftr_raw_local", "wispr_flow"])
        rounds = int(metadata.get("rounds", 3))
        round_order = [{"round": r, "apps": apps} for r in range(1, rounds + 1)]

    warmup = prompts_doc.get("warmup")
    prompts = prompts_doc.get("prompts", [])
    seen_warmup_apps: set[str] = set()
    schedule: list[dict[str, object]] = []

    for round_entry in round_order:
        round_num = int(round_entry["round"])
        for app_id in round_entry["apps"]:
            if isinstance(warmup, dict) and app_id not in seen_warmup_apps:
                seen_warmup_apps.add(app_id)
                schedule.append({"round": round_num, "app_id": app_id, "prompt": warmup})
            for prompt in prompts:
                schedule.append({"round": round_num, "app_id": app_id, "prompt": prompt})
    return schedule


def _safe_median(values: list[float]) -> float | None:
    return float(statistics.median(values)) if values else None


def _safe_mean(values: list[float]) -> float | None:
    return float(statistics.mean(values)) if values else None


def summarize_runs(results: dict, prompts_doc: dict) -> dict[str, object]:
    """Aggregate per-app and per-prompt benchmark results cleanly."""
    metadata = prompts_doc.get("metadata", {})
    apps: list[str] = list(metadata.get("apps") or ["draftr_raw_local", "wispr_flow"])
    for entry in results.get("trials", []):
        if isinstance(entry, dict) and entry.get("status") != "operator_redo":
            aid = entry.get("app_id")
            if isinstance(aid, str) and aid and aid not in apps:
                apps.append(aid)
    for snap in results.get("ram_snapshots", []):
        if isinstance(snap, dict):
            aid = snap.get("app_id")
            if isinstance(aid, str) and aid and aid not in apps:
                apps.append(aid)
    catalog = _prompt_catalog(prompts_doc)
    ordered_prompt_ids: list[str] = []
    if isinstance(prompts_doc.get("warmup"), dict) and prompts_doc["warmup"].get("id"):
        ordered_prompt_ids.append(prompts_doc["warmup"]["id"])
    for p in prompts_doc.get("prompts", []):
        if p.get("id") and p["id"] not in ordered_prompt_ids:
            ordered_prompt_ids.append(p["id"])

    trials = [
        t for t in results.get("trials", [])
        if isinstance(t, dict) and t.get("status") != "operator_redo"
    ]

    per_app: dict[str, dict[str, object]] = {}
    for app_id in apps:
        app_trials = [t for t in trials if t.get("app_id") == app_id]
        per_prompt: dict[str, dict[str, object]] = {}
        wer_edits_total = 0
        wer_ref_total = 0
        wer_raw_edits_total = 0
        wer_raw_ref_total = 0
        attempted_non_warmup = 0
        delivered_non_warmup = 0
        canary_checked_non_warmup = 0
        canary_passed_non_warmup = 0
        all_latencies: list[float] = []
        jargon_exact_hits = 0
        jargon_norm_hits = 0
        jargon_total_possible = 0
        messy_fillers_total = 0
        messy_trials = 0
        messy_sc_success = 0
        messy_sc_total = 0

        for pid in ordered_prompt_ids:
            prompt_def = catalog.get(pid, {})
            include_in_wer = bool(prompt_def.get("include_in_wer", False))
            is_warmup = pid == metadata.get("warmup_prompt_id", "warmup") or (
                prompts_doc.get("warmup", {}).get("id") == pid
            )
            p_trials = [t for t in app_trials if t.get("prompt_id") == pid]
            attempted = len(p_trials)
            delivered_list = [
                t for t in p_trials
                if t.get("status") == "completed" and str(t.get("text", "")).strip() != ""
            ]
            delivered = len(delivered_list)

            latencies = [
                float(t["release_to_text_ms"])
                for t in delivered_list
                if t.get("release_to_text_ms") is not None
            ]
            typing_spans = [
                float(t["typing_span_ms"])
                for t in delivered_list
                if t.get("typing_span_ms") is not None
            ]
            hold_durations = [
                float(t["hold_duration_s"])
                for t in p_trials
                if t.get("hold_duration_s") is not None
            ]
            canary_vals = [
                t["clipboard_canary_ok"]
                for t in p_trials
                if t.get("clipboard_canary_ok") is not None
            ]
            canary_checked = len(canary_vals)
            canary_passed = sum(1 for v in canary_vals if bool(v))

            clean_ref = str(prompt_def.get("clean_reference") or prompt_def.get("raw_reference") or "")
            raw_ref = str(prompt_def.get("raw_reference") or clean_ref)
            p_wer_vals: list[float] = []
            p_edits = 0
            p_ref_words = 0

            for t in delivered_list:
                hyp = str(t.get("text", ""))
                e_clean, r_clean = word_edit_counts(clean_ref, hyp)
                e_raw, r_raw = word_edit_counts(raw_ref, hyp)
                if r_clean > 0:
                    p_wer_vals.append(e_clean / r_clean)
                p_edits += e_clean
                p_ref_words += r_clean
                if include_in_wer:
                    wer_edits_total += e_clean
                    wer_ref_total += r_clean
                    wer_raw_edits_total += e_raw
                    wer_raw_ref_total += r_raw

                jargon_terms = list(prompt_def.get("jargon_terms") or [])
                if jargon_terms:
                    j_score = score_jargon(hyp, jargon_terms)
                    jargon_exact_hits += int(j_score["exact_hits"])
                    jargon_norm_hits += int(j_score["normalized_hits"])
                    jargon_total_possible += int(j_score["total"])

                fillers = list(prompt_def.get("fillers") or [])
                self_corr = prompt_def.get("self_correction")
                if fillers or self_corr is not None:
                    m_score = score_messy_speech(hyp, fillers, self_corr)
                    messy_trials += 1
                    messy_fillers_total += int(m_score["remaining_fillers_count"])
                    if m_score["self_correction_applied"] is not None:
                        messy_sc_total += 1
                        if m_score["self_correction_applied"]:
                            messy_sc_success += 1

            if not is_warmup:
                attempted_non_warmup += attempted
                delivered_non_warmup += delivered
                canary_checked_non_warmup += canary_checked
                canary_passed_non_warmup += canary_passed
                all_latencies.extend(latencies)

            per_prompt[pid] = {
                "prompt_id": pid,
                "title": prompt_def.get("title", pid),
                "include_in_wer": include_in_wer,
                "is_warmup": is_warmup,
                "attempted": attempted,
                "delivered": delivered,
                "delivery_rate": (delivered / attempted) if attempted else None,
                "canary_checked": canary_checked,
                "canary_passed": canary_passed,
                "canary_pass_rate": (canary_passed / canary_checked) if canary_checked else None,
                "latency_ms_values": latencies,
                "latency_median_ms": _safe_median(latencies),
                "latency_mean_ms": _safe_mean(latencies),
                "latency_min_ms": min(latencies) if latencies else None,
                "latency_max_ms": max(latencies) if latencies else None,
                "typing_span_ms_values": typing_spans,
                "typing_span_median_ms": _safe_median(typing_spans),
                "typing_span_max_ms": max(typing_spans) if typing_spans else None,
                "hold_duration_s_values": hold_durations,
                "hold_duration_median_s": _safe_median(hold_durations),
                "wer_median": _safe_median(p_wer_vals),
                "wer_aggregate": (p_edits / p_ref_words) if p_ref_words else None,
            }

        ram_entries = [
            r for r in results.get("ram_snapshots", [])
            if isinstance(r, dict) and r.get("app_id") == app_id and r.get("ram_mb") is not None
        ]
        idle_ram = [float(r["ram_mb"]) for r in ram_entries if r.get("phase") == "idle"]
        post_p5_ram = [float(r["ram_mb"]) for r in ram_entries if r.get("phase") == "post_prompt_5"]

        per_app[app_id] = {
            "app_id": app_id,
            "label": APP_LABELS.get(app_id, app_id),
            "attempted": attempted_non_warmup,
            "delivered": delivered_non_warmup,
            "delivery_rate": (delivered_non_warmup / attempted_non_warmup) if attempted_non_warmup else None,
            "canary_checked": canary_checked_non_warmup,
            "canary_passed": canary_passed_non_warmup,
            "canary_pass_rate": (
                (canary_passed_non_warmup / canary_checked_non_warmup)
                if canary_checked_non_warmup
                else None
            ),
            "aggregate_wer": (wer_edits_total / wer_ref_total) if wer_ref_total else None,
            "aggregate_wer_raw": (wer_raw_edits_total / wer_raw_ref_total) if wer_raw_ref_total else None,
            "wer_edits_total": wer_edits_total,
            "wer_ref_words_total": wer_ref_total,
            "latency_median_ms": _safe_median(all_latencies),
            "latency_mean_ms": _safe_mean(all_latencies),
            "latency_min_ms": min(all_latencies) if all_latencies else None,
            "latency_max_ms": max(all_latencies) if all_latencies else None,
            "jargon_exact_hits": jargon_exact_hits,
            "jargon_normalized_hits": jargon_norm_hits,
            "jargon_total_possible": jargon_total_possible,
            "messy_trials": messy_trials,
            "messy_fillers_total": messy_fillers_total,
            "messy_self_correction_successes": messy_sc_success,
            "messy_self_correction_total": messy_sc_total,
            "idle_ram_mb": _safe_median(idle_ram),
            "post_prompt5_ram_mb": _safe_median(post_p5_ram),
            "per_prompt": per_prompt,
        }

    hold_skew_warnings: list[dict[str, object]] = []
    if len(apps) >= 2:
        for pid in ordered_prompt_ids:
            prompt_def = catalog.get(pid, {})
            if pid == metadata.get("warmup_prompt_id", "warmup"):
                continue
            medians: dict[str, float] = {}
            for app_id in apps:
                med = per_app[app_id]["per_prompt"][pid]["hold_duration_median_s"]
                if med is not None:
                    medians[app_id] = float(med)
            if len(medians) >= 2:
                vals = list(medians.values())
                diff = max(vals) - min(vals)
                if diff > HOLD_SKEW_THRESHOLD_S:
                    hold_skew_warnings.append(
                        {
                            "prompt_id": pid,
                            "title": prompt_def.get("title", pid),
                            "medians_s": medians,
                            "diff_s": round(diff, 3),
                        }
                    )

    any_typing_span_gt_50 = any(
        (per_app[app_id]["per_prompt"][pid]["typing_span_max_ms"] or 0.0) > 50.0
        for app_id in apps
        for pid in ordered_prompt_ids
    )

    return {
        "apps": apps,
        "ordered_prompt_ids": ordered_prompt_ids,
        "per_app": per_app,
        "hold_skew_warnings": hold_skew_warnings,
        "any_typing_span_gt_50": any_typing_span_gt_50,
        "draftr_settings": results.get("draftr_settings"),
    }


def _fmt_pct(value: float | None) -> str:
    if value is None:
        return "N/A"
    return f"{value * 100:.1f}%"


def _fmt_latency(med: float | None, lo: float | None, hi: float | None) -> str:
    if med is None or lo is None or hi is None:
        return "N/A"
    return f"{med:.0f} ms ({lo:.0f}–{hi:.0f})"


def _fmt_ram(value: float | None) -> str:
    if value is None:
        return "N/A"
    return f"{value:.1f} MiB"


def _format_caveat_comparison(apps: list[str], run_meta: dict) -> str:
    if apps == ["draftr_raw_local", "wispr_flow"]:
        return "Draftr Raw Local (no LLM) vs Wispr Flow Free (cloud LLM)"
    descs: list[str] = []
    for aid in apps:
        if aid == "draftr_raw_local":
            descs.append("Draftr Raw Local (no LLM)")
        elif aid == "wispr_flow":
            descs.append("Wispr Flow Free (cloud LLM)")
        elif aid == "superwhisper":
            sw_mode = run_meta.get("superwhisper_mode")
            if sw_mode:
                descs.append(f"Superwhisper ({sw_mode})")
            else:
                descs.append(APP_LABELS.get(aid, "Superwhisper"))
        else:
            descs.append(APP_LABELS.get(aid, aid))
    return " vs ".join(descs)


def render_markdown_report(results: dict, prompts_doc: dict) -> str:
    """Render concise Markdown benchmark report from results and prompts."""
    summary = summarize_runs(results, prompts_doc)
    apps: list[str] = summary["apps"]
    per_app: dict = summary["per_app"]
    catalog = _prompt_catalog(prompts_doc)
    ordered_ids: list[str] = summary["ordered_prompt_ids"]
    any_typing = bool(summary["any_typing_span_gt_50"])
    run_meta = results.get("run_meta") or {}
    audio_source = str(run_meta.get("audio_source") or "phone_speaker")
    comp_desc = _format_caveat_comparison(apps, run_meta)

    lines: list[str] = []
    lines.append("# Dictation Benchmark Report")
    lines.append("")
    if audio_source == "synthesized_tts":
        out_dev = run_meta.get("out_device") or "default output"
        lines.append(
            f"> **Mode & Acoustic Caveat:** {comp_desc}; "
            f"synthesized TTS audio (Windows SAPI) routed via `{out_dev}`. "
            f"Differences reflect both speech/LLM pipeline choices (raw local transcription vs cloud LLM rewrite) "
            f"and synthesized speech timing."
        )
    else:
        lines.append(
            f"> **Mode & Acoustic Caveat:** {comp_desc}; "
            "phone speaker via SteelSeries mic. Differences reflect both speech/LLM pipeline choices "
            "(raw local transcription vs cloud LLM rewrite) and acoustic playback through a desk phone speaker."
        )
    lines.append("")

    # Draftr Settings Snapshot
    lines.append("## Draftr Settings Snapshot")
    lines.append("")
    ds = summary.get("draftr_settings") or {}
    if ds.get("present"):
        lines.append(
            f"- Source: `{ds.get('path')}`\n"
            f"- `cleanup`: `{ds.get('cleanup')}` | `live_preview`: `{ds.get('live_preview')}` | "
            f"`restore_clipboard`: `{ds.get('restore_clipboard')}` | `quiet_mode`: `{ds.get('quiet_mode')}`\n"
            f"- `sounds`: `{ds.get('sounds')}` | `destination`: `{ds.get('destination')}` | "
            f"`microphone`: `{ds.get('microphone')}` | `auto_pause_media`: `{ds.get('auto_pause_media')}`\n"
            f"- `vocab_count`: `{ds.get('vocab_count')}` | `snippets_count`: `{ds.get('snippets_count')}`"
        )
    else:
        lines.append(f"- Settings snapshot unavailable ({ds.get('error', 'not recorded')}).")
    lines.append("")

    # Executive Summary
    lines.append("## Executive Summary")
    lines.append("")
    lines.append(
        "_Aggregate WER includes only prompts with `include_in_wer == true` "
        "(excludes `warmup` and `03_messy_speech`). Latency is reported as median (min–max)._"
    )
    lines.append("")
    header = "| Metric | " + " | ".join(per_app[a]["label"] for a in apps) + " |"
    sep = "| --- | " + " | ".join("---" for _ in apps) + " |"
    lines.extend([header, sep])

    def add_row(label: str, fn) -> None:
        lines.append("| " + label + " | " + " | ".join(fn(per_app[a], a) for a in apps) + " |")

    add_row(
        "Aggregate WER (`include_in_wer` only)",
        lambda d, _: (
            f"{d['aggregate_wer'] * 100:.1f}% ({d['wer_edits_total']}/{d['wer_ref_words_total']} edits)"
            if d["aggregate_wer"] is not None
            else "N/A"
        ),
    )
    add_row(
        "Latency median (min–max)",
        lambda d, _: _fmt_latency(d["latency_median_ms"], d["latency_min_ms"], d["latency_max_ms"]),
    )
    add_row(
        "Delivery rate",
        lambda d, _: f"{_fmt_pct(d['delivery_rate'])} ({d['delivered']}/{d['attempted']})",
    )
    add_row(
        "Clipboard canary pass rate",
        lambda d, _: (
            f"{_fmt_pct(d['canary_pass_rate'])} ({d['canary_passed']}/{d['canary_checked']})"
            if d["canary_checked"]
            else "N/A"
        ),
    )
    add_row(
        "Tech jargon (exact / normalized)",
        lambda d, _: (
            f"{d['jargon_exact_hits']}/{d['jargon_total_possible']} exact · "
            f"{d['jargon_normalized_hits']}/{d['jargon_total_possible']} norm"
            if d["jargon_total_possible"]
            else "N/A"
        ),
    )
    add_row(
        "Messy speech (fillers left / self-correction)",
        lambda d, _: (
            f"{d['messy_fillers_total']} fillers · "
            f"{d['messy_self_correction_successes']}/{d['messy_self_correction_total']} corrected"
            if d["messy_trials"]
            else "N/A"
        ),
    )
    add_row(
        "Private Commit RAM (Idle -> Post-Prompt 5)",
        lambda d, _: f"{_fmt_ram(d['idle_ram_mb'])} -> {_fmt_ram(d['post_prompt5_ram_mb'])}",
    )
    add_row(
        "Offline / Cost",
        lambda _, aid: (
            f"{APP_OFFLINE_COST.get(aid, {}).get('offline', 'Unknown')} · "
            f"{APP_OFFLINE_COST.get(aid, {}).get('cost', 'Unknown')}"
        ),
    )
    lines.append("")

    # Hold-Duration Skew Warnings
    warnings = summary["hold_skew_warnings"]
    lines.append("## Hold-Duration Consistency")
    lines.append("")
    if warnings:
        for w in warnings:
            med_desc = ", ".join(f"{APP_LABELS.get(k, k)}: {v:.2f}s" for k, v in w["medians_s"].items())
            lines.append(
                f"- **Warning — Hold-duration skew > {HOLD_SKEW_THRESHOLD_S:.2f}s** on "
                f"`{w['prompt_id']}` ({w['title']}): diff `{w['diff_s']:.2f}s` ({med_desc})."
            )
    else:
        lines.append(
            f"- No hold-duration skew detected (all prompts within `<= {HOLD_SKEW_THRESHOLD_S:.2f}s` median delta)."
        )
    lines.append("")

    # Per-Prompt Breakdown
    lines.append("## Per-Prompt Results")
    lines.append("")
    cols = ["Prompt", "WER Included"]
    for a in apps:
        lbl = per_app[a]["label"]
        cols.extend(
            [
                f"{lbl} Latency",
                f"{lbl} Delivery",
                f"{lbl} Canary",
                f"{lbl} WER",
                f"{lbl} Hold (med)",
            ]
        )
        if any_typing:
            cols.append(f"{lbl} Typing Span")
    lines.append("| " + " | ".join(cols) + " |")
    lines.append("| " + " | ".join("---" for _ in cols) + " |")

    for pid in ordered_ids:
        pdef = catalog.get(pid, {})
        row_cells = [f"`{pid}`", "Yes" if pdef.get("include_in_wer") else "No"]
        for a in apps:
            pm = per_app[a]["per_prompt"][pid]
            wer_cell = (
                f"{pm['wer_aggregate'] * 100:.1f}%"
                if pm["include_in_wer"] and pm["wer_aggregate"] is not None
                else ("Excluded" if not pm["include_in_wer"] else "N/A")
            )
            hold_cell = f"{pm['hold_duration_median_s']:.2f}s" if pm["hold_duration_median_s"] is not None else "N/A"
            canary_cell = f"{pm['canary_passed']}/{pm['canary_checked']}" if pm["canary_checked"] else "N/A"
            row_cells.extend(
                [
                    _fmt_latency(pm["latency_median_ms"], pm["latency_min_ms"], pm["latency_max_ms"]),
                    f"{pm['delivered']}/{pm['attempted']}",
                    canary_cell,
                    wer_cell,
                    hold_cell,
                ]
            )
            if any_typing:
                ts_max = pm["typing_span_max_ms"]
                ts_med = pm["typing_span_median_ms"]
                if ts_max is not None and ts_max > 50.0 and ts_med is not None:
                    row_cells.append(f"{ts_med:.0f} ms (max {ts_max:.0f})")
                else:
                    row_cells.append("<= 50 ms")
        lines.append("| " + " | ".join(row_cells) + " |")
    lines.append("")

    # Normalizer Rules Documentation
    lines.append("## Text Normalizer Rules")
    lines.append("")
    lines.append(
        "WER and normalized jargon matching apply `normalize_text(text)` in this exact order:\n"
        "1. Trim leading/trailing whitespace and convert to lowercase.\n"
        "2. Normalize curly apostrophes/quotes (`\u2018`/`\u2019` -> `'`, `\u201c`/`\u201d` -> `\"`).\n"
        "3. Expand standard contractions (`can't` -> `cannot`, `won't` -> `will not`, `shan't` -> `shall not`, "
        "`let's` -> `let us`, `i'm` -> `i am`, `it's`/`that's`/`there's`/`here's`/`what's`/`who's`/"
        "`where's`/`when's`/`how's`/`he's`/`she's` -> `<stem> is`, plus `n't` -> `not`, `'ll` -> `will`, "
        "`'re` -> `are`, `'ve` -> `have`, `'d` -> `would`).\n"
        "4. Replace hyphens, dashes, underscores, and punctuation with spaces.\n"
        "5. Collapse consecutive whitespace to single spaces."
    )
    lines.append("")
    return "\n".join(lines)


def render_html_report(results: dict, prompts_doc: dict) -> str:
    """Render a self-contained dark-blueprint interactive HTML dashboard from results."""
    summary = summarize_runs(results, prompts_doc)
    apps: list[str] = summary["apps"]
    per_app: dict = summary["per_app"]
    catalog = _prompt_catalog(prompts_doc)
    ordered_ids: list[str] = summary["ordered_prompt_ids"]
    run_meta = results.get("run_meta") or {}
    audio_source = str(run_meta.get("audio_source") or "phone_speaker")
    out_dev = str(run_meta.get("out_device") or "default output")
    esc = lambda v: html.escape(str(v), quote=True)

    comp_desc = _format_caveat_comparison(apps, run_meta)
    if audio_source == "synthesized_tts":
        caveat_text = (
            f"{comp_desc}; "
            f"synthesized TTS audio (Windows SAPI) routed via {out_dev}."
        )
    else:
        caveat_text = (
            f"{comp_desc}; "
            "phone speaker via SteelSeries mic."
        )

    if apps == ["draftr_raw_local", "wispr_flow"]:
        page_title = "Draftr vs Wispr Flow — Benchmark Dashboard"
    else:
        short_names = []
        for aid in apps:
            if aid == "draftr_raw_local":
                short_names.append("Draftr")
            elif aid == "wispr_flow":
                short_names.append("Wispr Flow")
            elif aid == "superwhisper":
                short_names.append("Superwhisper")
            else:
                short_names.append(APP_LABELS.get(aid, aid))
        page_title = " vs ".join(short_names) + " — Benchmark Dashboard"

    app_colors = {
        "draftr_raw_local": "#52A5FF",
        "wispr_flow": "#F29E4C",
        "superwhisper": "#4FD1C5",
        "superwhisper_turbo_sl1": "#4FD1C5",
        "superwhisper_turbo_raw": "#34D399",
        "superwhisper_sv1_raw": "#38BDF8",
        "superwhisper_cohere_s1mini": "#A78BFA",
        "superwhisper_cloud_pro": "#F472B6",
    }
    palette_fallback = ["#52A5FF", "#F29E4C", "#4FD1C5", "#E879F9"]

    kpi_cards: list[str] = []
    for idx, aid in enumerate(apps):
        d = per_app[aid]
        color = app_colors.get(aid, palette_fallback[idx % len(palette_fallback)])
        wer_str = f"{d['aggregate_wer'] * 100:.1f}%" if d["aggregate_wer"] is not None else "N/A"
        lat_str = _fmt_latency(d["latency_median_ms"], d["latency_min_ms"], d["latency_max_ms"])
        deliv_str = f"{_fmt_pct(d['delivery_rate'])} ({d['delivered']}/{d['attempted']})"
        canary_str = (
            f"{_fmt_pct(d['canary_pass_rate'])} ({d['canary_passed']}/{d['canary_checked']})"
            if d["canary_checked"]
            else "N/A"
        )
        ram_str = f"{_fmt_ram(d['idle_ram_mb'])} -> {_fmt_ram(d['post_prompt5_ram_mb'])}"
        jargon_str = (
            f"{d['jargon_exact_hits']}/{d['jargon_total_possible']} exact · "
            f"{d['jargon_normalized_hits']}/{d['jargon_total_possible']} norm"
            if d["jargon_total_possible"]
            else "N/A"
        )
        messy_str = (
            f"{d['messy_fillers_total']} fillers · "
            f"{d['messy_self_correction_successes']}/{d['messy_self_correction_total']} corrected"
            if d["messy_trials"]
            else "N/A"
        )
        off_cost = APP_OFFLINE_COST.get(aid, {})
        kpi_cards.append(
            f"""
            <section class="card kpi-card" style="border-top: 3px solid {esc(color)};">
              <div class="kpi-head">
                <span class="dot" style="background:{esc(color)};"></span>
                <h2>{esc(d['label'])}</h2>
              </div>
              <div class="kpi-grid">
                <div class="stat"><div class="stat-label">Median Latency</div><div class="stat-val">{esc(lat_str)}</div></div>
                <div class="stat"><div class="stat-label">Aggregate WER</div><div class="stat-val">{esc(wer_str)}</div></div>
                <div class="stat"><div class="stat-label">Delivery Rate</div><div class="stat-val">{esc(deliv_str)}</div></div>
                <div class="stat"><div class="stat-label">Clipboard Canary</div><div class="stat-val">{esc(canary_str)}</div></div>
                <div class="stat"><div class="stat-label">Tech Jargon</div><div class="stat-val">{esc(jargon_str)}</div></div>
                <div class="stat"><div class="stat-label">Messy Speech</div><div class="stat-val">{esc(messy_str)}</div></div>
                <div class="stat"><div class="stat-label">Private RAM (Idle -&gt; P5)</div><div class="stat-val">{esc(ram_str)}</div></div>
                <div class="stat"><div class="stat-label">Offline / Cost</div><div class="stat-val">{esc(off_cost.get('offline', 'Unknown'))} · {esc(off_cost.get('cost', 'Unknown'))}</div></div>
              </div>
            </section>
            """
        )

    warmup_id = prompts_doc.get("metadata", {}).get("warmup_prompt_id", "warmup")
    chart_pids = [pid for pid in ordered_ids if pid != warmup_id]
    max_lat = 100.0
    for aid in apps:
        for pid in chart_pids:
            val = per_app[aid]["per_prompt"][pid]["latency_median_ms"]
            if val is not None and float(val) > max_lat:
                max_lat = float(val)

    bar_rows_svg: list[str] = []
    row_h = max(56, 16 + len(apps) * 20)
    svg_w = 780
    label_w = 190
    bar_area_w = 480
    svg_h = max(80, len(chart_pids) * row_h + 24)
    for r_idx, pid in enumerate(chart_pids):
        y_base = 16 + r_idx * row_h
        title = str(catalog.get(pid, {}).get("title", pid))
        bar_rows_svg.append(
            f'<text x="8" y="{y_base + 18}" fill="#D6E4F7" font-size="12" font-weight="600">{esc(title)}</text>'
            f'<text x="8" y="{y_base + 34}" fill="#8AA4C8" font-size="10">{esc(pid)}</text>'
        )
        for a_idx, aid in enumerate(apps):
            color = app_colors.get(aid, palette_fallback[a_idx % len(palette_fallback)])
            pm = per_app[aid]["per_prompt"][pid]
            med = pm["latency_median_ms"]
            bar_y = y_base + 6 + a_idx * 20
            if med is not None:
                w_px = max(4.0, (float(med) / max_lat) * bar_area_w)
                bar_rows_svg.append(
                    f'<rect x="{label_w}" y="{bar_y}" width="{w_px:.1f}" height="14" rx="3" fill="{esc(color)}"/>'
                    f'<text x="{label_w + w_px + 8:.1f}" y="{bar_y + 11}" fill="#E6EEF9" font-size="11">{med:.0f} ms</text>'
                )
            else:
                bar_rows_svg.append(
                    f'<text x="{label_w}" y="{bar_y + 11}" fill="#6F86A6" font-size="11">N/A</text>'
                )

    legend_html = "".join(
        f'<span class="legend-item"><span class="dot" style="background:{esc(app_colors.get(a, palette_fallback[i % len(palette_fallback)]))};"></span>{esc(per_app[a]["label"])}</span>'
        for i, a in enumerate(apps)
    )

    warnings = summary["hold_skew_warnings"]
    if warnings:
        skew_html = "<ul>" + "".join(
            f"<li><strong>Warning:</strong> Hold-duration skew &gt; {HOLD_SKEW_THRESHOLD_S:.2f}s on "
            f"<code>{esc(w['prompt_id'])}</code> ({esc(w['title'])}): diff <code>{w['diff_s']:.2f}s</code></li>"
            for w in warnings
        ) + "</ul>"
    else:
        skew_html = f"<p>No hold-duration skew detected (all prompts within &lt;= {HOLD_SKEW_THRESHOLD_S:.2f}s median delta).</p>"

    th_cells = ["<th>Prompt</th>", "<th>WER?</th>"]
    for aid in apps:
        lbl = esc(per_app[aid]["label"])
        th_cells.extend(
            [
                f"<th>{lbl} Latency</th>",
                f"<th>{lbl} Delivery</th>",
                f"<th>{lbl} Canary</th>",
                f"<th>{lbl} WER</th>",
                f"<th>{lbl} Hold (med)</th>",
            ]
        )

    tbody_rows: list[str] = []
    for pid in ordered_ids:
        pdef = catalog.get(pid, {})
        cells = [f"<td><code>{esc(pid)}</code></td>", f"<td>{'Yes' if pdef.get('include_in_wer') else 'No'}</td>"]
        for aid in apps:
            pm = per_app[aid]["per_prompt"][pid]
            wer_cell = (
                f"{pm['wer_aggregate'] * 100:.1f}%"
                if pm["include_in_wer"] and pm["wer_aggregate"] is not None
                else ("Excluded" if not pm["include_in_wer"] else "N/A")
            )
            hold_cell = f"{pm['hold_duration_median_s']:.2f}s" if pm["hold_duration_median_s"] is not None else "N/A"
            canary_cell = f"{pm['canary_passed']}/{pm['canary_checked']}" if pm["canary_checked"] else "N/A"
            deliv_str = f"{pm['delivered']}/{pm['attempted']}"
            cells.extend(
                [
                    f"<td>{esc(_fmt_latency(pm['latency_median_ms'], pm['latency_min_ms'], pm['latency_max_ms']))}</td>",
                    f"<td>{esc(deliv_str)}</td>",
                    f"<td>{esc(canary_cell)}</td>",
                    f"<td>{esc(wer_cell)}</td>",
                    f"<td>{esc(hold_cell)}</td>",
                ]
            )
        tbody_rows.append("<tr>" + "".join(cells) + "</tr>")

    transcript_rows: list[str] = []
    for t in results.get("trials", []):
        if not isinstance(t, dict) or t.get("status") == "operator_redo":
            continue
        lat_val = t.get("release_to_text_ms")
        transcript_rows.append(
            "<tr>"
            f"<td>R{esc(t.get('round'))}</td>"
            f"<td>{esc(APP_LABELS.get(str(t.get('app_id')), t.get('app_id')))}</td>"
            f"<td><code>{esc(t.get('prompt_id'))}</code></td>"
            f"<td>{esc(t.get('status'))}</td>"
            f"<td>{esc(lat_val if lat_val is not None else 'N/A')}</td>"
            f"<td>{esc(t.get('text', ''))}</td>"
            "</tr>"
        )

    ds = summary.get("draftr_settings") or {}
    if ds.get("present"):
        settings_html = (
            f"<code>cleanup={esc(ds.get('cleanup'))}</code> · "
            f"<code>live_preview={esc(ds.get('live_preview'))}</code> · "
            f"<code>restore_clipboard={esc(ds.get('restore_clipboard'))}</code> · "
            f"<code>quiet_mode={esc(ds.get('quiet_mode'))}</code> · "
            f"<code>sounds={esc(ds.get('sounds'))}</code> · "
            f"<code>microphone={esc(ds.get('microphone'))}</code> · "
            f"<code>vocab_count={esc(ds.get('vocab_count'))}</code> · "
            f"<code>snippets_count={esc(ds.get('snippets_count'))}</code>"
        )
    else:
        settings_html = f"Settings snapshot unavailable ({esc(ds.get('error', 'not recorded'))})."

    return f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{esc(page_title)}</title>
<style>
  :root {{
    --bg: #0B1526;
    --grid: rgba(82, 165, 255, 0.08);
    --card: #111F36;
    --border: #233B62;
    --text: #EEF4FC;
    --muted: #94ACC9;
    --accent: #52A5FF;
  }}
  * {{ box-sizing: border-box; }}
  body {{
    margin: 0;
    padding: 28px 20px 56px;
    font-family: "Segoe UI", system-ui, -apple-system, sans-serif;
    color: var(--text);
    background-color: var(--bg);
    background-image: linear-gradient(var(--grid) 1px, transparent 1px), linear-gradient(90deg, var(--grid) 1px, transparent 1px);
    background-size: 24px 24px;
  }}
  .wrap {{ max-width: 1120px; margin: 0 auto; display: grid; gap: 18px; }}
  .hero {{ display: flex; justify-content: space-between; align-items: baseline; flex-wrap: wrap; gap: 12px; }}
  h1 {{ margin: 0; font-size: 26px; letter-spacing: -0.02em; }}
  h2 {{ margin: 0; font-size: 17px; }}
  .caveat {{
    background: rgba(82, 165, 255, 0.1);
    border: 1px solid var(--border);
    border-left: 4px solid var(--accent);
    padding: 12px 14px;
    border-radius: 8px;
    color: #DCE9FA;
    font-size: 13.5px;
    line-height: 1.45;
  }}
  .kpis {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(340px, 1fr)); gap: 16px; }}
  .card {{
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 16px 18px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.28);
  }}
  .kpi-head {{ display: flex; align-items: center; gap: 8px; margin-bottom: 12px; }}
  .dot {{ width: 10px; height: 10px; border-radius: 50%; display: inline-block; }}
  .kpi-grid {{ display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }}
  .stat {{ background: rgba(8, 17, 32, 0.55); border: 1px solid rgba(255,255,255,0.06); border-radius: 6px; padding: 8px 10px; }}
  .stat-label {{ font-size: 11px; color: var(--muted); text-transform: uppercase; letter-spacing: 0.04em; }}
  .stat-val {{ font-size: 14px; font-weight: 600; margin-top: 3px; }}
  .legend {{ display: flex; gap: 18px; margin: 8px 0 6px; font-size: 13px; color: var(--muted); }}
  .legend-item {{ display: inline-flex; align-items: center; gap: 6px; }}
  table {{ width: 100%; border-collapse: collapse; font-size: 13px; margin-top: 10px; }}
  th, td {{ text-align: left; padding: 8px 10px; border-bottom: 1px solid rgba(255,255,255,0.08); vertical-align: top; }}
  th {{ color: var(--muted); font-weight: 600; font-size: 12px; }}
  code {{ background: rgba(255,255,255,0.07); padding: 1px 5px; border-radius: 4px; font-family: Consolas, monospace; font-size: 12px; }}
  .scroll-x {{ overflow-x: auto; }}
  .meta {{ color: var(--muted); font-size: 12.5px; }}
</style>
</head>
<body>
  <main class="wrap">
    <div class="hero">
      <h1>{esc(page_title)}</h1>
      <span class="meta">Generated {esc(time.strftime("%Y-%m-%d %H:%M:%S"))}</span>
    </div>
    <div class="caveat"><strong>Mode &amp; Acoustic Caveat:</strong> {esc(caveat_text)}</div>
    <div class="kpis">{''.join(kpi_cards)}</div>
    <section class="card">
      <h2>Median Release-to-Text Latency by Prompt (ms, lower is faster)</h2>
      <div class="legend">{legend_html}</div>
      <div class="scroll-x">
        <svg width="{svg_w}" height="{svg_h}" viewBox="0 0 {svg_w} {svg_h}" role="img" aria-label="Median latency chart">
          {''.join(bar_rows_svg)}
        </svg>
      </div>
    </section>
    <section class="card">
      <h2>Hold-Duration Consistency &amp; Draftr Settings</h2>
      {skew_html}
      <p class="meta"><strong>Draftr settings:</strong> {settings_html}</p>
    </section>
    <section class="card">
      <h2>Per-Prompt Breakdown</h2>
      <div class="scroll-x">
        <table>
          <thead><tr>{''.join(th_cells)}</tr></thead>
          <tbody>{''.join(tbody_rows)}</tbody>
        </table>
      </div>
    </section>
    <section class="card">
      <h2>Recorded Trials ({len(transcript_rows)})</h2>
      <div class="scroll-x">
        <table>
          <thead><tr><th>Round</th><th>App</th><th>Prompt</th><th>Status</th><th>Latency (ms)</th><th>Captured Output</th></tr></thead>
          <tbody>{''.join(transcript_rows) if transcript_rows else '<tr><td colspan="6">No recorded trials yet.</td></tr>'}</tbody>
        </table>
      </div>
    </section>
  </main>
</body>
</html>
"""


def write_reports(
    results: dict,
    prompts_doc: dict,
    md_path: Path = DEFAULT_REPORT_PATH,
    html_path: Path | None = DEFAULT_HTML_REPORT_PATH,
) -> tuple[Path, Path | None]:
    """Write both Markdown and HTML benchmark reports from results and prompts."""
    md_path.parent.mkdir(parents=True, exist_ok=True)
    md_path.write_text(render_markdown_report(results, prompts_doc), encoding="utf-8")
    if html_path is not None:
        html_path.parent.mkdir(parents=True, exist_ok=True)
        html_path.write_text(render_html_report(results, prompts_doc), encoding="utf-8")
    return md_path, html_path


class HotkeyStateMachine:
    """Thread-safe 1 ms hotkey state machine (testable headlessly via injected clock/key reader)."""

    def __init__(self, key_reader=is_vk_down, clock=time.perf_counter) -> None:
        self._key_reader = key_reader
        self._clock = clock
        self._lock = threading.Lock()
        self.state = "IDLE"
        self.vks: list[int] = [0xA3]
        self.chord_trigger = "first_up"
        self.hotkey_mode = "hold"
        self.t_down: float | None = None
        self.t_first_up: float | None = None
        self.t_all_up: float | None = None
        self.t0: float | None = None
        self.hold_duration_s: float | None = None
        self.first_up_latched = False
        self.warning_message: str | None = None
        self._wait_for_release_before_arm = False
        self._auto_driven = False

    def configure(self, vks: list[int], chord_trigger: str = "first_up", hotkey_mode: str = "hold") -> None:
        with self._lock:
            self.vks = list(vks)
            self.chord_trigger = chord_trigger if chord_trigger in ("first_up", "all_up") else "first_up"
            self.hotkey_mode = hotkey_mode if hotkey_mode in ("hold", "toggle") else "hold"

    def arm(
        self,
        vks: list[int] | None = None,
        chord_trigger: str | None = None,
        hotkey_mode: str | None = None,
        auto_driven: bool = False,
    ) -> None:
        with self._lock:
            if vks is not None:
                self.vks = list(vks)
            if chord_trigger is not None:
                self.chord_trigger = chord_trigger if chord_trigger in ("first_up", "all_up") else "first_up"
            if hotkey_mode is not None:
                self.hotkey_mode = hotkey_mode if hotkey_mode in ("hold", "toggle") else "hold"
            self.state = "ARMED"
            self.t_down = None
            self.t_first_up = None
            self.t_all_up = None
            self.t0 = None
            self.hold_duration_s = None
            self.first_up_latched = False
            self.warning_message = None
            self._wait_for_release_before_arm = False
            self._auto_driven = bool(auto_driven)

    def begin_auto_hold(self) -> None:
        """Directly transition ARMED -> HOLDING for hands-free SendInput mode."""
        with self._lock:
            now = self._clock()
            self.state = "HOLDING"
            self.t_down = now
            self.t_first_up = None
            self.t_all_up = None
            self.t0 = None
            self.hold_duration_s = None
            self.first_up_latched = False
            self.warning_message = None

    def finish_auto_release(self) -> None:
        """Directly transition HOLDING -> WAITING_FOR_TEXT after hands-free stop SendInput."""
        with self._lock:
            if self.state not in ("ARMED", "TOGGLE_PRESS_1", "HOLDING", "TOGGLE_PRESS_2"):
                return
            now = self._clock()
            if self.t_down is None:
                self.t_down = now
            self.t_first_up = now
            self.t_all_up = now
            self.hold_duration_s = max(0.0, now - self.t_down)
            self.t0 = now
            self.state = "WAITING_FOR_TEXT"

    def set_state(self, new_state: str) -> None:
        with self._lock:
            self.state = new_state

    def snapshot(self) -> dict[str, object]:
        with self._lock:
            return {
                "state": self.state,
                "t_down": self.t_down,
                "t_first_up": self.t_first_up,
                "t_all_up": self.t_all_up,
                "t0": self.t0,
                "hold_duration_s": self.hold_duration_s,
                "warning_message": self.warning_message,
            }

    def step(self) -> str:
        """Execute one poll tick and return current state."""
        with self._lock:
            if self._auto_driven:
                return self.state
            if self.state not in (
                "ARMED",
                "TOGGLE_PRESS_1",
                "HOLDING",
                "TOGGLE_PRESS_2",
                "WAITING_FOR_TEXT",
                "SETTLING",
            ):
                return self.state

            vks = self.vks
            if not vks:
                return self.state
            pressed = [bool(self._key_reader(vk)) for vk in vks]
            pressed_count = sum(1 for p in pressed if p)
            now = self._clock()

            if self.state == "ARMED":
                if self._wait_for_release_before_arm:
                    if pressed_count == 0:
                        self._wait_for_release_before_arm = False
                    return self.state
                if pressed_count == len(vks):
                    self.state = "TOGGLE_PRESS_1" if self.hotkey_mode == "toggle" else "HOLDING"
                    self.t_down = now
                    self.t_first_up = None
                    self.t_all_up = None
                    self.t0 = None
                    self.hold_duration_s = None
                    self.first_up_latched = False
                    self.warning_message = None
                return self.state

            if self.state == "TOGGLE_PRESS_1":
                if pressed_count == 0:
                    self.state = "HOLDING"
                return self.state

            if self.state == "TOGGLE_PRESS_2":
                assert self.t_down is not None
                if pressed_count < len(vks) and self.t_first_up is None:
                    self.t_first_up = now
                if pressed_count == 0:
                    self.t_all_up = now
                    if self.t_first_up is None:
                        self.t_first_up = now
                    dur = now - self.t_down
                    self.hold_duration_s = dur
                    if dur >= MIN_HOLD_SECONDS:
                        self.t0 = now
                        self.state = "WAITING_FOR_TEXT"
                    else:
                        self.state = "ARMED"
                        self.warning_message = "Short tap (< 0.35s) — toggle interval too short."
                return self.state

            if self.state == "HOLDING":
                assert self.t_down is not None
                if self.hotkey_mode == "toggle":
                    if pressed_count == len(vks):
                        self.state = "TOGGLE_PRESS_2"
                    return self.state
                if len(vks) == 1:
                    if pressed_count == 0:
                        self.t_first_up = now
                        self.t_all_up = now
                        dur = now - self.t_down
                        self.hold_duration_s = dur
                        if dur >= MIN_HOLD_SECONDS:
                            self.t0 = now
                            self.state = "WAITING_FOR_TEXT"
                        else:
                            self.state = "ARMED"
                            self.warning_message = (
                                "Short tap (< 0.35s) — press Esc to cancel any accidental Draftr hands-free lock."
                            )
                    return self.state

                # 2-key (or multi-key) chord handling
                if pressed_count < len(vks) and self.t_first_up is None:
                    self.t_first_up = now
                    if self.chord_trigger == "first_up":
                        dur = now - self.t_down
                        if dur >= MIN_HOLD_SECONDS:
                            self.t0 = now
                            self.hold_duration_s = dur
                            self.first_up_latched = True
                            self.state = "WAITING_FOR_TEXT"
                            if pressed_count == 0:
                                self.t_all_up = now
                            return self.state

                if pressed_count == 0:
                    self.t_all_up = now
                    if self.t_first_up is None:
                        self.t_first_up = now
                    if self.chord_trigger == "all_up":
                        dur = now - self.t_down
                        self.hold_duration_s = dur
                        if dur >= MIN_HOLD_SECONDS:
                            self.t0 = now
                            self.state = "WAITING_FOR_TEXT"
                        else:
                            self.state = "ARMED"
                            self.warning_message = (
                                "Short tap (< 0.35s) — press Esc to cancel any accidental Draftr hands-free lock."
                            )
                    else:
                        # first_up mode, short tap (< 0.35s)
                        self.hold_duration_s = self.t_first_up - self.t_down
                        self.state = "ARMED"
                        self.warning_message = (
                            "Short tap (< 0.35s) — press Esc to cancel any accidental Draftr hands-free lock."
                        )
                return self.state

            # In WAITING_FOR_TEXT or SETTLING: never reset t0! Only fill in t_all_up if a chord's second key releases.
            if self.t_all_up is None and pressed_count == 0:
                self.t_all_up = now
            return self.state


class BenchmarkApp:
    """Non-focus-stealing Tkinter benchmark stopwatch UI (interactive or --auto)."""

    def __init__(
        self,
        prompts_path: Path,
        results_path: Path,
        auto_config: dict[str, object] | None = None,
    ) -> None:
        self.prompts_path = prompts_path
        self.results_path = results_path
        self.auto_config = auto_config
        self.prompts_doc = load_prompts_doc(prompts_path)
        self.schedule = self._build_schedule()
        self.settings_snapshot = read_draftr_settings_snapshot()
        self.results = self._load_or_init_results()
        self.cursor = 0 if self.auto_config else self._find_resume_cursor()
        self.trial_counter = len(self.results.get("trials", [])) + 1

        self.machine = HotkeyStateMachine()
        self._stop_event = threading.Event()
        self._watcher_thread = threading.Thread(target=self._watch_hotkeys_loop, daemon=True)

        self.current_canary: str | None = None
        self.last_seen_text = ""
        self.t_first: float | None = None
        self.t_last: float | None = None
        self.t_settled: float | None = None
        self.pending_trial_index: int | None = None
        self.last_logged_ram_app: str | None = None
        self.last_short_tap_warn: str | None = None
        self._auto_driver_error: str | None = None
        # Closing the window early must not report a complete benchmark.
        self._auto_exit_code = 1

        self.root = tk.Tk()
        self.root.title("Draftr vs Wispr Flow — Benchmark Stopwatch")
        self.root.geometry("920x720")
        self.root.minsize(780, 620)
        self.root.protocol("WM_DELETE_WINDOW", self._on_close)

        self._build_ui()
        self._sync_ui_to_cursor(initial=True)
        self._watcher_thread.start()
        self._poll_loop()
        if self.auto_config is not None:
            self.root.after(250, self._auto_begin)

    def _build_schedule(self) -> list[dict[str, object]]:
        if self.auto_config is None:
            return build_trial_schedule(self.prompts_doc)
        app_id = str(self.auto_config["app_id"])
        rounds = int(self.auto_config.get("rounds", 3))
        smoke_only = bool(self.auto_config.get("smoke_only", False))
        warmup = self.prompts_doc.get("warmup")
        prompts = list(self.prompts_doc.get("prompts", []))
        if smoke_only:
            first = warmup if isinstance(warmup, dict) else prompts[0]
            return [{"round": 1, "app_id": app_id, "prompt": first}]
        schedule: list[dict[str, object]] = []
        if isinstance(warmup, dict):
            schedule.append({"round": 1, "app_id": app_id, "prompt": warmup})
        for round_num in range(1, rounds + 1):
            for prompt in prompts:
                schedule.append({"round": round_num, "app_id": app_id, "prompt": prompt})
        return schedule

    def _load_or_init_results(self) -> dict:
        if self.results_path.is_file():
            try:
                data = json.loads(self.results_path.read_text(encoding="utf-8"))
                if isinstance(data, dict):
                    data.setdefault("trials", [])
                    data.setdefault("discarded_trials", [])
                    data.setdefault("ram_snapshots", [])
                    data["draftr_settings"] = self.settings_snapshot
                    return data
            except (OSError, json.JSONDecodeError):
                pass
        return {
            "version": 1,
            "created_at": time.strftime("%Y-%m-%dT%H:%M:%S"),
            "prompts_path": str(self.prompts_path),
            "draftr_settings": self.settings_snapshot,
            "ram_snapshots": [],
            "trials": [],
            "discarded_trials": [],
        }

    def _save_results(self) -> None:
        self.results["updated_at"] = time.strftime("%Y-%m-%dT%H:%M:%S")
        self.results["draftr_settings"] = self.settings_snapshot
        self.results_path.parent.mkdir(parents=True, exist_ok=True)
        tmp = self.results_path.with_suffix(".json.tmp")
        tmp.write_text(json.dumps(self.results, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        tmp.replace(self.results_path)

    def _find_resume_cursor(self) -> int:
        done_keys = {
            (int(t["round"]), str(t["app_id"]), str(t["prompt_id"]))
            for t in self.results.get("trials", [])
            if isinstance(t, dict) and t.get("status") in ("completed", "failed", "timeout")
        }
        for idx, slot in enumerate(self.schedule):
            key = (int(slot["round"]), str(slot["app_id"]), str(slot["prompt"]["id"]))
            if key not in done_keys:
                return idx
        return max(0, len(self.schedule) - 1)

    def _build_ui(self) -> None:
        outer = ttk.Frame(self.root, padding=10)
        outer.pack(fill=tk.BOTH, expand=True)

        # Pre-flight Draftr settings banner
        ds = self.settings_snapshot
        if ds.get("present"):
            preflight = (
                f"Draftr settings: cleanup={ds.get('cleanup')} | live_preview={ds.get('live_preview')} | "
                f"restore_clipboard={ds.get('restore_clipboard')} | quiet_mode={ds.get('quiet_mode')} | "
                f"sounds={ds.get('sounds')} | dest={ds.get('destination')} | "
                f"auto_pause_media={ds.get('auto_pause_media')} | mic={ds.get('microphone')!r} | "
                f"vocab={ds.get('vocab_count')} | snippets={ds.get('snippets_count')}"
            )
        else:
            preflight = f"Draftr settings: not found ({ds.get('error', '')})"
        self.preflight_var = tk.StringVar(value=preflight)
        ttk.Label(outer, textvariable=self.preflight_var, wraplength=880, foreground="#2B4C7E").pack(
            fill=tk.X, pady=(0, 6)
        )

        # Trial selector & controls row
        top_bar = ttk.Frame(outer)
        top_bar.pack(fill=tk.X, pady=(0, 6))

        self.progress_var = tk.StringVar(value="")
        ttk.Label(top_bar, textvariable=self.progress_var, font=("Segoe UI", 11, "bold")).pack(
            side=tk.LEFT, padx=(0, 12)
        )

        ttk.Label(top_bar, text="Hotkey:").pack(side=tk.LEFT)
        self.preset_var = tk.StringVar(value="right_ctrl")
        preset_values = list(HOTKEY_PRESETS.keys())
        self.preset_combo = ttk.Combobox(
            top_bar,
            textvariable=self.preset_var,
            values=preset_values,
            state="readonly",
            width=16,
            takefocus=0,
        )
        self.preset_combo.pack(side=tk.LEFT, padx=(4, 10))
        self.preset_combo.bind("<<ComboboxSelected>>", self._on_hotkey_config_changed)

        ttk.Label(top_bar, text="Chord trigger:").pack(side=tk.LEFT)
        self.chord_var = tk.StringVar(value="first_up")
        self.chord_combo = ttk.Combobox(
            top_bar,
            textvariable=self.chord_var,
            values=["first_up", "all_up"],
            state="readonly",
            width=10,
            takefocus=0,
        )
        self.chord_combo.pack(side=tk.LEFT, padx=(4, 10))
        self.chord_combo.bind("<<ComboboxSelected>>", self._on_hotkey_config_changed)

        ttk.Label(top_bar, text="Mode:").pack(side=tk.LEFT)
        self.trigger_mode_var = tk.StringVar(value="hold")
        self.trigger_mode_combo = ttk.Combobox(
            top_bar,
            textvariable=self.trigger_mode_var,
            values=["hold", "toggle"],
            state="readonly",
            width=8,
            takefocus=0,
        )
        self.trigger_mode_combo.pack(side=tk.LEFT, padx=(4, 10))
        self.trigger_mode_combo.bind("<<ComboboxSelected>>", self._on_hotkey_config_changed)

        self.prev_btn = ttk.Button(top_bar, text="< Prev", command=self._on_prev, takefocus=0)
        self.prev_btn.pack(side=tk.RIGHT, padx=(4, 0))
        self.next_btn = ttk.Button(top_bar, text="Next >", command=self._on_next_slot, takefocus=0)
        self.next_btn.pack(side=tk.RIGHT)

        # Status & warning banner
        self.banner_var = tk.StringVar(value="State: IDLE")
        self.banner_label = tk.Label(
            outer,
            textvariable=self.banner_var,
            anchor="w",
            justify=tk.LEFT,
            wraplength=880,
            bg="#E9EEF5",
            fg="#12263A",
            padx=8,
            pady=6,
            font=("Segoe UI", 10, "bold"),
        )
        self.banner_label.pack(fill=tk.X, pady=(0, 6))

        # Spoken script reference box (read-only LabelFrame, not focusable)
        script_frame = ttk.LabelFrame(outer, text="Spoken Script (Play Phone Clip)", padding=6)
        script_frame.pack(fill=tk.X, pady=(0, 6))
        self.script_var = tk.StringVar(value="")
        ttk.Label(script_frame, textvariable=self.script_var, wraplength=860, font=("Segoe UI", 10)).pack(
            fill=tk.X
        )

        # Capture Text Box (ALWAYS tk.NORMAL while armed/running!)
        cap_frame = ttk.LabelFrame(
            outer,
            text="Dictation Capture Box (Click inside here so dictation pastes directly into this box)",
            padding=6,
        )
        cap_frame.pack(fill=tk.BOTH, expand=True, pady=(0, 6))
        self.capture_box = tk.Text(
            cap_frame,
            height=9,
            wrap=tk.WORD,
            state=tk.NORMAL,
            font=("Consolas", 11),
            undo=False,
        )
        self.capture_box.pack(fill=tk.BOTH, expand=True)

        # Live trial metrics line
        self.metrics_var = tk.StringVar(value="Metrics: waiting for trial")
        ttk.Label(outer, textvariable=self.metrics_var, wraplength=880, font=("Consolas", 9)).pack(
            fill=tk.X, pady=(0, 8)
        )

        # Action Buttons — ALL use takefocus=0 and return focus to capture_box
        btn_row1 = ttk.Frame(outer)
        btn_row1.pack(fill=tk.X, pady=(0, 4))
        btn_row2 = ttk.Frame(outer)
        btn_row2.pack(fill=tk.X)

        self.arm_btn = tk.Button(
            btn_row1,
            text="Arm / Start Trial",
            command=self._on_arm,
            takefocus=0,
            bg="#1E6091",
            fg="white",
            padx=10,
            pady=5,
        )
        self.arm_btn.pack(side=tk.LEFT, padx=(0, 6))

        self.accept_btn = tk.Button(
            btn_row1,
            text="Accept & Next",
            command=self._on_accept_next,
            takefocus=0,
            bg="#2D6A4F",
            fg="white",
            padx=10,
            pady=5,
        )
        self.accept_btn.pack(side=tk.LEFT, padx=(0, 6))

        self.redo_btn = tk.Button(
            btn_row1,
            text="Operator Mistake — Redo (Don't Count)",
            command=self._on_redo,
            takefocus=0,
            bg="#B5651D",
            fg="white",
            padx=10,
            pady=5,
        )
        self.redo_btn.pack(side=tk.LEFT, padx=(0, 6))

        self.fail_btn = tk.Button(
            btn_row1,
            text="App Failed — Log Failure",
            command=self._on_log_failure,
            takefocus=0,
            bg="#9B2226",
            fg="white",
            padx=10,
            pady=5,
        )
        self.fail_btn.pack(side=tk.LEFT)

        self.ram_btn = tk.Button(
            btn_row2,
            text="Snapshot Idle RAM",
            command=self._on_snapshot_idle_ram,
            takefocus=0,
            padx=10,
            pady=4,
        )
        self.ram_btn.pack(side=tk.LEFT, padx=(0, 6))

        self.report_btn = tk.Button(
            btn_row2,
            text="Generate Report Now",
            command=self._on_generate_report,
            takefocus=0,
            padx=10,
            pady=4,
        )
        self.report_btn.pack(side=tk.LEFT)

        self.ram_status_var = tk.StringVar(value="RAM: not sampled yet")
        ttk.Label(btn_row2, textvariable=self.ram_status_var).pack(side=tk.RIGHT)

        self.capture_box.focus_set()

    def _current_slot(self) -> dict[str, object]:
        return self.schedule[self.cursor]

    def _set_banner(self, text: str, level: str = "info") -> None:
        colors = {
            "info": ("#E9EEF5", "#12263A"),
            "warn": ("#FFF3CD", "#664D03"),
            "error": ("#F8D7DA", "#842029"),
            "ok": ("#D1E7DD", "#0F5132"),
        }
        bg, fg = colors.get(level, colors["info"])
        self.banner_var.set(text)
        self.banner_label.configure(bg=bg, fg=fg)

    def _sync_ui_to_cursor(self, initial: bool = False) -> None:
        slot = self._current_slot()
        round_num = int(slot["round"])
        app_id = str(slot["app_id"])
        prompt = slot["prompt"]
        app_label = APP_LABELS.get(app_id, app_id)

        default_preset = APP_DEFAULT_PRESET.get(app_id, "right_ctrl")
        default_trigger_mode = APP_DEFAULT_HOTKEY_MODE.get(app_id, "hold")
        self.preset_var.set(default_preset)
        self.trigger_mode_var.set(default_trigger_mode)
        self._apply_hotkey_config()

        self.progress_var.set(
            f"Trial {self.cursor + 1}/{len(self.schedule)} | Round {round_num} | {app_label} | "
            f"{prompt['id']} ({prompt.get('target_seconds', '')})"
        )
        self.script_var.set(str(prompt.get("spoken_script", "")))
        self.capture_box.configure(state=tk.NORMAL)
        self.capture_box.delete("1.0", tk.END)
        self.pending_trial_index = None
        self.current_canary = None
        self.last_seen_text = ""
        self.t_first = None
        self.t_last = None
        self.t_settled = None
        self.last_short_tap_warn = None
        self.machine.set_state("IDLE")
        self.metrics_var.set("Metrics: ready to arm")

        if not initial:
            prev_slot = self.schedule[max(0, self.cursor - 1)]
            if str(prev_slot["app_id"]) != app_id:
                self._set_banner(
                    f"App block switched to {app_label}. Fully quit the other app, launch {app_label}, "
                    "click Snapshot Idle RAM, click Capture Box, then Arm.",
                    "warn",
                )
            else:
                self._set_banner(f"IDLE — Ready for {prompt['id']} ({app_label}).", "info")
        else:
            self._set_banner(
                f"IDLE — Ensure ONLY {app_label} is running, click Snapshot Idle RAM, then Arm.",
                "info",
            )
        self.capture_box.focus_set()

    def _apply_hotkey_config(self) -> None:
        preset_key = self.preset_var.get()
        vks = list(HOTKEY_PRESETS.get(preset_key, HOTKEY_PRESETS["right_ctrl"])["vks"])
        self.machine.configure(vks, self.chord_var.get(), self.trigger_mode_var.get())

    def _on_hotkey_config_changed(self, _event=None) -> None:
        self._apply_hotkey_config()
        self.capture_box.focus_set()

    def _watch_hotkeys_loop(self) -> None:
        while not self._stop_event.is_set():
            snap = self.machine.snapshot()
            state = snap["state"]
            self.machine.step()
            time.sleep(
                0.001
                if state in ("ARMED", "TOGGLE_PRESS_1", "HOLDING", "TOGGLE_PRESS_2")
                else 0.015
            )

    def _has_capture_focus(self) -> bool:
        # Tk can remember the focused widget while a different app is in front.
        _WIN32.ensure()
        hwnd = _WIN32.user32.GetAncestor(wintypes.HWND(self.root.winfo_id()), GA_ROOT)
        return bool(hwnd and hwnd == _WIN32.user32.GetForegroundWindow()
                    and self.root.focus_get() is self.capture_box)

    def _ensure_capture_focus(self) -> bool:
        if self.auto_config is not None:
            try:
                self.root.deiconify()
                self.root.lift()
                bring_window_to_front(self.root.winfo_id())
            except Exception:
                pass
        try:
            self.root.focus_force()
        except tk.TclError:
            pass
        self.capture_box.focus_set()
        self.root.update_idletasks()
        return self._has_capture_focus()

    def _on_arm(self) -> None:
        if not self._ensure_capture_focus():
            self._set_banner(
                "Refused to arm: Capture Box does not have focus. Click directly inside the Capture Box and retry.",
                "error",
            )
            return

        self.capture_box.configure(state=tk.NORMAL)
        self.capture_box.delete("1.0", tk.END)
        self.last_seen_text = ""
        self.t_first = None
        self.t_last = None
        self.t_settled = None
        self.pending_trial_index = None
        self.last_short_tap_warn = None

        slot = self._current_slot()
        canary = f"DRAFTR_BENCH_CANARY_{int(time.time() * 1000)}_{self.trial_counter}"
        self.trial_counter += 1
        try:
            set_win32_clipboard_text(canary)
            self.current_canary = canary
        except OSError as exc:
            self.current_canary = None
            self._set_banner(f"Warning: could not set Win32 clipboard canary: {exc}", "warn")

        preset_key = self.preset_var.get()
        trigger_mode = self.trigger_mode_var.get()
        vks = list(HOTKEY_PRESETS.get(preset_key, HOTKEY_PRESETS["right_ctrl"])["vks"])
        auto_driven = self.auto_config is not None and not bool(self.auto_config.get("manual_hotkey", False))
        self.machine.arm(
            vks=vks,
            chord_trigger=self.chord_var.get(),
            hotkey_mode=trigger_mode,
            auto_driven=auto_driven,
        )
        preset_label = HOTKEY_PRESETS.get(preset_key, {}).get("label", preset_key)
        action_hint = (
            f"Tap {preset_label} to start, wait 0.5s, play clip, tap again to stop."
            if trigger_mode == "toggle"
            else f"Hold {preset_label}, wait 0.5s, play clip, release after last word."
        )
        self._set_banner(
            f"ARMED ({slot['prompt']['id']}) — {action_hint}",
            "info",
        )
        self.metrics_var.set("Metrics: ARMED (canary planted, watching hotkey at 1 ms)")
        self.capture_box.focus_set()

    def _poll_loop(self) -> None:
        if self._stop_event.is_set():
            return

        snap = self.machine.snapshot()
        state = str(snap["state"])
        warn = snap.get("warning_message")

        if state == "ARMED" and warn and warn != self.last_short_tap_warn:
            self.last_short_tap_warn = str(warn)
            self._set_banner(str(warn), "warn")
        elif state in ("TOGGLE_PRESS_1", "HOLDING", "TOGGLE_PRESS_2"):
            t_down = snap.get("t_down")
            held = (time.perf_counter() - float(t_down)) if t_down is not None else 0.0
            verb = "RECORDING (toggle)" if self.trigger_mode_var.get() == "toggle" else "HOLDING hotkey"
            self._set_banner(f"{verb} ({held:.2f}s)...", "info")
        elif state in ("WAITING_FOR_TEXT", "SETTLING"):
            # NEVER read the clipboard during WAITING_FOR_TEXT or SETTLING!
            now = time.perf_counter()
            current_text = self.capture_box.get("1.0", "end-1c")
            if current_text != self.last_seen_text:
                if self.t_first is None and current_text != "":
                    self.t_first = now
                if current_text != "":
                    self.t_last = now
                    if state == "WAITING_FOR_TEXT":
                        self.machine.set_state("SETTLING")
                        state = "SETTLING"
                self.last_seen_text = current_text

            t0 = snap.get("t0")
            slot = self._current_slot()
            pid = str(slot["prompt"]["id"])
            timeout_s = PROMPT5_TIMEOUT_S if pid.startswith("05_") else DEFAULT_TIMEOUT_S

            if state == "WAITING_FOR_TEXT" and t0 is not None and (now - float(t0)) >= timeout_s:
                self._handle_timeout(snap)
            elif state == "SETTLING" and self.t_last is not None:
                elapsed_settle_ms = (now - self.t_last) * 1000.0
                if elapsed_settle_ms >= SETTLE_WINDOW_MS:
                    self.t_settled = now
                    self.machine.set_state("CHECKING_CLIPBOARD")
                    self._set_banner("Settled (800 ms) — waiting to verify clipboard canary (1200 ms)...", "info")
                    remaining_ms = max(1, int(round(CANARY_CHECK_DELAY_MS - elapsed_settle_ms)))
                    self.root.after(remaining_ms, self._finish_canary_check)

        self.root.after(POLL_BOX_MS, self._poll_loop)

    def _finish_canary_check(self) -> None:
        snap = self.machine.snapshot()
        if snap["state"] != "CHECKING_CLIPBOARD":
            return
        if self.t_last is not None:
            elapsed_ms = (time.perf_counter() - self.t_last) * 1000.0
            if elapsed_ms < CANARY_CHECK_DELAY_MS:
                self.root.after(max(1, int(round(CANARY_CHECK_DELAY_MS - elapsed_ms))), self._finish_canary_check)
                return

        canary_ok: bool | None = None
        canary_actual: str | None = None
        if self.current_canary is not None:
            try:
                canary_actual = get_win32_clipboard_text()
                canary_ok = canary_actual == self.current_canary
            except OSError:
                canary_ok = False

        self.machine.set_state("DONE")
        captured_text = self.capture_box.get("1.0", "end-1c")
        self._record_trial("completed", captured_text, snap, canary_ok, canary_actual)

    def _handle_timeout(self, snap: dict[str, object]) -> None:
        self.machine.set_state("DONE")
        self._set_banner(
            "Timed out — if running Draftr, check Draftr for a pending clipboard recovery banner "
            "and resolve it before continuing.",
            "error",
        )
        captured_text = self.capture_box.get("1.0", "end-1c")
        self._record_trial("timeout", captured_text, snap, None, None)

    def _record_trial(
        self,
        status: str,
        text: str,
        snap: dict[str, object],
        canary_ok: bool | None,
        canary_actual: str | None,
        notes: str = "",
    ) -> None:
        slot = self._current_slot()
        prompt = slot["prompt"]
        t0 = snap.get("t0")
        t_down = snap.get("t_down")
        t_first_up = snap.get("t_first_up")
        t_all_up = snap.get("t_all_up")

        release_to_text_ms: float | None = None
        typing_span_ms: float | None = None
        if status == "completed" and t0 is not None and self.t_last is not None:
            release_to_text_ms = round((self.t_last - float(t0)) * 1000.0, 2)
        if status == "completed" and self.t_first is not None and self.t_last is not None:
            typing_span_ms = round((self.t_last - self.t_first) * 1000.0, 2)

        hold_duration_s = snap.get("hold_duration_s")
        clean_ref = str(prompt.get("clean_reference") or prompt.get("raw_reference") or "")
        wer_val = word_error_rate(clean_ref, text) if (status == "completed" and text.strip()) else None

        trial_entry = {
            "timestamp": time.strftime("%Y-%m-%dT%H:%M:%S"),
            "round": int(slot["round"]),
            "app_id": str(slot["app_id"]),
            "prompt_id": str(prompt["id"]),
            "include_in_wer": bool(prompt.get("include_in_wer", False)),
            "status": status,
            "hotkey_preset": self.preset_var.get(),
            "chord_trigger": self.chord_var.get(),
            "trigger_mode": self.trigger_mode_var.get(),
            "hold_duration_s": round(float(hold_duration_s), 4) if hold_duration_s is not None else None,
            "t_down": t_down,
            "t_first_up": t_first_up,
            "t_all_up": t_all_up,
            "t0": t0,
            "t_first": self.t_first,
            "t_last": self.t_last,
            "release_to_text_ms": release_to_text_ms,
            "typing_span_ms": typing_span_ms,
            "clipboard_canary_expected": self.current_canary,
            "clipboard_canary_actual": canary_actual,
            "clipboard_canary_ok": canary_ok,
            "wer": round(wer_val, 4) if wer_val is not None else None,
            "text": text,
            "notes": notes,
        }

        if self.pending_trial_index is not None and 0 <= self.pending_trial_index < len(self.results["trials"]):
            self.results["trials"][self.pending_trial_index] = trial_entry
        elif self.auto_config is not None:
            replaced = False
            for idx, existing in enumerate(self.results["trials"]):
                if (
                    isinstance(existing, dict)
                    and existing.get("round") == trial_entry["round"]
                    and existing.get("app_id") == trial_entry["app_id"]
                    and existing.get("prompt_id") == trial_entry["prompt_id"]
                ):
                    self.results["trials"][idx] = trial_entry
                    self.pending_trial_index = idx
                    replaced = True
                    break
            if not replaced:
                self.results["trials"].append(trial_entry)
                self.pending_trial_index = len(self.results["trials"]) - 1
        else:
            self.results["trials"].append(trial_entry)
            self.pending_trial_index = len(self.results["trials"]) - 1
        self._save_results()

        if status == "completed":
            wer_str = f"{wer_val * 100:.1f}%" if wer_val is not None else "N/A"
            canary_str = "PASS" if canary_ok else ("FAIL" if canary_ok is False else "N/A")
            self.metrics_var.set(
                f"Metrics: release_to_text={release_to_text_ms} ms | typing_span={typing_span_ms} ms | "
                f"hold={trial_entry['hold_duration_s']} s | WER={wer_str} | canary={canary_str}"
            )
            self._set_banner(
                f"DONE — Saved to results.json. Review text and click 'Accept & Next' (or 'Operator Mistake — Redo').",
                "ok" if canary_ok is not False else "warn",
            )
        self.capture_box.focus_set()

        if self.auto_config is not None:
            self._maybe_snapshot_post_prompt5(slot)
            self.root.after(1000, self._auto_advance)

    def _maybe_snapshot_post_prompt5(self, slot: dict[str, object]) -> None:
        pid = str(slot["prompt"]["id"])
        if not pid.startswith("05_"):
            return
        app_id = str(slot["app_id"])
        ram_mb = sample_app_private_ram_mb(app_id)
        self.results.setdefault("ram_snapshots", []).append(
            {
                "timestamp": time.strftime("%Y-%m-%dT%H:%M:%S"),
                "app_id": app_id,
                "round": int(slot["round"]),
                "phase": "post_prompt_5",
                "ram_mb": ram_mb,
            }
        )
        self._save_results()
        self.ram_status_var.set(f"RAM ({app_id} post-P5): {_fmt_ram(ram_mb)}")

    def _on_accept_next(self) -> None:
        slot = self._current_slot()
        if self.pending_trial_index is None:
            text = self.capture_box.get("1.0", "end-1c")
            if text.strip():
                self._record_trial("completed", text, self.machine.snapshot(), None, None, notes="manual_accept")
            else:
                self._set_banner("No completed trial yet. Arm & run the trial, or click App Failed / Redo.", "warn")
                self.capture_box.focus_set()
                return

        self._maybe_snapshot_post_prompt5(slot)
        if self.cursor + 1 < len(self.schedule):
            self.cursor += 1
            self._sync_ui_to_cursor()
        else:
            self._set_banner("All scheduled trials complete! Click 'Generate Report Now'.", "ok")
        self.capture_box.focus_set()

    def _on_redo(self) -> None:
        if self.pending_trial_index is not None and 0 <= self.pending_trial_index < len(self.results["trials"]):
            removed = self.results["trials"].pop(self.pending_trial_index)
            removed["status"] = "operator_redo"
            self.results.setdefault("discarded_trials", []).append(removed)
            self._save_results()
            self.pending_trial_index = None
        self.capture_box.configure(state=tk.NORMAL)
        self.capture_box.delete("1.0", tk.END)
        self.machine.set_state("IDLE")
        self._set_banner("Trial discarded (Operator Mistake). Click 'Arm / Start Trial' to redo.", "warn")
        self.metrics_var.set("Metrics: discarded for redo")
        self.capture_box.focus_set()

    def _on_log_failure(self) -> None:
        slot = self._current_slot()
        text = self.capture_box.get("1.0", "end-1c")
        self._record_trial("failed", text, self.machine.snapshot(), None, None, notes="operator_logged_failure")
        self._maybe_snapshot_post_prompt5(slot)
        if self.cursor + 1 < len(self.schedule):
            self.cursor += 1
            self._sync_ui_to_cursor()
        else:
            self._set_banner("Failure logged; end of schedule reached.", "warn")
        self.capture_box.focus_set()

    def _on_snapshot_idle_ram(self) -> None:
        slot = self._current_slot()
        app_id = str(slot["app_id"])
        ram_mb = sample_app_private_ram_mb(app_id)
        self.results.setdefault("ram_snapshots", []).append(
            {
                "timestamp": time.strftime("%Y-%m-%dT%H:%M:%S"),
                "app_id": app_id,
                "round": int(slot["round"]),
                "phase": "idle",
                "ram_mb": ram_mb,
            }
        )
        self._save_results()
        self.ram_status_var.set(f"RAM ({app_id} idle): {_fmt_ram(ram_mb)}")
        self._set_banner(f"Idle RAM snapshot recorded for {APP_LABELS.get(app_id, app_id)}: {_fmt_ram(ram_mb)}", "ok")
        self.capture_box.focus_set()

    def _on_generate_report(self) -> None:
        self._save_results()
        md_path, html_path = write_reports(
            self.results,
            self.prompts_doc,
            md_path=DEFAULT_REPORT_PATH,
            html_path=DEFAULT_HTML_REPORT_PATH,
        )
        self._set_banner(f"Reports written to {md_path} and {html_path}", "ok")
        self.capture_box.focus_set()

    def _auto_begin(self) -> None:
        if self.auto_config is None or self._stop_event.is_set():
            return
        self.results["run_meta"] = {
            "audio_source": "synthesized_tts",
            "out_device": str(self.auto_config.get("out_device_name") or "default"),
            "mode": "auto_manual_hotkey" if self.auto_config.get("manual_hotkey") else "auto_sendinput",
            "updated_at": time.strftime("%Y-%m-%dT%H:%M:%S"),
        }
        self._on_snapshot_idle_ram()
        self._auto_start_trial()

    def _auto_start_trial(self, retry: bool = True) -> None:
        if self.auto_config is None or self._stop_event.is_set():
            return
        slot = self._current_slot()
        app_id = str(slot["app_id"])
        preset = str(self.auto_config.get("preset") or APP_DEFAULT_PRESET.get(app_id, "right_ctrl"))
        chord_trigger = str(self.auto_config.get("chord_trigger") or "first_up")
        trigger_mode = str(self.auto_config.get("trigger_mode") or "auto")
        if trigger_mode == "auto":
            trigger_mode = APP_DEFAULT_HOTKEY_MODE.get(app_id, "hold")
        self.preset_var.set(preset)
        self.chord_var.set(chord_trigger)
        self.trigger_mode_var.set(trigger_mode)
        self._apply_hotkey_config()

        self._on_arm()
        if self.machine.snapshot()["state"] != "ARMED":
            if retry:
                self.root.after(250, lambda: self._auto_start_trial(retry=False))
            else:
                self._record_trial("failed", "", self.machine.snapshot(), None, None, notes="auto_focus_failed")
            return

        manual_hotkey = bool(self.auto_config.get("manual_hotkey", False))
        if manual_hotkey:
            preset_label = HOTKEY_PRESETS.get(preset, {}).get("label", preset)
            verb = "TAP" if trigger_mode == "toggle" else "HOLD"
            self._set_banner(
                f"AUTO (Manual Hotkey) — {verb} {preset_label} NOW; audio plays 0.5s after start.",
                "warn",
            )
        else:
            self._set_banner(f"AUTO — Running {slot['prompt']['id']} ({trigger_mode}) hands-free...", "info")

        thread = threading.Thread(
            target=self._auto_drive_audio_and_keys,
            args=(slot, preset, trigger_mode),
            daemon=True,
        )
        thread.start()

    def _auto_drive_audio_and_keys(
        self,
        slot: dict[str, object],
        preset: str,
        trigger_mode: str = "hold",
    ) -> None:
        assert self.auto_config is not None
        vks = list(HOTKEY_PRESETS.get(preset, HOTKEY_PRESETS["right_ctrl"])["vks"])
        pid = str(slot["prompt"]["id"])
        audio_dir = Path(str(self.auto_config["audio_dir"]))
        wav_path = audio_dir / f"{pid}.wav"
        out_device = self.auto_config.get("out_device")
        manual_hotkey = bool(self.auto_config.get("manual_hotkey", False))
        pressed_sent = False

        try:
            if not self._has_capture_focus():
                raise RuntimeError("The capture box lost focus before the shortcut")
            if manual_hotkey:
                while not self._stop_event.is_set():
                    st = self.machine.snapshot()["state"]
                    if st == "HOLDING":
                        break
                    if st in ("DONE", "IDLE"):
                        return
                    time.sleep(0.01)
                if self._stop_event.is_set():
                    return
            elif trigger_mode == "toggle":
                self.machine.begin_auto_hold()
                if not press_hotkey(vks):
                    raise RuntimeError("SendInput start press_hotkey failed")
                pressed_sent = True
                time.sleep(0.060)
                release_hotkey(vks)
                pressed_sent = False
            else:
                self.machine.begin_auto_hold()
                if not press_hotkey(vks):
                    raise RuntimeError("SendInput press_hotkey failed")
                pressed_sent = True

            time.sleep(AUTO_PRE_PLAY_WAIT_S)
            if self._stop_event.is_set():
                return
            play_wav_to_device(wav_path, out_device)
            time.sleep(AUTO_POST_PLAY_WAIT_S)
            if self._stop_event.is_set():
                return

            if manual_hotkey:
                action = "TAP HOTKEY TO STOP NOW!" if trigger_mode == "toggle" else "RELEASE HOTKEY NOW!"
                self.root.after(
                    0,
                    lambda msg=f"Audio finished — {action}": self._set_banner(msg, "warn"),
                )
            elif trigger_mode == "toggle":
                if not press_hotkey(vks):
                    raise RuntimeError("SendInput stop press_hotkey failed")
                pressed_sent = True
                time.sleep(0.060)
                release_hotkey(vks)
                pressed_sent = False
                self.machine.finish_auto_release()
            else:
                release_hotkey(vks)
                pressed_sent = False
                self.machine.finish_auto_release()
        except Exception as exc:
            self._auto_driver_error = str(exc)
            if pressed_sent:
                try:
                    release_hotkey(vks)
                except Exception:
                    pass
            self.root.after(0, lambda msg=str(exc): self._auto_handle_driver_error(msg))

    def _auto_handle_driver_error(self, msg: str) -> None:
        self._set_banner(f"AUTO driver error: {msg}", "error")
        self._auto_exit_code = 1
        self._record_trial("failed", self.capture_box.get("1.0", "end-1c"), self.machine.snapshot(), None, None, notes=msg)

    def _auto_advance(self) -> None:
        if self.auto_config is None or self._stop_event.is_set():
            return
        index = self.pending_trial_index
        if index is None or self.results["trials"][index]["status"] != "completed":
            self._on_close()
            return
        if self.cursor + 1 < len(self.schedule):
            self.cursor += 1
            self._sync_ui_to_cursor()
            self.root.after(150, self._auto_start_trial)
            return

        self._save_results()
        md_path = Path(str(self.auto_config.get("report_path") or DEFAULT_REPORT_PATH))
        html_path = Path(str(self.auto_config.get("html_path") or DEFAULT_HTML_REPORT_PATH))
        write_reports(self.results, self.prompts_doc, md_path=md_path, html_path=html_path)
        self._auto_exit_code = 0
        self._set_banner(f"AUTO complete — Wrote {md_path} and {html_path}", "ok")
        self.root.after(200, self._on_close)

    def _on_prev(self) -> None:
        if self.cursor > 0:
            self.cursor -= 1
            self._sync_ui_to_cursor()
        self.capture_box.focus_set()

    def _on_next_slot(self) -> None:
        if self.cursor + 1 < len(self.schedule):
            self.cursor += 1
            self._sync_ui_to_cursor()
        self.capture_box.focus_set()

    def _on_close(self) -> None:
        self._stop_event.set()
        self.root.destroy()

    def run(self) -> None:
        self.root.mainloop()


class BenchmarkSelfTests(unittest.TestCase):
    """Headless unit tests for scoring, summarization, report rendering, settings, and hotkey machine."""

    def test_lost_focus_blocks_shortcut_and_playback(self) -> None:
        from unittest.mock import Mock, patch

        app = BenchmarkApp.__new__(BenchmarkApp)
        app.auto_config = {"audio_dir": DEFAULT_AUDIO_DIR}
        app.root = Mock()
        with patch.object(app, "_has_capture_focus", return_value=False), \
                patch(__name__ + ".press_hotkey") as press, \
                patch(__name__ + ".play_wav_to_device") as play:
            app._auto_drive_audio_and_keys({"prompt": {"id": "warmup"}}, "right_ctrl")
            press.assert_not_called()
            play.assert_not_called()
            self.assertIn("lost focus", app._auto_driver_error)

    def test_auto_stops_after_failed_capture(self) -> None:
        from unittest.mock import Mock

        app = BenchmarkApp.__new__(BenchmarkApp)
        app.auto_config = {}
        app._stop_event = threading.Event()
        app.root = Mock()
        app.pending_trial_index = 0
        app.results = {"trials": [{"status": "timeout"}]}
        app._auto_advance()
        self.assertTrue(app._stop_event.is_set())
        app.root.after.assert_not_called()

    def test_capture_focus_requires_windows_foreground(self) -> None:
        from unittest.mock import Mock, patch

        app = BenchmarkApp.__new__(BenchmarkApp)
        app.auto_config = {}
        app.root = Mock()
        app.root.winfo_id.return_value = 12
        app.capture_box = Mock()
        app.root.focus_get.return_value = app.capture_box
        with patch(__name__ + "._WIN32") as api:
            api.user32.GetAncestor.return_value = 42
            api.user32.GetForegroundWindow.return_value = 99
            self.assertFalse(app._ensure_capture_focus())
            api.user32.GetForegroundWindow.return_value = 42
            self.assertTrue(app._ensure_capture_focus())
            app.root.focus_get.return_value = None
            self.assertFalse(app._ensure_capture_focus())

    @staticmethod
    def _sample_prompts_doc() -> dict:
        return {
            "version": 1,
            "metadata": {
                "apps": ["draftr_raw_local", "wispr_flow"],
                "rounds": 3,
                "warmup_prompt_id": "warmup",
                "round_order": [
                    {"round": 1, "apps": ["draftr_raw_local", "wispr_flow"]},
                    {"round": 2, "apps": ["wispr_flow", "draftr_raw_local"]},
                    {"round": 3, "apps": ["draftr_raw_local", "wispr_flow"]},
                ],
            },
            "warmup": {
                "id": "warmup",
                "title": "Warm-Up",
                "target_seconds": "4-6s",
                "spoken_script": "Testing microphone levels.",
                "raw_reference": "Testing microphone levels.",
                "clean_reference": "Testing microphone levels.",
                "include_in_wer": False,
                "jargon_terms": [],
                "fillers": [],
                "self_correction": None,
            },
            "prompts": [
                {
                    "id": "01_quick_reply",
                    "title": "Quick Reply",
                    "target_seconds": "3-5s",
                    "spoken_script": "I'll check that and let's ship it.",
                    "raw_reference": "I'll check that and let's ship it.",
                    "clean_reference": "I will check that and let us ship it.",
                    "include_in_wer": True,
                    "jargon_terms": [],
                    "fillers": [],
                    "self_correction": None,
                },
                {
                    "id": "03_messy_speech",
                    "title": "Messy Speech",
                    "target_seconds": "10-15s",
                    "spoken_script": "Meet Tuesday, um, actually make that Wednesday, uh, afternoon.",
                    "raw_reference": "Meet Tuesday um actually make that Wednesday uh afternoon",
                    "clean_reference": "Meet Wednesday afternoon.",
                    "include_in_wer": False,
                    "jargon_terms": [],
                    "fillers": ["um", "uh"],
                    "self_correction": {"old_phrase": "Tuesday", "new_phrase": "Wednesday"},
                },
                {
                    "id": "04_tech_jargon",
                    "title": "Tech Jargon",
                    "target_seconds": "10-15s",
                    "spoken_script": "Update Cargo.toml for Draftr on RTX 4060 with SteelSeries GG, kubectl, and localhost:8080.",
                    "raw_reference": "Update Cargo.toml for Draftr on RTX 4060 with SteelSeries GG, kubectl, and localhost:8080.",
                    "clean_reference": "Update Cargo.toml for Draftr on RTX 4060 with SteelSeries GG, kubectl, and localhost:8080.",
                    "include_in_wer": True,
                    "jargon_terms": ["Cargo.toml", "Draftr", "RTX 4060", "SteelSeries GG", "kubectl", "localhost:8080"],
                    "fillers": [],
                    "self_correction": None,
                },
            ],
        }

    def test_normalize_text_contractions_and_punctuation(self) -> None:
        self.assertEqual(
            normalize_text("  Don't worry, I'll check it's well-tested; let's go! "),
            "do not worry i will check it is well tested let us go",
        )
        self.assertEqual(
            normalize_text("We\u2019re sure we can't & won't stop—I'm ready, that's it."),
            "we are sure we cannot will not stop i am ready that is it",
        )

    def test_word_error_rate(self) -> None:
        self.assertEqual(word_error_rate("I'll check that.", "I will check that"), 0.0)
        self.assertAlmostEqual(word_error_rate("one two three four", "one five three four"), 0.25)
        self.assertEqual(word_error_rate("", ""), 0.0)
        self.assertEqual(word_error_rate("hello world", ""), 1.0)

    def test_score_jargon_exact_vs_normalized(self) -> None:
        terms = ["Cargo.toml", "Draftr", "RTX 4060", "SteelSeries GG", "kubectl", "localhost:8080"]
        hyp = "Update cargo.toml for draftr on RTX 4060 with SteelSeries GG, kubectl, and localhost:8080."
        res = score_jargon(hyp, terms)
        self.assertEqual(res["total"], 6)
        self.assertEqual(res["exact_hits"], 4)
        self.assertEqual(res["normalized_hits"], 6)
        self.assertEqual(set(res["exact_missed"]), {"Cargo.toml", "Draftr"})

    def test_score_messy_speech_fillers_and_self_correction(self) -> None:
        res_clean = score_messy_speech(
            "Meet Wednesday afternoon with an umbrella.",
            ["um", "uh"],
            {"old_phrase": "Tuesday", "new_phrase": "Wednesday"},
        )
        self.assertEqual(res_clean["remaining_fillers_count"], 0)
        self.assertTrue(res_clean["self_correction_applied"])

        res_raw = score_messy_speech(
            "Meet Tuesday, um, actually make that Wednesday, uh, afternoon.",
            ["um", "uh"],
            {"old_phrase": "Tuesday", "new_phrase": "Wednesday"},
        )
        self.assertEqual(res_raw["remaining_fillers_count"], 2)
        self.assertFalse(res_raw["self_correction_applied"])

    def test_summarize_runs_excludes_prompt3_and_flags_hold_skew(self) -> None:
        prompts_doc = self._sample_prompts_doc()
        results = {
            "draftr_settings": {"present": True, "cleanup": False, "vocab_count": 2, "snippets_count": 1},
            "ram_snapshots": [
                {"app_id": "draftr_raw_local", "phase": "idle", "ram_mb": 120.0},
                {"app_id": "draftr_raw_local", "phase": "post_prompt_5", "ram_mb": 420.5},
                {"app_id": "wispr_flow", "phase": "idle", "ram_mb": 310.0},
                {"app_id": "wispr_flow", "phase": "post_prompt_5", "ram_mb": 520.0},
            ],
            "trials": [
                {
                    "round": 1, "app_id": "draftr_raw_local", "prompt_id": "warmup", "status": "completed",
                    "text": "completely wrong warmup words here", "release_to_text_ms": 200.0,
                    "typing_span_ms": 5.0, "hold_duration_s": 4.0, "clipboard_canary_ok": True,
                },
                {
                    "round": 1, "app_id": "draftr_raw_local", "prompt_id": "01_quick_reply", "status": "completed",
                    "text": "I will check that and let us ship it.", "release_to_text_ms": 310.0,
                    "typing_span_ms": 10.0, "hold_duration_s": 3.5, "clipboard_canary_ok": True,
                },
                {
                    "round": 1, "app_id": "wispr_flow", "prompt_id": "01_quick_reply", "status": "completed",
                    "text": "I will check that and let us ship it.", "release_to_text_ms": 740.0,
                    "typing_span_ms": 15.0, "hold_duration_s": 4.9, "clipboard_canary_ok": True,
                },
                {
                    "round": 1, "app_id": "draftr_raw_local", "prompt_id": "03_messy_speech", "status": "completed",
                    "text": "wrong wrong wrong Tuesday um uh", "release_to_text_ms": 400.0,
                    "typing_span_ms": 12.0, "hold_duration_s": 10.0, "clipboard_canary_ok": True,
                },
                {
                    "round": 1, "app_id": "wispr_flow", "prompt_id": "03_messy_speech", "status": "failed",
                    "text": "", "release_to_text_ms": None,
                    "typing_span_ms": None, "hold_duration_s": 10.2, "clipboard_canary_ok": None,
                },
            ],
        }
        summary = summarize_runs(results, prompts_doc)
        # Prompt 3 & warmup have terrible text, yet aggregate WER for Draftr must remain 0.0!
        self.assertEqual(summary["per_app"]["draftr_raw_local"]["aggregate_wer"], 0.0)
        # Hold duration skew on 01_quick_reply: 4.9 - 3.5 = 1.4s (> 0.75s)
        skew_ids = [w["prompt_id"] for w in summary["hold_skew_warnings"]]
        self.assertEqual(skew_ids, ["01_quick_reply"])
        # Delivery rate excludes warmup: Draftr 2/2, Wispr 1/2
        self.assertEqual(summary["per_app"]["draftr_raw_local"]["delivery_rate"], 1.0)
        self.assertEqual(summary["per_app"]["wispr_flow"]["delivery_rate"], 0.5)

        md = render_markdown_report(results, prompts_doc)
        self.assertIn("Draftr Raw Local (no LLM) vs Wispr Flow Free (cloud LLM); phone speaker via SteelSeries mic", md)
        self.assertIn("Hold-duration skew", md)
        self.assertNotIn("p95", md.lower())
        self.assertNotIn("Typing Span", md)  # all <= 50 ms

        # When typing_span_ms > 50 ms, report should include Typing Span column.
        results["trials"][1]["typing_span_ms"] = 120.0
        md_typing = render_markdown_report(results, prompts_doc)
        self.assertIn("Typing Span", md_typing)

    def test_render_markdown_report_sections(self) -> None:
        prompts_doc = self._sample_prompts_doc()
        results = {
            "draftr_settings": {"present": False, "path": "missing.json", "error": "not found"},
            "ram_snapshots": [],
            "trials": [],
        }
        md = render_markdown_report(results, prompts_doc)
        self.assertIn("# Dictation Benchmark Report", md)
        self.assertIn("## Draftr Settings Snapshot", md)
        self.assertIn("## Executive Summary", md)
        self.assertIn("## Hold-Duration Consistency", md)
        self.assertIn("## Per-Prompt Results", md)
        self.assertIn("## Text Normalizer Rules", md)
        self.assertIn("Offline / Cost", md)

    def test_read_draftr_settings_snapshot_missing(self) -> None:
        snap = read_draftr_settings_snapshot(Path(__file__).parent / "__nonexistent_settings__.json")
        self.assertFalse(snap["present"])

    def test_hotkey_state_machine_short_tap_and_chord(self) -> None:
        now = [100.0]
        down: set[int] = set()
        sm = HotkeyStateMachine(key_reader=lambda vk: vk in down, clock=lambda: now[0])

        # Short tap (< 0.35s) on Right Ctrl stays ARMED with warning
        sm.arm([0xA3], "first_up")
        down.add(0xA3)
        self.assertEqual(sm.step(), "HOLDING")
        now[0] = 100.20
        down.clear()
        self.assertEqual(sm.step(), "ARMED")
        self.assertIn("Short tap", sm.snapshot()["warning_message"] or "")

        # Valid hold (>= 0.35s) on 2-key chord with first_up trigger
        sm.arm([0xA2, 0x5B], "first_up")
        now[0] = 200.0
        down.update({0xA2, 0x5B})
        self.assertEqual(sm.step(), "HOLDING")
        now[0] = 201.0
        down.remove(0x5B)  # first key up
        self.assertEqual(sm.step(), "WAITING_FOR_TEXT")
        snap1 = sm.snapshot()
        self.assertAlmostEqual(float(snap1["t0"]), 201.0)
        self.assertIsNone(snap1["t_all_up"])
        now[0] = 201.05
        down.clear()  # second key up
        self.assertEqual(sm.step(), "WAITING_FOR_TEXT")
        snap2 = sm.snapshot()
        self.assertAlmostEqual(float(snap2["t0"]), 201.0)  # t0 unchanged!
        self.assertAlmostEqual(float(snap2["t_all_up"]), 201.05)

    def test_win64_input_struct_size(self) -> None:
        if sys.platform == "win32" and ctypes.sizeof(ctypes.c_void_p) == 8:
            self.assertEqual(ctypes.sizeof(INPUT), 40)

    def test_build_tts_ssml_escapes_and_aliases(self) -> None:
        ssml = build_tts_ssml("Check Cargo.toml & Draftr <RTX 4060> with SteelSeries GG, kubectl, localhost:8080.")
        self.assertTrue(ssml.startswith('<speak version="1.0" xml:lang="en-US">'))
        self.assertIn("&amp;", ssml)
        self.assertIn("&lt;", ssml)
        self.assertIn('<sub alias="cargo dot tommel">Cargo.toml</sub>', ssml)
        self.assertIn('<sub alias="drafter">Draftr</sub>', ssml)
        self.assertIn('<sub alias="R T X forty sixty">RTX 4060</sub>', ssml)
        self.assertIn('<sub alias="Steel Series G G">SteelSeries GG</sub>', ssml)
        self.assertIn('<sub alias="cube control">kubectl</sub>', ssml)
        self.assertIn('<sub alias="localhost eighty eighty">localhost:8080</sub>', ssml)

    def test_render_html_report_and_synthesized_caveat(self) -> None:
        prompts_doc = self._sample_prompts_doc()
        results = {
            "run_meta": {
                "audio_source": "synthesized_tts",
                "out_device": "SteelSeries Sonar - Microphone",
            },
            "draftr_settings": {"present": True, "cleanup": False, "vocab_count": 0, "snippets_count": 0},
            "ram_snapshots": [
                {"app_id": "draftr_raw_local", "phase": "idle", "ram_mb": 110.0},
                {"app_id": "draftr_raw_local", "phase": "post_prompt_5", "ram_mb": 390.0},
            ],
            "trials": [
                {
                    "round": 1,
                    "app_id": "draftr_raw_local",
                    "prompt_id": "01_quick_reply",
                    "status": "completed",
                    "text": "<script>alert('xss')</script> I will check that.",
                    "release_to_text_ms": 280.0,
                    "typing_span_ms": 8.0,
                    "hold_duration_s": 3.5,
                    "clipboard_canary_ok": True,
                }
            ],
        }
        md = render_markdown_report(results, prompts_doc)
        self.assertIn("synthesized TTS audio (Windows SAPI)", md)
        self.assertIn("SteelSeries Sonar - Microphone", md)

        doc = render_html_report(results, prompts_doc)
        self.assertIn("<!DOCTYPE html>", doc)
        self.assertIn("Median Release-to-Text Latency", doc)
        self.assertIn("<svg", doc)
        self.assertNotIn("<script>alert('xss')</script>", doc)
        self.assertIn("&lt;script&gt;alert(&#x27;xss&#x27;)&lt;/script&gt;", doc)

    def test_superwhisper_presets_and_process_tree(self) -> None:
        self.assertEqual(HOTKEY_PRESETS["ctrl_space"]["vks"], [0xA2, 0x20])
        self.assertEqual(HOTKEY_PRESETS["ctrl_down"]["vks"], [0xA2, 0x28])
        self.assertIn(0x28, EXTENDED_VKS)
        self.assertEqual(HOTKEY_PRESETS["alt_space"]["vks"], [0xA4, 0x20])
        self.assertEqual(HOTKEY_PRESETS["right_alt"]["vks"], [0xA5])
        self.assertIn(APP_DEFAULT_PRESET["superwhisper"], HOTKEY_PRESETS)

        fake_procs = [
            (100, 1, "explorer.exe"),
            (200, 100, "Superwhisper.exe"),
            (201, 200, "msedgewebview2.exe"),
            (202, 201, "msedgewebview2.exe"),
            (300, 100, "Draftr.exe"),
        ]
        orig_enum = globals()["_enumerate_processes"]
        try:
            globals()["_enumerate_processes"] = lambda: fake_procs
            self.assertEqual(find_app_pids("superwhisper"), [200, 201, 202])
            self.assertEqual(find_app_pids("draftr_raw_local"), [300])
        finally:
            globals()["_enumerate_processes"] = orig_enum

    def test_three_app_reports_include_superwhisper(self) -> None:
        prompts_doc = self._sample_prompts_doc()
        results = {
            "run_meta": {
                "audio_source": "synthesized_tts",
                "out_device": "SteelSeries Sonar - Microphone",
            },
            "draftr_settings": {"present": True, "cleanup": False, "vocab_count": 0, "snippets_count": 0},
            "ram_snapshots": [
                {"app_id": "draftr_raw_local", "phase": "idle", "ram_mb": 110.0},
                {"app_id": "wispr_flow", "phase": "idle", "ram_mb": 410.0},
                {"app_id": "superwhisper", "phase": "idle", "ram_mb": 320.0},
                {"app_id": "superwhisper", "phase": "post_prompt_5", "ram_mb": 540.0},
            ],
            "trials": [
                {
                    "round": 1, "app_id": "draftr_raw_local", "prompt_id": "01_quick_reply",
                    "status": "completed", "text": "I will check that and let us ship it.",
                    "release_to_text_ms": 40.0, "typing_span_ms": 10.0,
                    "hold_duration_s": 3.5, "clipboard_canary_ok": True,
                },
                {
                    "round": 1, "app_id": "wispr_flow", "prompt_id": "01_quick_reply",
                    "status": "completed", "text": "I will check that and let us ship it.",
                    "release_to_text_ms": 1100.0, "typing_span_ms": 12.0,
                    "hold_duration_s": 3.5, "clipboard_canary_ok": True,
                },
                {
                    "round": 1, "app_id": "superwhisper", "prompt_id": "01_quick_reply",
                    "status": "completed", "text": "I will check that and let us ship it.",
                    "release_to_text_ms": 620.0, "typing_span_ms": 15.0,
                    "hold_duration_s": 3.5, "clipboard_canary_ok": True,
                },
            ],
        }
        summary = summarize_runs(results, prompts_doc)
        self.assertEqual(summary["apps"], ["draftr_raw_local", "wispr_flow", "superwhisper"])
        self.assertEqual(summary["per_app"]["superwhisper"]["latency_mean_ms"], 620.0)
        self.assertEqual(summary["per_app"]["superwhisper"]["idle_ram_mb"], 320.0)
        self.assertEqual(summary["per_app"]["superwhisper"]["post_prompt5_ram_mb"], 540.0)

        md = render_markdown_report(results, prompts_doc)
        self.assertIn(APP_LABELS["superwhisper"], md)
        self.assertIn("620 ms (620–620)", md)
        self.assertIn("320.0 MiB -> 540.0 MiB", md)

        doc = render_html_report(results, prompts_doc)
        self.assertIn("Superwhisper", doc)
        self.assertIn("#4FD1C5", doc)
        self.assertIn('height="252"', doc)  # 3 prompt rows * 76 + 24 = 252 (no overlapping 3rd bar)

    def test_hotkey_state_machine_toggle_mode(self) -> None:
        now = [100.0]
        down: set[int] = set()
        sm = HotkeyStateMachine(key_reader=lambda vk: vk in down, clock=lambda: now[0])
        sm.arm([0xA2, 0x20], "first_up", hotkey_mode="toggle")

        # First tap: start recording
        down.update({0xA2, 0x20})
        self.assertEqual(sm.step(), "TOGGLE_PRESS_1")
        now[0] = 100.06
        down.clear()
        self.assertEqual(sm.step(), "HOLDING")

        # Second tap after 2.0s: stop recording, t0 set on release
        now[0] = 102.00
        down.update({0xA2, 0x20})
        self.assertEqual(sm.step(), "TOGGLE_PRESS_2")
        now[0] = 102.06
        down.clear()
        self.assertEqual(sm.step(), "WAITING_FOR_TEXT")
        snap = sm.snapshot()
        self.assertAlmostEqual(float(snap["t0"]), 102.06)
        self.assertAlmostEqual(float(snap["hold_duration_s"]), 2.06)

    def test_superwhisper_variant_ids_process_tree(self) -> None:
        fake_procs = [(500, 1, "Superwhisper.exe"), (501, 500, "msedgewebview2.exe")]
        orig_enum = globals()["_enumerate_processes"]
        try:
            globals()["_enumerate_processes"] = lambda: fake_procs
            for aid, expected_preset in (
                ("superwhisper", "ctrl_space"),
                ("superwhisper_turbo_sl1", "ctrl_space"),
                ("superwhisper_turbo_raw", "ctrl_down"),
                ("superwhisper_sv1_raw", "ctrl_down"),
                ("superwhisper_cohere_s1mini", "ctrl_space"),
                ("superwhisper_cloud_pro", "ctrl_space"),
            ):
                self.assertEqual(find_app_pids(aid), [500, 501])
                self.assertIn(aid, APP_LABELS)
                self.assertIn(aid, APP_OFFLINE_COST)
                self.assertEqual(APP_DEFAULT_PRESET[aid], expected_preset)
                self.assertEqual(APP_DEFAULT_HOTKEY_MODE[aid], "toggle")
        finally:
            globals()["_enumerate_processes"] = orig_enum

    def test_hands_free_auto_ignores_getasynckeystate(self) -> None:
        now = [500.0]
        # Consuming hotkey hook: GetAsyncKeyState always returns False.
        sm = HotkeyStateMachine(key_reader=lambda _vk: False, clock=lambda: now[0])
        sm.arm([0xA2, 0x28], "first_up", hotkey_mode="toggle", auto_driven=True)
        self.assertEqual(sm.step(), "ARMED")

        sm.begin_auto_hold()
        self.assertEqual(sm.snapshot()["state"], "HOLDING")
        self.assertEqual(sm.step(), "HOLDING")  # step() does not revert when auto_driven=True

        now[0] = 505.85
        sm.finish_auto_release()
        snap = sm.snapshot()
        self.assertEqual(snap["state"], "WAITING_FOR_TEXT")
        self.assertAlmostEqual(float(snap["t_down"]), 500.0)
        self.assertAlmostEqual(float(snap["t0"]), 505.85)
        self.assertAlmostEqual(float(snap["hold_duration_s"]), 5.85)
        self.assertEqual(sm.step(), "WAITING_FOR_TEXT")

        # Next slot (e.g. Round 2) re-arms cleanly and works again
        now[0] = 507.0
        sm.arm([0xA2, 0x28], "first_up", hotkey_mode="toggle", auto_driven=True)
        sm.begin_auto_hold()
        now[0] = 513.0
        sm.finish_auto_release()
        self.assertEqual(sm.snapshot()["state"], "WAITING_FOR_TEXT")
        self.assertAlmostEqual(float(sm.snapshot()["hold_duration_s"]), 6.0)


def run_self_tests() -> int:
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(BenchmarkSelfTests)
    runner = unittest.TextTestRunner(verbosity=2)
    result = runner.run(suite)
    return 0 if result.wasSuccessful() else 1


def run_auto_benchmark(
    prompts_path: Path,
    results_path: Path,
    report_path: Path,
    html_path: Path,
    app_id: str,
    out_device: str | int | None,
    rounds: int = 3,
    preset: str | None = None,
    chord_trigger: str = "first_up",
    trigger_mode: str = "auto",
    manual_hotkey: bool = False,
    smoke_only: bool = False,
    audio_dir: Path = DEFAULT_AUDIO_DIR,
) -> int:
    """Run an automated trial batch (synthesizing missing clips first) and write reports."""
    prompts_doc = load_prompts_doc(prompts_path)
    required_ids: list[str] = []
    if isinstance(prompts_doc.get("warmup"), dict) and prompts_doc["warmup"].get("id"):
        required_ids.append(str(prompts_doc["warmup"]["id"]))
    if not smoke_only:
        for p in prompts_doc.get("prompts", []):
            if isinstance(p, dict) and p.get("id"):
                required_ids.append(str(p["id"]))
    if any(not (audio_dir / f"{pid}.wav").is_file() for pid in required_ids):
        print(f"Synthesizing missing audio clips into {audio_dir}...")
        synthesize_audio_clips(prompts_doc, audio_dir)

    devs = list_audio_devices()
    out_id, out_name = resolve_audio_device(devs["out"], out_device)
    auto_config: dict[str, object] = {
        "app_id": app_id,
        "rounds": rounds,
        "preset": preset or APP_DEFAULT_PRESET.get(app_id, "right_ctrl"),
        "chord_trigger": chord_trigger,
        "trigger_mode": trigger_mode,
        "manual_hotkey": manual_hotkey,
        "smoke_only": smoke_only,
        "audio_dir": str(audio_dir),
        "out_device": None if out_id == WAVE_MAPPER else str(out_id),
        "out_device_name": out_name,
        "report_path": str(report_path),
        "html_path": str(html_path),
    }
    app = BenchmarkApp(prompts_path=prompts_path, results_path=results_path, auto_config=auto_config)
    app.run()
    if app._auto_exit_code:
        print("Benchmark stopped early. Check focus and saved trials before restarting.", file=sys.stderr)
    else:
        print(f"Automated run complete. Reports: {report_path} and {html_path}")
    return int(app._auto_exit_code)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Draftr vs Wispr Flow Benchmark Stopwatch & Reporter")
    parser.add_argument(
        "--report",
        nargs="?",
        const=str(DEFAULT_RESULTS_PATH),
        default=None,
        metavar="RESULTS_JSON",
        help="Generate REPORT.md and REPORT.html from results.json without launching GUI",
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=DEFAULT_REPORT_PATH,
        help="Output Markdown path for --report / --auto (default: tools/benchmark/REPORT.md)",
    )
    parser.add_argument(
        "--html-out",
        type=Path,
        default=DEFAULT_HTML_REPORT_PATH,
        help="Output HTML dashboard path for --report / --auto (default: tools/benchmark/REPORT.html)",
    )
    parser.add_argument(
        "--prompts",
        type=Path,
        default=DEFAULT_PROMPTS_PATH,
        help="Path to prompts.json (default: tools/benchmark/prompts.json)",
    )
    parser.add_argument(
        "--results",
        type=Path,
        default=DEFAULT_RESULTS_PATH,
        help="Path to results.json for GUI / --auto mode (default: tools/benchmark/results.json)",
    )
    parser.add_argument(
        "--audio-dir",
        type=Path,
        default=DEFAULT_AUDIO_DIR,
        help="Directory for synthesized .wav clips (default: tools/benchmark/audio)",
    )
    parser.add_argument(
        "--synthesize",
        action="store_true",
        help="Synthesize warmup + prompt .wav clips into --audio-dir using Windows SAPI",
    )
    parser.add_argument(
        "--list-audio",
        action="store_true",
        help="List Windows winmm audio output and input devices",
    )
    parser.add_argument(
        "--probe-audio",
        action="store_true",
        help="Test whether --out-device loops back into --in-device using a 440 Hz tone",
    )
    parser.add_argument(
        "--out-device",
        default=None,
        help="Output audio device index or name substring (default: system default)",
    )
    parser.add_argument(
        "--in-device",
        default=None,
        help="Input audio device index or name substring for --probe-audio",
    )
    parser.add_argument(
        "--auto",
        action="store_true",
        help="Run automated playback + hotkey benchmark against --app",
    )
    parser.add_argument(
        "--app",
        choices=[
            "draftr_raw_local",
            "wispr_flow",
            "superwhisper",
            "superwhisper_turbo_sl1",
            "superwhisper_turbo_raw",
            "superwhisper_sv1_raw",
            "superwhisper_cohere_s1mini",
            "superwhisper_cloud_pro",
        ],
        default="draftr_raw_local",
        help="Target app for --auto mode (default: draftr_raw_local)",
    )
    parser.add_argument(
        "--rounds",
        type=int,
        default=3,
        help="Number of rounds for --auto mode (default: 3)",
    )
    parser.add_argument(
        "--preset",
        choices=list(HOTKEY_PRESETS.keys()),
        default=None,
        help="Override hotkey preset for --auto mode",
    )
    parser.add_argument(
        "--chord-trigger",
        choices=["first_up", "all_up"],
        default="first_up",
        help="Chord release trigger for --auto mode (default: first_up)",
    )
    parser.add_argument(
        "--trigger-mode",
        choices=["auto", "hold", "toggle"],
        default="auto",
        help="Hotkey trigger style for --auto mode: hold, toggle (tap start/stop), or auto (default: auto)",
    )
    parser.add_argument(
        "--manual-hotkey",
        action="store_true",
        help="In --auto mode, prompt user to hold/release hotkey manually while playing clips automatically",
    )
    parser.add_argument(
        "--smoke-only",
        action="store_true",
        help="In --auto mode, run only the single warmup clip as a quick sanity check",
    )
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="Run headless unittest suite without opening GUI or modifying clipboard",
    )
    args = parser.parse_args(argv)

    if args.self_test:
        return run_self_tests()

    if args.list_audio:
        devs = list_audio_devices()
        print("Audio Output Devices (winmm):")
        for idx, name in devs["out"]:
            print(f"  {idx}: {name}")
        print("Audio Input Devices (winmm):")
        for idx, name in devs["in"]:
            print(f"  {idx}: {name}")
        return 0

    if args.probe_audio:
        res = probe_audio_loopback(args.out_device, args.in_device)
        status = "LOOPBACK_OK" if res["ok"] else "NO_SIGNAL"
        print(
            f"{status}: out=[{res['out_device_id']}] {res['out_device_name']!r} -> "
            f"in=[{res['in_device_id']}] {res['in_device_name']!r} | "
            f"peak={res['peak']:.4f}, rms={res['rms']:.4f}"
        )
        return 0 if res["ok"] else 1

    if args.synthesize:
        prompts_doc = load_prompts_doc(args.prompts)
        clips = synthesize_audio_clips(prompts_doc, args.audio_dir)
        print(f"Synthesized {len(clips)} WAV clips into {args.audio_dir}:")
        for c in clips:
            print(f"  {c['id']}: {c['duration_s']:.2f}s ({c['size_kb']} KB, {c['sample_rate']} Hz)")
        return 0

    if args.report is not None:
        results_path = Path(args.report)
        prompts_doc = load_prompts_doc(args.prompts)
        results = json.loads(results_path.read_text(encoding="utf-8"))
        md_path, html_path = write_reports(results, prompts_doc, md_path=args.out, html_path=args.html_out)
        print(f"Wrote benchmark reports to {md_path} and {html_path}")
        return 0

    if args.auto:
        return run_auto_benchmark(
            prompts_path=args.prompts,
            results_path=args.results,
            report_path=args.out,
            html_path=args.html_out,
            app_id=args.app,
            out_device=args.out_device,
            rounds=args.rounds,
            preset=args.preset,
            chord_trigger=args.chord_trigger,
            trigger_mode=args.trigger_mode,
            manual_hotkey=args.manual_hotkey,
            smoke_only=args.smoke_only,
            audio_dir=args.audio_dir,
        )

    app = BenchmarkApp(prompts_path=args.prompts, results_path=args.results)
    app.run()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

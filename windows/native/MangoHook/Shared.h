// What Mango UI and the hook DLL agree on. MangoUI.exe (C#) mirrors MangoBlock in WindowHookInjector.cs: keep them in step.
#pragma once
#include <windows.h>

// A small block of settings that Mango UI publishes as a named file mapping. The DLL (inside other apps) only reads it.
#define MANGO_BLOCK_NAME   L"Local\\MangoUI.WindowControls.v3"
// Posted to a hooked thread (PostThreadMessage) to make the DLL look at the block again: attach to new windows,
// or let go of everything when the feature was switched off.
#define MANGO_REFRESH_MSG  L"MangoUI.WindowControls.Refresh"
// Set on every window that already has our buttons. Mango UI's own overlay hides itself for such a window.
#define MANGO_LIGHTS_PROP  L"MangoUI.Lights"
// Posted by the DLL's own watchdog to a window when Mango UI is gone: the window takes its buttons away on its own thread.
// (An old copy of the DLL stays in an app after Mango UI is updated, and nothing else would ever remove its buttons.)
#define MANGO_DETACH_MSG   L"MangoUI.WindowControls.Detach"
// Sent by the DLL to Mango UI's dedicated message window (MangoBlock::animHwnd) when a close or minimise button is pressed:
// wParam = the window, lParam = 0 close / 1 minimise. Mango UI replies 1 when it accepts the action; otherwise (or on timeout)
// the DLL acts directly so a click on close/minimise never silently fails.
#define MANGO_ANIMATE_MSG  L"MangoUI.WindowControls.Animate"
// Title of every strip window. Mango UI closes strips with another title: they belong to an older copy of the DLL that is still loaded
// in an app (a loaded DLL cannot be replaced) and that would keep the app on the old behaviour. Change it when behaviour changes.
#define MANGO_OVERLAY_TITLE L"Mango UI Window Buttons v23"

#define MANGO_BLOCK_VERSION 3

struct MangoBlock
{
    DWORD   size;          // sizeof(MangoBlock); a different size means a different version, so the DLL stays out
    DWORD   version;
    LONG    enabled;       // 0 = off: every overlay lets go
    LONG    position;      // 0 = fixed left; 1 = fixed right; 2 = follow the window's caption buttons
    DWORD   ownerPid;      // Mango UI's process: when it is gone the overlays hide themselves
    wchar_t excluded[512]; // ";name.exe;other.exe;" in lower case: apps the user wants left alone
    DWORD   reserved;      // explicit padding so animHwnd starts on an 8-byte boundary (offset 1048)
    UINT64  animHwnd;      // Mango UI's message-only HWND, receiver of MANGO_ANIMATE_MSG. 0 = no animation: the DLL acts itself
};
static_assert(sizeof(MangoBlock) == 1056, "Keep MangoBlock in sync with WindowHookInjector.cs");

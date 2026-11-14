using System.Runtime.InteropServices;
using Microsoft.Win32;

namespace Passa.App;

/// <summary>The tray icon's three states (design canvas: "Logo, app icons and system glyphs").</summary>
public enum TrayState
{
    On,
    Off,
    Active,
}

/// <summary>
/// Passa's icon in the notification area, with a native menu. Plain Win32:
/// a hidden window receives the icon's clicks, theme changes and Explorer
/// restarts (which remove all tray icons until they're added again).
/// </summary>
public sealed partial class TrayIcon : IDisposable
{
    const uint CallbackMessage = 0x8000 + 1; // WM_APP + 1
    const uint IconId = 1;

    readonly WndProc wndProc; // Kept alive: Windows calls it.
    readonly nint window;
    readonly uint taskbarCreated;
    TrayState state = TrayState.On;
    string tooltip = "Passa";
    bool receiving = true;
    nint icon;
    bool added;

    /// <summary>Left click on the icon, or "Open Passa".</summary>
    public event Action? OpenRequested;
    public event Action? SendRequested;
    public event Action<bool>? ReceivingToggled;
    public event Action? QuitRequested;

    public TrayIcon()
    {
        wndProc = WindowProc;
        var cls = new WndClassEx
        {
            Size = (uint)Marshal.SizeOf<WndClassEx>(),
            WndProc = Marshal.GetFunctionPointerForDelegate(wndProc),
            Instance = GetModuleHandleW(null),
            ClassName = "PassaTrayWindow",
        };
        RegisterClassExW(ref cls);
        // A hidden top-level window (not message-only), so it gets broadcasts.
        window = CreateWindowExW(WsExToolWindow, "PassaTrayWindow", "Passa tray", 0, 0, 0, 0, 0, 0, 0, cls.Instance, 0);
        taskbarCreated = RegisterWindowMessageW("TaskbarCreated");
        Update(TrayState.On, "Passa", isReceiving: true);
    }

    /// <summary>Shows the state, tooltip and receiving checkmark.</summary>
    public void Update(TrayState newState, string newTooltip, bool isReceiving)
    {
        var iconChanged = newState != state || icon == 0;
        state = newState;
        tooltip = newTooltip.Length > 127 ? newTooltip[..127] : newTooltip;
        receiving = isReceiving;
        if (iconChanged)
        {
            LoadIcon();
        }
        Apply(added ? NimModify : NimAdd);
    }

    void LoadIcon()
    {
        var theme = TaskbarIsLight() ? "light" : "dark";
        var name = state switch { TrayState.Off => "off", TrayState.Active => "active", _ => "on" };
        var path = Path.Combine(AppContext.BaseDirectory, "Assets", $"Tray-{name}-{theme}.ico");
        var size = GetSystemMetrics(SmCxSmIcon);
        var loaded = LoadImageW(0, path, ImageIcon, size, size, LrLoadFromFile);
        if (loaded != 0)
        {
            if (icon != 0)
            {
                DestroyIcon(icon);
            }
            icon = loaded;
        }
    }

    void Apply(uint message)
    {
        var data = new NotifyIconData
        {
            Size = (uint)Marshal.SizeOf<NotifyIconData>(),
            Window = window,
            Id = IconId,
            Flags = NifMessage | NifIcon | NifTip | NifShowTip,
            CallbackMessage = CallbackMessage,
            Icon = icon,
            Tip = tooltip,
        };
        if (Shell_NotifyIconW(message, ref data))
        {
            if (message == NimAdd)
            {
                added = true;
                data.Version = NotifyIconVersion4;
                Shell_NotifyIconW(NimSetVersion, ref data);
            }
        }
        else if (message == NimModify)
        {
            // Explorer may have dropped the icon; add it again.
            added = false;
            Apply(NimAdd);
        }
    }

    /// <summary>The taskbar's own light or dark setting (not the apps' one).</summary>
    static bool TaskbarIsLight()
    {
        var value = Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "SystemUsesLightTheme", 0);
        return value is int i && i != 0;
    }

    nint WindowProc(nint hwnd, uint message, nint wParam, nint lParam)
    {
        if (message == CallbackMessage)
        {
            switch ((uint)(lParam & 0xFFFF))
            {
                case WmLButtonUp:
                case NinSelect:
                case NinKeySelect:
                    OpenRequested?.Invoke();
                    break;
                case WmContextMenu:
                    ShowMenu();
                    break;
            }
            return 0;
        }
        if (message == taskbarCreated)
        {
            added = false;
            Apply(NimAdd);
            return 0;
        }
        if (message == WmSettingChange)
        {
            // The taskbar may have switched between light and dark.
            LoadIcon();
            if (added)
            {
                Apply(NimModify);
            }
        }
        return DefWindowProcW(hwnd, message, wParam, lParam);
    }

    void ShowMenu()
    {
        const uint open = 1, send = 2, toggle = 3, quit = 4;
        var menu = CreatePopupMenu();
        AppendMenuW(menu, MfString, open, "Open Passa");
        AppendMenuW(menu, MfString, send, "Send files…");
        AppendMenuW(menu, MfString | (receiving ? MfChecked : 0), toggle, "Receiving");
        AppendMenuW(menu, MfSeparator, 0, null);
        AppendMenuW(menu, MfString, quit, "Quit Passa");
        SetMenuDefaultItem(menu, open, 0);
        GetCursorPos(out var point);
        // Needed so the menu closes when clicking elsewhere.
        SetForegroundWindow(window);
        var chosen = TrackPopupMenuEx(menu, TpmReturnCmd | TpmRightButton, point.X, point.Y, window, 0);
        PostMessageW(window, 0, 0, 0);
        DestroyMenu(menu);
        switch ((uint)chosen)
        {
            case open: OpenRequested?.Invoke(); break;
            case send: SendRequested?.Invoke(); break;
            case toggle: ReceivingToggled?.Invoke(!receiving); break;
            case quit: QuitRequested?.Invoke(); break;
        }
    }

    public void Dispose()
    {
        if (added)
        {
            var data = new NotifyIconData { Size = (uint)Marshal.SizeOf<NotifyIconData>(), Window = window, Id = IconId };
            Shell_NotifyIconW(NimDelete, ref data);
            added = false;
        }
        if (icon != 0)
        {
            DestroyIcon(icon);
            icon = 0;
        }
        DestroyWindow(window);
    }

    // Win32

    delegate nint WndProc(nint hwnd, uint message, nint wParam, nint lParam);

    const uint NimAdd = 0, NimModify = 1, NimDelete = 2, NimSetVersion = 4;
    const uint NifMessage = 1, NifIcon = 2, NifTip = 4, NifShowTip = 0x80;
    const uint NotifyIconVersion4 = 4;
    const uint WmLButtonUp = 0x0202, WmContextMenu = 0x007B, WmSettingChange = 0x001A;
    const uint NinSelect = 0x0400, NinKeySelect = 0x0401;
    const uint MfString = 0, MfChecked = 8, MfSeparator = 0x800;
    const uint TpmReturnCmd = 0x100, TpmRightButton = 2;
    const uint ImageIcon = 1, LrLoadFromFile = 0x10;
    const int SmCxSmIcon = 49;
    const uint WsExToolWindow = 0x80;

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct WndClassEx
    {
        public uint Size;
        public uint Style;
        public nint WndProc;
        public int ClassExtra;
        public int WindowExtra;
        public nint Instance;
        public nint Icon;
        public nint Cursor;
        public nint Background;
        public string? MenuName;
        public string ClassName;
        public nint SmallIcon;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct NotifyIconData
    {
        public uint Size;
        public nint Window;
        public uint Id;
        public uint Flags;
        public uint CallbackMessage;
        public nint Icon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Tip;
        public uint State;
        public uint StateMask;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string Info;
        public uint Version;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string InfoTitle;
        public uint InfoFlags;
        public Guid Item;
        public nint BalloonIcon;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Point
    {
        public int X;
        public int Y;
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern ushort RegisterClassExW(ref WndClassEx cls);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern nint CreateWindowExW(uint exStyle, string className, string title, uint style, int x, int y, int w, int h, nint parent, nint menu, nint instance, nint param);

    [DllImport("user32.dll")]
    static extern nint DefWindowProcW(nint hwnd, uint message, nint wParam, nint lParam);

    [DllImport("user32.dll")]
    static extern bool DestroyWindow(nint hwnd);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern uint RegisterWindowMessageW(string name);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    static extern nint GetModuleHandleW(string? name);

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    static extern bool Shell_NotifyIconW(uint message, ref NotifyIconData data);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern nint LoadImageW(nint instance, string name, uint type, int cx, int cy, uint flags);

    [DllImport("user32.dll")]
    static extern bool DestroyIcon(nint icon);

    [DllImport("user32.dll")]
    static extern int GetSystemMetrics(int index);

    [DllImport("user32.dll")]
    static extern nint CreatePopupMenu();

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern bool AppendMenuW(nint menu, uint flags, nuint id, string? text);

    [DllImport("user32.dll")]
    static extern bool SetMenuDefaultItem(nint menu, uint item, uint byPosition);

    [DllImport("user32.dll")]
    static extern int TrackPopupMenuEx(nint menu, uint flags, int x, int y, nint hwnd, nint parameters);

    [DllImport("user32.dll")]
    static extern bool DestroyMenu(nint menu);

    [DllImport("user32.dll")]
    static extern bool GetCursorPos(out Point point);

    [DllImport("user32.dll")]
    static extern bool SetForegroundWindow(nint hwnd);

    [DllImport("user32.dll")]
    static extern bool PostMessageW(nint hwnd, uint message, nint wParam, nint lParam);
}

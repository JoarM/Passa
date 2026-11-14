using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using Passa.Core;

namespace Passa.Windows;

/// <summary>Facts about this PC that the core needs.</summary>
public static partial class DeviceInfo
{
    /// <summary>
    /// The PC's name as the user sees it in Windows settings (mixed case,
    /// unlike Environment.MachineName).
    /// </summary>
    public static string ComputerName()
    {
        try
        {
            var name = new global::Windows.Security.ExchangeActiveSyncProvisioning.EasClientDeviceInformation().FriendlyName;
            if (!string.IsNullOrWhiteSpace(name))
            {
                return name;
            }
        }
        catch (Exception)
        {
            // Fall through to the NetBIOS name.
        }
        return Environment.MachineName;
    }

    // Names Windows makes up during setup: "DESKTOP-4F7K2Q", "LAPTOP-8H2J3K9L".
    [GeneratedRegex("^(DESKTOP|LAPTOP|WIN|PC)-[A-Z0-9]{5,}$", RegexOptions.CultureInvariant)]
    private static partial Regex GeneratedName();

    /// <summary>
    /// Whether the PC still has the name Windows made up, which means
    /// nothing to other people (branddesign.md §12: the first run then asks).
    /// </summary>
    public static bool LooksGenerated(string name) => GeneratedName().IsMatch(name.Trim());

    /// <summary>"Anna's PC" or "Anna's laptop", from the Windows account's first name.</summary>
    public static string SuggestedName(string? firstName, DeviceType type)
    {
        var thing = type == DeviceType.Laptop ? "laptop" : "PC";
        return string.IsNullOrWhiteSpace(firstName) ? $"My {thing}" : $"{firstName.Trim()}'s {thing}";
    }

    /// <summary>
    /// Desktop, laptop or tablet, as Windows' power platform role reports it;
    /// otherwise a laptop if there's a battery.
    /// </summary>
    public static DeviceType Type()
    {
        try
        {
            switch (PowerDeterminePlatformRoleEx(PlatformRoleVersion2))
            {
                case PlatformRoleMobile:
                    return DeviceType.Laptop;
                case PlatformRoleSlate:
                    return DeviceType.Tablet;
                case PlatformRoleUnspecified:
                    break;
                default:
                    return DeviceType.Desktop;
            }
        }
        catch (Exception)
        {
            // Fall back to the battery check.
        }
        if (GetSystemPowerStatus(out var status) && status.BatteryFlag != NoSystemBattery && status.BatteryFlag != Unknown)
        {
            return DeviceType.Laptop;
        }
        return DeviceType.Desktop;
    }

    /// <summary>
    /// The signed-in user's first name, for suggesting "Anna's PC": from the
    /// Windows account, else the display name, else the user name.
    /// </summary>
    public static async Task<string?> FirstNameAsync()
    {
        try
        {
            var users = await global::Windows.System.User.FindAllAsync();
            if (users.Count > 0
                && await users[0].GetPropertyAsync(global::Windows.System.KnownUserProperties.FirstName) is string first
                && !string.IsNullOrWhiteSpace(first))
            {
                return first.Trim();
            }
        }
        catch (Exception)
        {
            // Try the next source.
        }
        var display = DisplayName();
        if (!string.IsNullOrWhiteSpace(display))
        {
            return display.Split(' ', StringSplitOptions.RemoveEmptyEntries)[0];
        }
        var user = Environment.UserName;
        return string.IsNullOrWhiteSpace(user) ? null : char.ToUpperInvariant(user[0]) + user[1..];
    }

    static string? DisplayName()
    {
        var buffer = new char[256];
        var length = (uint)buffer.Length;
        return GetUserNameExW(NameDisplay, buffer, ref length) ? new string(buffer, 0, (int)length) : null;
    }

    const uint PlatformRoleVersion2 = 2;
    const int PlatformRoleUnspecified = 0;
    const int PlatformRoleMobile = 2;
    const int PlatformRoleSlate = 8;
    const int NameDisplay = 3;

    [LibraryImport("powrprof.dll")]
    private static partial int PowerDeterminePlatformRoleEx(uint version);

    [LibraryImport("secur32.dll", StringMarshalling = StringMarshalling.Utf16)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GetUserNameExW(int format, [Out] char[] buffer, ref uint size);

    /// <summary>The user's Downloads folder (it can be moved, so ask Windows).</summary>
    public static string DownloadsFolder()
    {
        var downloads = new Guid("374DE290-123F-4565-9164-39C4925E467B");
        if (SHGetKnownFolderPath(downloads, 0, IntPtr.Zero, out var path) == 0)
        {
            try
            {
                return Marshal.PtrToStringUni(path) ?? Fallback();
            }
            finally
            {
                Marshal.FreeCoTaskMem(path);
            }
        }
        return Fallback();

        static string Fallback() => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), "Downloads");
    }

    const byte NoSystemBattery = 128;
    const byte Unknown = 255;

    [StructLayout(LayoutKind.Sequential)]
    struct SystemPowerStatus
    {
        public byte AcLineStatus;
        public byte BatteryFlag;
        public byte BatteryLifePercent;
        public byte SystemStatusFlag;
        public int BatteryLifeTime;
        public int BatteryFullLifeTime;
    }

    [LibraryImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GetSystemPowerStatus(out SystemPowerStatus status);

    [LibraryImport("shell32.dll")]
    private static partial int SHGetKnownFolderPath(in Guid id, uint flags, IntPtr token, out IntPtr path);
}

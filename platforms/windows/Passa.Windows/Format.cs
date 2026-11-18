using System.Globalization;
using Passa.Core;

namespace Passa.Windows;

/// <summary>Numbers and labels shown in the UI, the same on every platform.</summary>
public static class Format
{
    static readonly CultureInfo Culture = CultureInfo.GetCultureInfo("en-US");

    /// <summary>"1.5 MB", "320 KB", "12 B". Decimal units, like passa-cli.</summary>
    public static string Size(ulong bytes)
    {
        string[] units = ["B", "KB", "MB", "GB", "TB"];
        double value = bytes;
        var unit = 0;
        while (value >= 1000 && unit < units.Length - 1)
        {
            value /= 1000;
            unit++;
        }
        if (unit == 0)
        {
            return $"{bytes} B";
        }
        return value < 10
            ? string.Format(Culture, "{0:0.0} {1}", value, units[unit])
            : string.Format(Culture, "{0:0} {1}", value, units[unit]);
    }

    /// <summary>"112.4 MB/s".</summary>
    public static string Speed(ulong bytesPerSecond)
    {
        double mb = bytesPerSecond / 1_000_000.0;
        return mb >= 1
            ? string.Format(Culture, "{0:0.0} MB/s", mb)
            : string.Format(Culture, "{0:0} KB/s", bytesPerSecond / 1000.0);
    }

    /// <summary>How long a time left stays on screen before it changes, so it can be read.</summary>
    public const long TimeLeftHoldMs = 5_000;

    /// <summary>"8 s left", "About 25 s left" (in steps of 5 s), "About 3 min left", or empty when unknown.</summary>
    public static string TimeLeft(ulong done, ulong total, ulong bytesPerSecond)
    {
        if (bytesPerSecond == 0 || done >= total)
        {
            return "";
        }
        var seconds = (total - done) / bytesPerSecond;
        if (seconds < 10)
        {
            return $"{Math.Max(seconds, 1)} s left";
        }
        if (seconds < 58)
        {
            return $"About {(seconds + 2) / 5 * 5} s left";
        }
        var minutes = (seconds + 30) / 60;
        return $"About {minutes} min left";
    }

    /// <summary>"3 files", "1 file".</summary>
    public static string Files(ulong count) => count == 1 ? "1 file" : $"{count} files";

    public static string DeviceType(DeviceType type) => type switch
    {
        Core.DeviceType.Desktop => "Desktop",
        Core.DeviceType.Laptop => "Laptop",
        Core.DeviceType.Phone => "Phone",
        Core.DeviceType.Tablet => "Tablet",
        _ => "Device",
    };

    /// <summary>The second line of a device tile: "Trusted · K7QX" or "Phone · PZ4D".</summary>
    public static string DeviceSubtitle(DeviceType type, TrustState trust, string shortFingerprint) =>
        trust == TrustState.Trusted ? $"Trusted · {shortFingerprint}" : $"{DeviceType(type)} · {shortFingerprint}";

    /// <summary>
    /// The top-level names in an offer: "Holiday.jpg, Beach.jpg and Notes.pdf",
    /// or "A, B, C and more" when there are more than three. (A folder is one
    /// name, however many files it holds.)
    /// </summary>
    public static string Names(IReadOnlyList<string> names)
    {
        if (names.Count == 0)
        {
            return "";
        }
        if (names.Count > 3)
        {
            return string.Join(", ", names.Take(3)) + " and more";
        }
        return names.Count == 1 ? names[0] : string.Join(", ", names.Take(names.Count - 1)) + " and " + names[^1];
    }
}
